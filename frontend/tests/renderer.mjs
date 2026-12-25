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
  window.preferences = {}
  window.analysis = 0
  window.actions = []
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
      if (cmd==="profiles") return []
      if (cmd==="device") {
        Object.assign(devices.find(d=>d.key===args.key).pref, args.patch)
        window.fire("changed")
        return
      }
      if (cmd==="settings") {
        Object.assign(window.preferences, args.patch)
        window.fire("changed")
        return
      }
      if (cmd==="preview_meters") return Array(args.percent == null ? 3 : 1).fill(new Array(4096).fill(128))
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
          settings:{levels:[30,20,10], low_alerts:true, record:true, hover_percent:true, dark:!!window.darkView,
            tray_style:"classic", tray_mode:"single", tray_color:"#22c55e", game_mode:"off", game_hide:true,
            ignored:[], experimental:[], ...window.preferences},
          gameActive:window.preferences.game_mode==="on",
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

async function personalization(page) {
  const tab = name => page.getByRole("tab", {name, exact:true}).click()
  const button = name => page.getByRole("button", {name, exact:true})
  await tab("主题")
  assert.equal(await page.getByRole("radio").count(), 40)
  await page.locator(".theme-swatches").last().getByText("极光").click()
  await page.locator('html[data-palette="aurora"]').waitFor()
  await tab("托盘")
  await button("每台设备一个图标").click()
  await button("圆环").click()
  await button("#58a6ff").click()
  await page.waitForFunction(()=>window.preferences.tray_color==="#58a6ff")
  assert.equal(await page.evaluate(()=>window.preferences.tray_mode),"device")
  await button("设备图标").click()
  await page.locator('.tray-device-face[aria-pressed="true"]').waitFor()
  assert.equal(await page.locator('.tray-device-face[aria-pressed="true"] canvas').count(),5)
  await button("彩色线稿").click()
  await page.waitForFunction(()=>window.preferences.tray_style==="glyph")
  const pick=page.locator(".device-placements .select__trigger").nth(1)
  await pick.click()
  await page.getByRole("option",{name:"仅任务栏",exact:true}).click()
  await pick.getByText("仅任务栏").waitFor()
  await button("Test 1").click()
  const dialog=page.locator(".device-dialog")
  assert.equal(await dialog.getByRole("button",{name:"仅任务栏",exact:true}).getAttribute("aria-pressed"),"true")
  await dialog.getByRole("button",{name:"两处显示",exact:true}).click()
  await dialog.getByRole("button",{name:"麦克风",exact:true}).click()
  await dialog.locator(".device-symbol .lucide-mic").waitFor()
  await dialog.getByRole("button",{name:"保存",exact:true}).click()
  await pick.getByText("两处显示").waitFor()
  await page.locator(".tray-device-face").first().waitFor()
  await tab("游戏模式")
  await button("始终开启").click()
  await page.locator(".game-status[data-active=true]").waitFor()
  await button("全屏自动").click()
  await page.getByText("等待全屏",{exact:true}).waitFor()
  for (const width of [620, 875, 1120]) {
    await page.setViewportSize({width, height: width===620 ? 430 : 758})
    for (const name of ["托盘","主题","游戏模式","卡片设计"]) {
      await tab(name)
      assert(await page.locator(".workspace").evaluate(w=>w.scrollWidth<=w.clientWidth+1),name+" at "+width)
    }
  }
  const add = page.locator('[data-add="text"]')
  const art = page.locator(".studio-art")
  await add.dragTo(art, {targetPosition:{x:211,y:91}})
  await page.getByLabel("文字内容").fill("Layer QA")
  await button("托盘弹窗").click()
  await button("自定义轮廓").click()
  await button("应用设计").click()
  await button("已应用").waitFor()
  const layout = await page.evaluate(()=>JSON.parse(window.preferences.card_layouts))
  assert.equal(layout.overview.items.at(-1).text,"Layer QA")
  assert.equal(layout.tray.outline.length,8)
  await button("指定设备").click()
  await add.dragTo(art, {targetPosition:{x:122,y:45}})
  await page.getByLabel("文字内容").fill("Tray 0")
  await page.locator(".studio-toolbar").getByRole("button",{name:"设备总览",exact:true}).click()
  const choose = async (n) => {
    await page.locator(".studio-owner button").first().click()
    await page.getByRole("option",{name:"Test "+n,exact:true}).click()
  }
  await choose(1)
  await button("清空画布").click()
  await add.click()
  await page.getByLabel("文字内容").fill("Only 1")
  await button("应用设计").click()
  await button("已应用").waitFor()
  const scoped = await page.evaluate(()=>JSON.parse(window.preferences.card_layouts))
  assert.equal(scoped.byDevice.k0.tray.items.at(-1).text,"Tray 0")
  assert.equal(scoped.byDevice.k1.overview.items[0].text,"Only 1")
  assert.equal(scoped.byDevice.k0.overview,undefined)
  assert.equal(scoped.byDevice.k1.tray,undefined)
  await page.evaluate(()=>window.fire("route","overview"))
  await page.locator(".studio-tile").first().getByText("Layer QA").waitFor()
  await page.locator('.studio-tile[data-device-key="k1"]').getByText("Only 1").waitFor()
  await page.evaluate(()=>window.fire("route","settings"))
  await tab("卡片设计")
  await button("指定设备").click()
  await choose(1)
  await button("恢复跟随").click()
  await button("应用设计").click()
  await button("已应用").waitFor()
  const reset=await page.evaluate(()=>JSON.parse(window.preferences.card_layouts))
  assert.equal(reset.byDevice.k1, undefined)
  assert.equal(reset.byDevice.k0.tray.items.at(-1).text,"Tray 0")
  await page.evaluate(()=>window.fire("route","capture"))
  await page.locator('.shell[data-page="capture"]').waitFor()
  assert.equal(await page.evaluate(()=>getComputedStyle(document.documentElement).getPropertyValue("--background").trim()),"#030805")
  await page.evaluate(()=>window.fire("route","overview"))
  await page.locator('html[data-palette="aurora"]').waitFor()
  await page.reload()
  await page.locator(".tile-inner").first().waitFor()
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
    await page.evaluate(() => {
      window.preferences.card_layouts = JSON.stringify({version:1, byDevice:{k1:{tray:{height:86,items:[
        {kind:"text",x:10,y:10,w:100,h:20,text:"Only 1"}
      ]}}}})
      window.fire("changed")
    })
    const customized = page.locator('.studio-tile[data-device-key="k1"]')
    await customized.getByText("Only 1").waitFor()
    assert.equal((await customized.boundingBox()).height,86)
    assert.equal(await page.locator(".peek").count(),17)
    assert.equal(await page.locator(".studio-tile").count(),1)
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
      await page.evaluate(()=>window.fire("route","settings"))
      await page.locator(".settings-page").waitFor()
      await personalization(page)
      await checkEditorEntry(page,"profiles")
      await checkEditorEntry(page,"library")
      assert.equal(bytes(".js"),initialScripts,"Navigation and editors must not wait for additional JS chunks")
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
