// Launch isolated Chromium against production bundles with fake IPC only.
// node tests/renderer.mjs [optional-directory-with-a-previous-vite-build]
import assert from "node:assert/strict"
import { readFileSync } from "node:fs"
import { createRequire } from "node:module"
import { resolve } from "node:path"
import { fileURLToPath } from "node:url"
import { build } from "vite"

const { chromium } = createRequire(import.meta.url)(process.env.PLAYWRIGHT_MODULE || "playwright")
const root = fileURLToPath(new URL("../", import.meta.url))
const outDir = resolve(root, "node_modules/.cache/renderer-test")
await build({ root, logLevel: "error", build: { outDir } })

function installMock() {
  const schedule = window.setTimeout.bind(window)
  window.setTimeout = (fn, ms, ...args) => schedule(fn, ms === 30000 ? 120 : ms, ...args)
  const callbacks = [], events = new Map()
  window.snapshots = []
  window.analysis = 0
  window.actions = []
  window.patches = []
  window.releases = []
  window.fire = (event, payload) => events.get(event)?.({ event, payload })
  window.hide = hidden => {
    Object.defineProperty(document, "hidden", { value: hidden, configurable: true })
    document.dispatchEvent(new Event("visibilitychange"))
  }
  window.isTauri = true
  window.__TAURI_EVENT_PLUGIN_INTERNALS__ = { unregisterListener: event => events.delete(event) }
  const devices = Array.from({length: 18}, (_,i) => ({
    key: "k"+i, title: "Test "+i, name: "Test "+i, via:"HID", kind:"mouse", percent: 83-i,
    level:i===3?"Normal":undefined, live:i!==0 && i!==3, pendingReading:i===0 || i===3, charging:i===0, hardwareLow:i===0, connected:true,
    ...(i===0 ? {readingReason:"noResponse",readingState:"lastKnown",readingAgeSeconds:480}:{}),
    cachedAt:1700000000, pref:{order:0, alias:"", charge_limit:0, query_mode:"normal"},
  }))
  window.__TAURI_INTERNALS__ = {
    metadata: {currentWindow:{label:"main"},currentWebview:{label:"main"}},
    transformCallback: cb => callbacks.push(cb)-1,
    invoke: async (cmd, args={}) => {
      if (cmd==="plugin:event|listen") {
        events.set(args.event, callbacks[args.handler])
        return args.handler
      }
      if (cmd==="window_release") window.releases.push(args)
      if (cmd==="window_ready") window.ready=true
      if (cmd==="settings") { window.patches.push(args.patch); window.fire("changed"); return }
      if (cmd==="overlay_data") return {opacity:85,rows:[{name:"预览 · 鼠标",value:"15%",low:true},{name:"Long wireless controller name",value:"83%",low:false}]}
      if (cmd==="profiles") return []
      if (cmd==="history") throw new Error("Mock history unavailable")
      if (cmd==="action") {
        window.actions.push(args)
        if (args.name==="analysis") {
          window.analysis++
          return {batteries:[]}
        }
        if (args.name==="usbpcapStatus") return "ready"
        if (args.name==="deviceTargets") return [{key:"fake",title:"Test capture"}]
        if (args.name==="deviceReports") return [{id:1,kind:"output",interface:1,length:3,release:0}]
        if (args.name==="deviceCapture") return Array.from({length:32}, (_,ms)=>({
          ms,interface:1,kind:"output",incoming:false,hex:"01 00 02",reportId:1,byteLength:3,setup:null,
        }))
        if (args.name==="deviceSend") throw new Error("Unexpected send")
      }
      if (cmd==="snapshot") {
        window.snapshots.push(args)
        if (window.blockNext) {
          window.blockNext=false
          await new Promise(resolve=>{ window.resume=resolve })
        }
        const value = {
          devices:structuredClone(devices), updated:window.snapshots.length,
          settings:{...window.patches.at(-1),levels:[30,20,10], low_alerts:true, record:true, hover_percent:true, dark:!!window.darkView, ignored:[], experimental:[]},
          demo:!window.fakeCapture, version:"test", locale:"zh-CN", languages:[], startupStatus:"off",
        }
        if (args.detailKey==="k1") value.devices[1].name="Loaded detail"
        return value
      }
      if (cmd==="alert_event" && args.name==="read") return {
        stage:"low", name:"Test Headset", title:"电量偏低", percent:12, id:1, dismiss:"关闭", locale:"zh-CN", dark:true,
      }
    },
  }
}

const browser = await chromium.launch()
// Use a fresh document for each entry. Once Profiles had loaded, reopening
// either editor used to hide the first-open regression.
async function checkEditorEntry(page, target) {
  await page.emulateMedia({ reducedMotion: "no-preference" })
  await page.goto("http://127.0.0.1/index.html")
  await page.locator(".tile-inner").first().waitFor()
  await page.evaluate(() => { window.fakeCapture=true; window.fire("changed") })
  await page.waitForFunction(() => window.snapshots.length >= 2)
  const library = target === "library"
  const byName = name => page.getByRole("button", { name, exact:true })
  await byName(library ? "设备库" : "自定义设备").first().click()
  const visiblePage = () => page.waitForFunction(() => {
    const body = document.querySelector(".content > div:not(.usb-host)")
    return body && body.offsetHeight > 0 && getComputedStyle(body).opacity === "1"
  })
  await visiblePage()
  await byName(library ? "导入配置" : "高级管理").first().click()
  if (library) {
    await page.getByRole("dialog").waitFor()
    await page.keyboard.press("Escape")
    await page.getByRole("dialog").waitFor({state:"detached"})
    await page.locator(".bh-panel").first().waitFor()
  } else {
    await byName("返回自动识别").waitFor()
  }
  // Playwright considers a transparent element visible if it has a layout box.
  await visiblePage()
}

async function measure(folder, alert, check, previewScale=0) {
  const page = await browser.newPage(previewScale
    ? {viewport:{width:344,height:422},deviceScaleFactor:previewScale}
    : {viewport:{width:1120,height:758}, reducedMotion:"reduce"})
  const errors=[]
  page.on("pageerror", e=> { errors.push(e.message); console.error(e.message) })
  page.setDefaultTimeout(5000)
  await page.addInitScript(installMock)
  const loaded=new Map()
  await page.route("http://127.0.0.1/**", async route => {
    const name = new URL(route.request().url()).pathname.slice(1)
    const body = readFileSync(resolve(folder, name))
    loaded.set(name, body.length)
    const contentType = { js:"text/javascript", css:"text/css", html:"text/html", svg:"image/svg+xml" }[name.split(".").pop()]
    await route.fulfill({body, contentType})
  })
  if (previewScale) {
    await page.goto("http://127.0.0.1/index.html#hover")
    const preview=page.locator(".panel")
    await preview.waitFor()
    assert.equal(await page.locator(".shell").count(),0)
    assert.equal(await page.locator(".peek").count(),18)
    const pending=page.locator(".peek").first()
    assert.match(await pending.innerText(), /上次电量/)
    assert.match(await pending.innerText(), /设备未响应.*8\s*分钟前/)
    assert.equal(await pending.locator(".gauge").count(),0)
    await page.locator(".peek").nth(1).locator("svg .gauge-fill").waitFor()
    assert(await preview.evaluate(p=>parseFloat(getComputedStyle(p).borderRadius)>0 && p.scrollWidth<=p.clientWidth))
    for(const dark of [false,true]){
      await page.evaluate(v=>{window.darkView=v;window.fire("changed")},dark)
      await page.waitForFunction(theme=>document.documentElement.dataset.theme===theme,dark?"dark":"light")
      if(process.env.RENDERER_SCREENSHOTS)
        await page.screenshot({path:resolve(outDir,"tray-"+previewScale+"-"+(dark?"dark":"light")+".png"),omitBackground:true})
    }
    assert(await page.evaluate(()=>window.actions.length===0 && window.snapshots.every(s=>s.page==="hover")))
    await page.locator(".peek").nth(1).click()
    await page.getByRole("button",{name:"固定浮窗",exact:true}).click()
    await page.getByRole("button",{name:"设置",exact:true}).click()
    await page.getByRole("button",{name:"打开主界面",exact:true}).click()
    await page.getByRole("button",{name:"刷新",exact:true}).click()
    assert.deepEqual(await page.evaluate(()=>window.actions.map(a=>a.name)),["inspect","pin","settings","open","refresh"])
    await page.keyboard.press("F5")
    assert.deepEqual(await page.evaluate(()=>window.actions.slice(5).map(a=>a.name)),["refresh"])
    assert.deepEqual(errors,[])
    await page.close()
    return
  }
  await page.goto("http://127.0.0.1/index.html"+(alert ? "#battery-alert" : ""))
  await page.locator(alert ? '.ba-desktop[data-visible="true"]' : '.tile-inner').first().waitFor()
  await page.waitForTimeout(240)
  const cdp = await page.context().newCDPSession(page)
  await cdp.send("HeapProfiler.collectGarbage")
  const heap = (await cdp.send("Runtime.getHeapUsage")).usedSize
  const bytes = suffix => [...loaded].reduce((n,[key,size]) => key.endsWith(suffix)? n+size:n, 0)
  if (process.env.RENDERER_SCREENSHOTS) {
    const name=(check?"new-":"old-")+(alert?"alert":"overview")+".png"
    await page.screenshot({path:resolve(outDir,name),clip:alert?{x:0,y:0,width:376,height:147}:undefined})
  }
  const result = {view:alert?"alert":"overview", js:bytes(".js"), css:bytes(".css"), heap}
  if (alert) {
    assert.equal(await page.evaluate(()=>window.snapshots.length),0)
    assert.equal(await page.locator(".ba-desktop").evaluate(el => el.offsetWidth),376)
    assert.equal(await page.locator(".ba-card").evaluate(el => el.scrollWidth > el.clientWidth+1),false)
  } else {
    await page.waitForFunction(()=>window.ready)
    const track = () => page.evaluate(()=>window.snapshots.length)
    const count=await track()
    await page.evaluate(async ()=>{
      for(let i=0;i<20;i++){
        window.fire("changed")
        await new Promise(resolve=>setTimeout(resolve,5))
      }
    })
    await page.waitForTimeout(230)
    result.burst=await track()-count
    if(check) {
      assert(result.burst>0 && result.burst<=4)
      const initialScripts = bytes(".js")
      await page.locator('nav [aria-current="page"] .active').waitFor()
      const tile=page.locator('[data-device-key="k0"]')
      assert.match(await tile.innerText(), /上次电量/)
      assert.doesNotMatch(await tile.innerText(), /充电中|低电/)
      assert.equal(await tile.locator(".charge-track > span").evaluate(el=>el.style.width),"83%")
      assert.notEqual(await tile.locator(".charge-track > span").evaluate(el=>getComputedStyle(el).backgroundColor),"rgba(0, 0, 0, 0)")
      const coarse=page.locator('[data-device-key="k3"]')
      assert.match(await coarse.innerText(), /正常/)
      assert.doesNotMatch(await coarse.innerText(), /80%/)
      assert.equal(await coarse.locator(".charge-track").count(),0)
      await page.locator('[data-device-key="k1"]').click()
      await page.getByRole("heading",{name:"Loaded detail"}).waitFor()
      await page.evaluate(()=>{ window.blockNext=true; window.fire("route","device:k2") })
      await page.waitForFunction(()=>!!window.resume)
      await page.getByRole("heading",{name:"Test 2",exact:true}).waitFor()
      await page.evaluate(()=>window.fire("route","overview"))
      await page.locator(".device-dialog").waitFor({state:"detached"})
      await page.evaluate(()=>window.resume())
      await page.waitForFunction(()=>window.snapshots.at(-1).detailKey==="")
      const search=page.locator('input[type="search"]')
      await search.fill("Test 5")
      const before=await track()
      await page.evaluate(()=>{ window.hide(true); window.fire("changed") })
      await page.waitForTimeout(300)
      assert.equal(await track(),before)
      assert.equal(await page.evaluate(()=>window.releases.length),0)
      await page.evaluate(()=>window.hide(false))
      await page.waitForFunction(n=>window.snapshots.length>n,before)
      assert.equal(await search.inputValue(),"Test 5")
      await search.fill("")
      await page.evaluate(()=>{document.querySelector("main").scrollTop=0; window.hide(true)})
      await page.waitForFunction(()=>window.releases.length===1)
      await page.evaluate(()=>window.hide(false))
      await page.evaluate(()=>window.fire("route","settings"))
      await page.waitForFunction(()=>window.snapshots.at(-1).page==="settings")
      await page.locator(".settings-page").waitFor()
      const previewButton=page.getByRole("button",{name:"预览浮层",exact:true})
      await previewButton.click()
      await page.waitForFunction(()=>window.actions.some(a=>a.name==="previewOverlay"))
      assert.equal(await page.evaluate(()=>window.patches.length),0)
      await page.getByLabel("全屏时显示电量",{exact:true}).press("Space")
      await page.waitForFunction(()=>window.patches.at(-1)?.overlay?.enabled)
      assert.equal(await page.evaluate(()=>window.patches.at(-1).overlay.low_only),true)
      await page.waitForFunction(()=>document.querySelector('[aria-label="全屏时显示电量"]')?.checked)
      await page.locator(".overlay-devices summary").click()
      await page.locator(".overlay-devices").getByLabel("Test 1",{exact:true}).press("Space")
      await page.waitForFunction(()=>window.patches.at(-1)?.overlay?.excluded.includes("k1"))
      await page.locator(".overlay-devices summary").click()
      if(process.env.RENDERER_SCREENSHOTS) {
        for(const dark of [false,true]) {
          await page.setViewportSize({width:dark?760:1120,height:758})
          await page.evaluate(v=>{window.darkView=v;window.fire("changed")},dark)
          await page.waitForFunction(theme=>document.documentElement.dataset.theme===theme,dark?"dark":"light")
          await page.getByText("仅显示低电量设备").scrollIntoViewIfNeeded()
          await page.screenshot({path:resolve(outDir,"settings-"+(dark?"dark":"light")+".png")})
        }
        await page.setViewportSize({width:1120,height:758})
      }
      for (const [target, selector] of [
        ["library",".bh-panel"], ["profiles",".bh-stack"], ["help",".bh-help"],
        ["author",".bh-author"], ["history",".history-page"], ["overview",".tile-inner"],
      ]) {
        await page.evaluate(id=>window.fire("route",id),target)
        await page.locator('.shell[data-page="'+target+'"] '+selector).first().waitFor()
      }
      await page.locator('[data-device-key="k0"]').click({button:"right"})
      await page.getByRole("menuitem",{name:"电量分析"}).click()
      await page.waitForFunction(()=>window.analysis===1)
      await page.evaluate(()=>window.hide(true))
      await page.waitForTimeout(3100)
      assert.equal(await page.evaluate(()=>window.analysis),1)
      await page.evaluate(()=>window.hide(false))
      await page.waitForFunction(()=>window.analysis===2)
      await page.evaluate(()=>{ window.fakeCapture=true; window.fire("route","capture"); window.fire("changed") })
      const draft=page.locator(".usb-sender textarea")
      await draft.fill("01 00 03")
      await page.getByRole("button",{name:"开始抓包"}).click()
      await page.locator(".usb-packet").first().waitFor()
      assert.equal(await page.locator(".usb-packet").count(),32)
      await page.evaluate(()=>window.fire("route","overview"))
      await page.locator(".usb-packet").first().waitFor({state:"detached"})
      await page.evaluate(()=>window.hide(true))
      await page.waitForTimeout(250)
      assert.equal(await page.evaluate(()=>window.releases.length),1)
      await page.evaluate(()=>{window.hide(false); window.fire("route","capture")})
      await page.locator(".usb-packet").first().waitFor()
      assert.equal(await draft.inputValue(),"01 00 03")
      assert.equal(await page.locator(".usb-packet").count(),32)
      await checkEditorEntry(page,"profiles")
      await checkEditorEntry(page,"library")
      assert.equal(bytes(".js"),initialScripts,"Navigation and editors must not wait for additional JS chunks")
      await page.setViewportSize({width:236,height:76})
      await page.goto("http://127.0.0.1/index.html?overlay#battery-overlay")
      const list=page.locator(".overlay-levels")
      await list.waitFor()
      assert.equal(await list.locator("strong").first().innerText(),"15%")
      assert.equal(await page.locator(".shell").count(),0)
      assert.equal(await page.evaluate(()=>window.snapshots.length),0)
      assert(await list.evaluate(e=>e.scrollWidth<=e.clientWidth && e.clientHeight===76 && getComputedStyle(e).pointerEvents==="none"))
      if(process.env.RENDERER_SCREENSHOTS) await page.screenshot({path:resolve(outDir,"overlay.png"),omitBackground:true})
    }
  }
  assert.deepEqual(errors,[])
  await page.close()
  console.log(check?"current":"baseline",JSON.stringify(result))
  return result
}
try {
  for(const scale of [1,1.25,1.5,2]) await measure(outDir,false,true,scale)
  for (const alert of [false,true]) {
    const prior=process.argv[2] && await measure(resolve(process.argv[2]),alert,false)
    const now=await measure(outDir,alert,true)
    if(prior) {
      if (alert) assert(now.js < prior.js)
      if (!alert) assert(now.burst < prior.burst)
    }
  }
} finally {
  await browser.close()
}
