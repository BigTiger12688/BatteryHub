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
    cachedAt:i===0 || i===3 ? 1700000000 : undefined, pref:{order:0, alias:"", charge_limit:0, query_mode:"normal"},
  }))
  window.devicePrefs = Object.fromEntries(devices.map(d => [d.key, d.pref]))
  window.setDeviceState = (i, state) => { Object.assign(devices[i], state); window.fire("changed") }
  window.previewRequests = []
  window.canvasRequests = []
  window.badgeRequests = []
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
      if (cmd==="main_surface_painted") {
        const el=document.querySelector(".shell")
        ;(window.surfacePaints??=[]).push([getComputedStyle(document.body).opacity,el&&getComputedStyle(el).maskImage])
        return
      }
      if (cmd==="island_input") return (window.islandInputs ??= []).push(args)
      if (cmd==="finish_window_exit") return (window.exitTickets ??= []).push(args.ticket)

      if (cmd==="window_in_foreground") {
        window.foregroundChecks = (window.foregroundChecks || 0) + 1
        return !!window.nativeForeground
      }
      if (cmd==="profiles") return []
      if (cmd==="suggest_shortcut") {
        return args.candidates.find(v=>!window.reservedShortcuts?.includes(v)) ?? null
      }
      if (cmd==="reset_device_icons") {
        if (window.rejectBulkReset) throw new Error("Reset failed")
        const dock = args.channel === "taskbar"
        const fields = ["style","icon","image","layout","color","digit_color","symbol_color",...(dock ? ["size","label"] : [])]
        for (const d of devices) for (const field of fields) d.pref[(dock?"dock_":"tray_")+field] = null
        window.fire("changed")
        return
      }
      if (cmd==="device") {
        if (window.rejectRestore && args.patch.tray_layout === null) throw new Error("Restore failed")
        if (window.rejectDesign && (args.patch.tray_layout || args.patch.dock_layout)) throw new Error("Save failed")
        Object.assign(devices.find(d=>d.key===args.key).pref, args.patch)
        window.fire("changed")
        return
      }
      if (cmd==="settings") {
        if (window.rejectInk && "device_tray_color" in args.patch) throw new Error("Color failed")
        if (window.rejectCards && "card_layouts" in args.patch) throw new Error("Card save failed")
        if (window.rejectDesign && (args.patch.single_tray_layout || args.patch.device_tray_layout)) throw new Error("Save failed")
        window.patches.push(args.patch)
        const merged=Object.fromEntries(["game_overlay","game_sound","normal_sound","shortcuts","island","quick_view"].filter(k=>args.patch[k])
          .map(k=>[k,{...window.preferences[k],...args.patch[k]}]))
        Object.assign(window.preferences,args.patch)
        Object.assign(window.preferences,merged)
        window.fire("changed")
        return
      }
      if (cmd==="sound_library") return {folder:null,entries:window.sounds??[]}
      if (cmd==="audition_sound") {
        window.lastSound = args
        if (args.id && window.delaySound) await new Promise(resolve => window.completeSound = resolve)
        return 420
      }
      if (cmd==="export_design_file") {
        window.designFile=args
        return true
      }
      if (cmd==="pick_design_file") return window.designFile?.json ?? null
      if (cmd==="import_design_assets") {
        window.restored=args
        return {}
      }
      if (cmd==="pick_card_media") {
        if (window.cancelMedia) return null
        if (args.kind==="mask") {
          const n=window.maskPicks??0
          window.maskPicks=n+1
          return {id:(n%2 ? "e" : "d").repeat(64),mime:"image/svg+xml"}
        }
        const id = {image:"a",gif:"b",svg:"c"}[args.kind].repeat(64)
        return {id,mime:{image:"image/png",gif:"image/gif",svg:"image/svg+xml"}[args.kind]}
      }
      if (cmd==="card_media_bytes") {
        // Keep these static fixtures separate from the decoration cache test.
        if (args.id==="d".repeat(64) || args.id==="e".repeat(64)) {
          const shape=args.id[0]==="d"
            ? '<path fill="#008577" fill-rule="evenodd" d="M8 8H192V92H8Z M82 35H118V65H82Z"/>'
            : '<path fill="#ea7811" d="M0 0H200V100H0Z"/>'
          return new TextEncoder().encode('<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100" viewBox="0 0 200 100">'+shape+'</svg>').buffer
        }
        window.assetReads=(window.assetReads??0)+1
        if (args.id==="c".repeat(64)) return new TextEncoder().encode(
          '<svg xmlns="http://www.w3.org/2000/svg" width="40" height="40"><circle cx="20" cy="20" r="18" fill="#079"/></svg>'
        ).buffer
        const b64 = args.id==="b".repeat(64)
          ? "R0lGODlhAQABAIAAAAAAAP///yH/C05FVFNDQVBFMi4wAwEAAAAh+QQACgAAACwAAAAAAQABAAACAkQBACH5BAAKAAAALAAAAAABAAEAAAICTAEAOw=="
          : document.createElement("canvas").toDataURL().split(",")[1]
        return Uint8Array.from(atob(b64),c=>c.charCodeAt(0)).buffer
      }
      if (cmd==="pick_sound") {
        window.pickedCount=(window.pickedCount??0)+1
        if (window.failedPicker) throw "sound_picker"
        return Uint8Array.from(window.pickedBytes??[]).buffer
      }
      if (cmd==="import_sound") {
        const v=new DataView(args.buffer), n=v.getUint16(0,true), bytes=v.getUint32(2,true)
        const name=new TextDecoder().decode(args.subarray(6,6+n))
        const item={id:"local-"+"e".repeat(64),name,bytes,duration:(args.length-6-n-bytes)/48}
        window.sounds=[item]
        return item
      }
      if (cmd==="remove_sound") { window.sounds=[];return }
      if (cmd==="installed_fonts") {
        window.fontRequests = (window.fontRequests || 0) + 1
        return ["@vertical","url(a)","Arial","ARIAL","Calibri","霞鹜文楷",
          ...Array.from({length:600}, (_,i) => "Studio Family " + String(i).padStart(3,"0"))]
          .map(name => ({name, family:name === "霞鹜文楷" ? "LXGW WenKai" : name,
            weight:name === "霞鹜文楷" ? 300 : 400, stretch:5, italic:false}))
      }
      if (cmd==="preview_alert_icons") {
        window.levelSample=args
        const stride=(args.side ?? window.traySide ?? 16)**2*4, image = new Uint8Array(8*stride)
        for (let i=0;i<8;i++) {
          const color=[...args.levels,100][i%4]
          for(let j=i*stride;j<(i+1)*stride;j+=4) image.set([color,i,0,255],j)
        }
        return image.buffer
      }
      if (cmd==="preview_meters") {
        window.previewRequests.push(args)
        return new Uint8Array((args.percent == null ? 3 : 1)*(args.side ?? 16)**2*4).fill(128).buffer
      }
      if (cmd==="preview_tray_slots") {
        const s=window.preferences
        const rows=devices.filter(d=>!d.pref.hidden && d.pref.display_location!=="taskbar")
        const live=rows.filter(d=>d.live || d.holding)
        const source=live.find(d=>d.key===s.tray_focus) || live.sort((a,b)=>a.percent-b.percent)[0]
        const slots=s.tray_mode==="device" ? rows.slice(args.offset,args.offset+8).map(d=>d.key) : [null]
        return {source:source?.key??null,light:true,icons:slots.map(key=>[key,new Array(((window.traySide ?? 16)*(args.enlarged ? 2 : 1))**2*4).fill(128)])}
      }
      if (cmd==="game_bar_widget") {
        if (args.action!=="check") window.widgetAction=args.action
        else window.widgetChecks=(window.widgetChecks??0)+1
        if (args.action.startsWith("remove:")) window.widgetState = "install"
        const state = window.widgetState ?? "ready"
        if (state==="unavailable") throw "unavailable"
        const legacy = state === "legacy" || state === "legacy-local"
        const xbox = state !== "missing" && state !== "widget-only"
        const removable = state === "ready" || state === "legacy" || state === "widget-only"
        const widget = removable || state === "local" || legacy
        return { xbox, widget, ready:xbox && widget, strip:widget && !legacy,
          version:legacy || state==="old-local" ? "1.1.1.0" : widget ? "1.2.0.0" : null, removable }
      }
      if (cmd==="game_overlay_action") {
        const edge=args.action.startsWith("signal")
        const preview=edge || ["preview","place"].includes(args.action)
        window.hud={preview,edge,editing:args.action==="place",visible:preview,display:2}
        window.fire("changed")
        return
      }
      if (cmd==="retry_shortcuts") return
      if (cmd==="quick_viewport") {
        window.quickQueried=true
        return window.quickBox ?? null
      }
      if (cmd==="quick_ready") {
        window.readyQuick=args
        return
      }
      if (cmd==="island_model") {
        window.islandStages ??= []
        window.islandStages.push(args.stage)
        const [w,h]=args.stage==="expanded"?[356,150]:args.stage==="event"?[286,66]:[122,36]
        const row={key:"k1",name:"Keyboard",icon:"keyboard",live:true,charging:false,value:"42%",gauge:42,subtitle:"Connected",severity:"Normal"}
        return {ticket:1,stage:args.stage,width:w,height:h,edge:"top",motion:"full",opacity:100,light:false,
          paper:[0,0,0],ink:[250,250,252],accent:[74,231,133],rows:[row],hero:row,total:1,page:0,pages:1,
          labels:{expand:"Expand",settings:"Settings",collapse:"Collapse",overview:"Overview"}}
      }
      if (cmd==="preview_game_overlay") {
        const width=Math.round(178*args.dpi/96), height=Math.round(42*args.dpi/96)
        const bytes=new Uint8Array(4+width*height*4).fill(104)
        const header=new DataView(bytes.buffer)
        header.setUint16(0,width,true)
        header.setUint16(2,height,true)
        return bytes.buffer
      }
      if (cmd==="preview_taskbar_icon") {
        window.badgeRequests.push(args)
        const device=args.sample ? {percent:args.sample[1]} : devices.find(d=>d.key===args.key)
        const pref=args.draft ?? device.pref
        const layout=pref.dock_layout
        const h={compact:26,normal:34,large:42}[pref.dock_size] ?? 34
        const dpi=args.surface?.dpi ?? args.dpi
        const naturalWidth=args.tray ? 16 : layout?.width ?? 81
        const naturalHeight=args.tray ? 16 : layout?.height ?? h
        const scale=args.tray ? (window.traySide ?? 16)/16 : Math.min(dpi/96, (args.surface?.width ?? Infinity)/naturalWidth,
          (args.surface?.height ?? Infinity)/naturalHeight)
        const width=Math.round(naturalWidth*scale)
        const height=Math.round(naturalHeight*scale)
        const bytes=new Uint8Array(4 + width*height*4).fill(device.percent)
        if(args.tray && pref.tray_image) {
          const src=Uint8Array.from(pref.tray_image.match(/../g), b=>parseInt(b,16))
          for(let y=0;y<height;y++) for(let x=0;x<width;x++) {
            const offset=(Math.floor(y*64/height)*64+Math.floor(x*64/width))*4
            bytes.set(src.subarray(offset,offset+4),4+(y*width+x)*4)
          }
        }
        const header=new DataView(bytes.buffer)
        header.setUint16(0,width,true)
        header.setUint16(2,height,true)
        return bytes.buffer
      }
      if (cmd==="preview_icon_layout") {
        const s = args.sample
        window.canvasRequests.push(s)
        if(s.nativeDpi) {
          const dpi=s.surface?.dpi ?? s.nativeDpi
          const scale=!s.dock ? (window.traySide ?? 16)/16 : Math.min(dpi/96,(s.surface?.height ?? Infinity)/s.layout.height,
            (s.surface?.width ?? Infinity)/s.layout.width)
          const width=Math.round((!s.dock?16:s.layout.width)*scale)
          const height=Math.round((!s.dock?16:s.layout.height)*scale)
          const bytes=new Uint8Array(4+width*height*4).fill(127)
          const header=new DataView(bytes.buffer)
          header.setUint16(0,width,true)
          header.setUint16(2,height,true)
          return bytes.buffer
        }
        return new Uint8Array(s.width * s.height * 4).fill(127).buffer
      }
      if (cmd==="taskbars") return window.testDisplays ?? [
        {monitor:"main",name:"DISPLAY1",number:1,primary:true,available:true,left:0,top:0,width:1920,height:1080,dpi:96,edge:"bottom"},
        {monitor:"second",name:"DISPLAY2",number:2,primary:false,available:true,left:-2560,top:-360,width:2560,height:1440,dpi:144,edge:"bottom"},
        {monitor:"nonative",name:"DISPLAY3",number:3,primary:false,available:false,left:1920,top:0,width:1080,height:1920,dpi:120,edge:null},
      ]
      if (cmd==="history_series") {
        window.chartRequests ??= []
        window.chartRequests.push(args)
        if (window.pauseChart===args.key) {
          window.pauseChart=null
          await new Promise(resolve=>{ window.resumeChart=resolve })
        }
        if (window.chartError) throw new Error("Unavailable")
        return {end:window.sampleTime ?? 1798704400,points:[[0,85],[640,80],[1430,73],[1750,71],[2600,65],[3340,63],[4520,54],[5920,50],[6150,46],[7000,49],
          [7500,58],[8050,70],[8470,82],[9210,94],[9600,93],[10000,args.key==="k1"?86:90]]
          .slice(0,window.chartCount ?? 16).map(([at,percent],i)=>({at,percent,charging:i>=8&&i<14,gap:i===5||i===7,bridge:i===5}))}
      }
      if (cmd==="history" && window.historySummary) return window.historySummary
      if (cmd==="history") throw new Error("Mock history unavailable")
      if (cmd==="phrases") return args.labels.map(([,en])=>en)
      if (cmd==="action") {
        window.actions.push(args)
        if (args.name==="requestDevices") return []
        if (args.name==="analysis") {
          window.analysis++
          return window.analysisReport ?? {batteries:[]}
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
        const hoverKey = window.hoverKey
        window.snapshots.push(args)
        if (window.rejectNextSnapshot) {
          window.rejectNextSnapshot = Number(window.rejectNextSnapshot) - 1
          throw new Error("Temporary snapshot error")
        }
        if (window.blockNext) {
          window.blockNext=false
          await new Promise(resolve=>{ window.resume=resolve })
        }
        const value = {
          devices:structuredClone(devices), updated:window.sampleTime ?? window.snapshots.length, hoverKey,
          settings:{levels:[30,20,10], low_alerts:true, record:true, hover_percent:true, dark:!!window.darkView,
            tray_style:"classic", tray_mode:"single", tray_color:"#22c55e",
            device_tray_style:"halo", device_tray_color:"#58a6ff", game_mode:"off", game_hide:true,
            ignored:[], experimental:[], ...window.preferences},
          gameActive:window.preferences.game_mode==="on",
          gameOverlay:args.page==="game" ? window.hud : undefined,
          gameSession:args.page==="game" ? window.demoSession : undefined,
          demo:!window.fakeCapture, version:"test", locale:window.testLocale||"zh-CN", languages:[], startupStatus:window.startupStatus??"off",
          startupPath:window.startupPath, startup:window.startupStatus==="other",
        }
        if (args.detailKey==="k1") value.devices[1].name="Loaded detail"
        return value
      }
      if (cmd==="alert_event" && args.name==="read") return {
        stage:"low", name:"Test Headset", title:"电量偏低", percent:12, id:1, dismiss:"关闭", locale:"zh-CN", dark:true,
        motion:window.alertMotion,
        ...window.alertFixture,
      }
      if (cmd==="alert_event") (window.alertSignals ??= []).push(args.name)
    },
  }
}

const browser = await chromium.launch()
async function copyDesign(page, title, options={}) {
  const modal = page.locator(".design-copy")
  await modal.waitFor()
  if (options.area) await modal.getByRole("button",{name:options.area,exact:true}).click()
  if (options.search) await modal.getByRole("searchbox").fill(options.search)
  const source = modal.locator(".copy-row").filter({has:page.getByText(title,{exact:true})})
  if (options.dirty) assert.match(await source.innerText(),/草稿/)
  await source.click()
  if (options.variant) {
    await modal.locator(".select__trigger").click()
    await page.getByRole("option",{name:options.variant,exact:true}).click()
  }
  if (options.all) {
    await modal.locator(".copy-switch .switch__control").click()
    if (options.preview) {
      await modal.locator(".select__trigger").click()
      await page.getByRole("option",{name:options.preview,exact:true}).click()
      assert.equal(await modal.locator(".select__trigger").innerText(),options.preview)
      await modal.getByRole("button",{name:"复制整套设计",exact:true}).waitFor()
    }
  }
  if (options.cancel) await page.keyboard.press("Escape")
  else await modal.getByRole("button",{name:options.all?"复制整套设计":"复制到当前画布",exact:true}).click()
  await modal.waitFor({state:"detached"})
}
// Use a fresh document for each entry. Once Profiles had loaded, reopening
// either editor used to hide the first-open regression.
async function checkStudioHelp(page) {
  await page.evaluate(()=>window.fire("route","help"))
  const input=page.locator(".bh-help .bh-search input")
  const article=page.locator(".bh-help .bh-article")
  await input.waitFor()
  for(const [locale,query,heading] of [
    ["zh-CN","选择设备设计","托盘、任务栏与卡片设计"],
    ["zh-TW","選擇裝置設計","系統匣、工作列與卡片設計"],
    ["en","Choose a device","Tray, taskbar and card design"],
  ]) {
    await page.evaluate(locale=>{window.testLocale=locale;window.fire("changed")},locale)
    await page.waitForFunction(locale=>document.documentElement.lang===locale,locale)
    await input.fill(query.replaceAll(" ","  "))
    await article.getByRole("heading",{name:heading,exact:true}).waitFor()
    assert((await article.innerText()).includes(query))
    assert((await article.innerText()).includes(locale==="en"?"Copy from…":locale==="zh-TW"?"從…複製":"从…复制"))
    const title = locale==="en"?"Alert sounds and game mode":locale==="zh-TW"?"提示聲音與遊戲模式":"提示声音和游戏模式"
    await input.fill(locale==="en"?"Import and use":locale==="zh-TW"?"匯入並使用":"导入并使用")
    await article.getByRole("heading",{name:title,exact:true}).waitFor()
    const sounds=await article.innerText()
    assert(sounds.includes("%LOCALAPPDATA%\\BatteryHub-Rust\\sounds"))
    assert(sounds.includes(locale==="en"?"Enable the overlay shortcut":locale==="zh-TW"?"啟用浮窗快速鍵":"开启浮窗快捷键"))
    assert(!sounds.includes("Ctrl + Alt + B"), "The overlay shortcut is opt-in")
    await input.fill("")
  }
  await page.locator(".help-tree button").filter({hasText:"Frequently asked questions"}).click()
  await article.getByRole("heading",{name:"Frequently asked questions",exact:true}).waitFor()
  await input.fill("why does one device appear twice")
  await article.getByRole("button",{name:"Why does one device appear twice?"}).waitFor()
}

async function checkAggregateFull(page) {
  await page.goto("http://127.0.0.1/index.html")
  await page.locator(".tile-inner").first().waitFor()
  const parts = ["Left", "Right"].map((name, i) => ({
    name, percent:100, level:"Full", charging:false, full:i === 0, online:true, muted:false,
  }))
  // Native snapshots omit the false "full" field but supply the aggregate
  // reportedFull boolean. Only one of these two batteries is confirmed full.
  const set = state => page.evaluate(state => window.setDeviceState(5, state), state)
  await set({kind:"headset",percent:100,level:"Full",charging:false,full:undefined,
    reportedFull:false,batteries:parts})
  const tile = page.locator('.tile-inner[data-device-key="k5"]')
  const reading = tile.locator(".runtime-reading strong")
  await reading.filter({hasText:/^(满格|已充满)$/}).waitFor()
  assert.equal(await reading.textContent(),"满格")
  await tile.click()
  const dialog = page.locator(".device-dialog")
  const header = dialog.locator(".text-sm.text-muted.flex")
  await header.filter({hasText:"已连接 满格"}).waitFor()
  // The individual confirmed battery must still be described as full.
  assert.equal(await dialog.getByText("已充满",{exact:true}).count(),1)
  await set({batteries:[...parts].reverse()})
  const firstPart = dialog.locator(".bg-surface-secondary .flex.flex-wrap.items-center.justify-between").first()
  await firstPart.getByText("右耳",{exact:true}).waitFor()
  await header.filter({hasText:"已连接 满格"}).waitFor()
  await set({reportedFull:true,full:true,batteries:parts.map(part=>({...part,full:true}))})
  await header.filter({hasText:/^HID · 已充满$/}).waitFor()
  assert.equal(await dialog.getByText("已充满",{exact:true}).count(),2)
  await set({level:"Charging",charging:true,reportedFull:false,full:undefined})
  await header.filter({hasText:/^HID · 充电中$/}).waitFor()
  await set({level:"",percent:98})
  await header.filter({hasText:/^HID · 充电中 98%$/}).waitFor()
  const invalid = ["sleeping","error","unknown","offline"].map((status,i)=>({
    ...parts[0], name:"Part "+i, status, percent:97, level:"", charging:true,
  }))
  await set({batteries:invalid})
  await dialog.getByText("设备异常",{exact:true}).waitFor()
  for (const label of ["休眠","设备异常","未知","离线"])
    assert.equal(await dialog.getByText(label,{exact:true}).count(),1)
  assert.doesNotMatch(await dialog.innerText(),/97%|已充满/)
  await set({level:"Full",percent:100,charging:false,reportedFull:true,full:true,
    batteries:parts.map(part=>({...part,full:true}))})
  await header.filter({hasText:/^HID · 已充满$/}).waitFor()
  await page.keyboard.press("Escape")
  await dialog.waitFor({state:"detached"})
  await reading.getByText("已充满",{exact:true}).waitFor()
  // A single battery has no aggregate field and keeps the previous behavior.
  await set({batteries:undefined,reportedFull:undefined,full:undefined})
  await reading.getByText("满格",{exact:true}).waitFor()
  await set({full:true})
  await reading.getByText("已充满",{exact:true}).waitFor()
}

async function checkRePair(page) {
  await page.goto("http://127.0.0.1/index.html")
  await page.locator(".tile-inner").first().waitFor()
  await page.evaluate(() => {
    const same={name:"Twin",title:"Twin",via:"Bluetooth",kind:"keyboard"}
    window.setDeviceState(1, {...same,key:"bt:current"})
    window.setDeviceState(2, {...same,key:"bt:previous"})
  })
  const tile=page.locator('.tile-inner[data-device-key="bt:current"]')
  await tile.click()
  const panel=page.locator(".device-dialog")
  await panel.getByText("Twin",{exact:true}).waitFor()
  const link=panel.getByRole("button",{name:/接续旧配对/})
  assert.equal(await link.count(),0)
  await page.evaluate(() => {
    window.setDeviceState(1,{previousPairings:["bt:previous"]})
    window.setDeviceState(2,{connected:false,live:false,cachedAt:1700000000})
  })
  await link.click()
  const confirm=page.getByRole("alertdialog")
  await confirm.getByText("这是同一台设备吗？").waitFor()
  await confirm.getByRole("button",{name:"取消"}).click()
  assert.equal(await page.evaluate(()=>window.actions.some(a=>a.name==="reconnectPairing")),false)
  await link.click()
  await confirm.getByRole("button",{name:"接续旧配对"}).click()
  await panel.waitFor({state:"detached"})
  assert.deepEqual(await page.evaluate(()=>window.actions.filter(a=>a.name==="reconnectPairing").map(a=>a.data)),
    [{key:"bt:current",previous:"bt:previous"}])
}

async function checkHostBattery(page) {
  await page.goto("http://127.0.0.1/index.html")
  await page.locator(".tile-inner").first().waitFor()
  await page.evaluate(() => window.setDeviceState(1, {
    key:"windows:system-battery", name:"本机电池", title:"本机电池", via:"Windows",
    kind:"laptop", icon:"laptop", percent:80, charging:false, systemPower:"external",
  }))
  const tile = page.locator('.tile-inner[data-device-key="windows:system-battery"]')
  const state = tile.locator(".state")
  await state.filter({hasText:"已接通电源"}).waitFor()
  assert.equal(await state.locator(".lucide-zap").count(), 0)
  await page.evaluate(() => window.setDeviceState(1, {systemPower:"battery"}))
  await state.filter({hasText:"电池供电"}).waitFor()
  await page.evaluate(() => window.setDeviceState(1, {percent:0}))
  await state.locator(".lucide-circle-alert").waitFor()
  await page.evaluate(() => window.setDeviceState(1, {percent:47, systemPower:"external", charging:true}))
  await state.filter({hasText:"充电中"}).waitFor()
  await tile.click()
  await page.getByText("多块电池由 Windows 汇总。", {exact:false}).waitFor()
  assert.equal(await page.getByText("通信与节能", {exact:true}).count(), 0)
}

async function checkFirstRun(page) {
  await page.goto("http://127.0.0.1/index.html")
  await page.locator(".tile-inner").first().waitFor()
  await page.evaluate(() => {
    window.fakeCapture = true
    Object.assign(window.preferences, {welcome:true, hover:true, game_mode:"auto"})
    const api = window.__TAURI_INTERNALS__
    const invoke = api.invoke
    api.invoke = async (cmd, ...args) => {
      const result = await invoke.call(api, cmd, ...args)
      if (cmd === "snapshot") {
        result.undoPreferences = true
        if (window.noDevices) result.devices = []
      }
      return result
    }
    window.fire("changed")
  })
  const button = name => page.getByRole("button", {name, exact:true})
  await button("关闭提示").click()
  await page.waitForFunction(() => window.patches.some(p => p.welcome === false))
  await page.evaluate(() => { window.noDevices = true; window.fire("changed") })
  await button("导入配置").click()
  await page.getByRole("dialog").locator("textarea").waitFor()
  await page.keyboard.press("Escape")
  await page.getByRole("dialog").waitFor({state:"detached"})
  await page.locator(".sidebar").getByRole("button", {name:"设置", exact:true}).click()
  const box = page.locator(".settings-page.general details").filter({hasText:"选择要重置的设置"})
  await box.locator("summary").click()
  const reset = box.getByRole("button", {name:"恢复默认", exact:true})
  assert.equal(await reset.isDisabled(), true)
  await box.getByRole("switch", {name:"游戏模式"}).press("Space")
  const dialog = page.getByRole("alertdialog")
  await reset.click()
  await dialog.getByRole("button", {name:"取消"}).click()
  assert.equal(await page.evaluate(() => window.patches.some(p => p.resetGroups)), false)
  await reset.click()
  await dialog.getByRole("button", {name:"恢复默认"}).click()
  await page.waitForFunction(() => window.patches.some(p => JSON.stringify(p.resetGroups) === '["game"]'))
  await box.getByRole("button", {name:"恢复上次备份"}).click()
  await dialog.getByRole("button", {name:"恢复上次备份"}).click()
  await page.waitForFunction(() => window.patches.some(p => p.resetGroups === "undo"))
}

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

async function checkTrialReadout(page) {
  const size = page.viewportSize()
  await page.setViewportSize({width:480, height:360})
  await page.evaluate(() => {
    const api = window.__TAURI_INTERNALS__, invoke = api.invoke
    let reads = 0
    api.invoke = async (cmd, args, ...rest) => {
      if (cmd === "action" && args.name === "requestDevices") return []
      if (cmd === "profiles" && args.action === "trialProfile") {
        const profile = JSON.parse(args.data.json)
        return {profile, fingerprint:"a".repeat(64)}
      }
      if (cmd === "profiles" && args.action === "trialRead") {
        if (!args.data.confirmQuery || !args.data.confirm) throw Error("Missing consent")
        if (++reads === 3) throw Error("设备读取超时")
        const charging = reads === 2
        const cell = {name:"Main", online:true, percent:100, charging}
        return {reading:{percent:100, charging, batteries:[cell]}, release:0x0100}
      }
      return invoke.call(api, cmd, args, ...rest)
    }
    window.restoreTrialBridge = () => { api.invoke = invoke }
    window.fire("route", "support")
  })
  try {
    const dialog = page.getByRole("dialog").last()
    const click = name => dialog.getByRole("button", {name, exact:true}).click()
    await click("试用候选配置")
    await dialog.locator("#trial-issue").fill("123")
    const profile = {
      name:"Test keyboard", kind:"keyboard", intervalSec:60,
      source:{
        type:"input", vid:0x1234, pid:0x5678, usagePage:0xff01, usage:1, reportId:1, length:4, prefix:[2],
        query:{type:"output", bytes:[1,2,0,0], timeoutMs:500},
        batteries:[{name:"Main", encoding:"u8", mask:255, offset:2, min:0, max:100, inverted:false,
          charge:{offset:3, mask:4}}],
      },
    }
    await dialog.locator("#trial-json").fill(JSON.stringify(profile))
    await click("验证并导入")
    for (const label of ["100% 未充电", "100% 充电中", "设备读取超时"]) {
      await click("核对查询并试读")
      await page.getByRole("alertdialog").getByRole("button",{name:"允许本次查询"}).click()
      const result = dialog.getByText(label, {exact:true})
      await result.waitFor()
      // Playwright's visible state also matches text outside a scrollport.
      assert(await result.evaluate(el => new Promise(resolve => {
        const observer = new IntersectionObserver(([entry]) => {
          observer.disconnect()
          resolve(entry.intersectionRatio > 0.99)
        })
        observer.observe(el)
      })), label)
      if (label.startsWith("100%")) await dialog.locator("#trial-ref-0").fill("100%")
    }
    await click("关闭")
    await dialog.waitFor({state:"detached"})
  } finally {
    await page.evaluate(() => window.restoreTrialBridge())
    await page.setViewportSize(size)
  }
}

async function checkStandaloneImport(page) {
  // This receiver isn't in the installed library, nor attached to the PC.
  const profile = {
    id:"DA3C:E107", adapter:"DirectHid", name:"Desk sensor",
    config:{ icon:"mouse", flows:[{
      name:"Desk sensor", kind:"mouse", key:"hid:DA3C:E107", page:65296, usages:[17], sizes:[[0,8,8],[1,8,8]],
      steps:[{ op:"output", request:[71,3], padOutput:true, min:4, timeout:300, accept:[[0,0,72,72,255]] }],
      fields:[{ from:[0,2], charging:[[0,3,1,1,1]] }],
    }] },
  }
  await page.evaluate(() => {
    const api = window.__TAURI_INTERNALS__
    const invoke = api.invoke
    window.importActions = []
    let installed
    api.invoke = async function(cmd, args, ...rest) {
      if (cmd==="action" && args.name==="requestDevices") return [
        {ids:"1111:2222",model:"Other",connection:"USB HID",info:"Unrelated",suggested:true},
        {ids:"DA3C:E108",model:"Bluetooth variant",connection:"Bluetooth",info:"Other bus"},
        {ids:"DA3C:E108",model:"Target receiver",connection:"USB HID",info:"VID:PID DA3C:E108"},
      ]
      if (cmd !== "profiles") return invoke.call(this, cmd, args, ...rest)
      const {action, data} = args
      window.importActions.push({action, data})
      if (action==="ruleIndex") return installed ? [installed, {
        id:"auto:receiver",product:"auto:receiver",engine:"HID",name:"Receiver family",
        vendorScope:{vid:"DA3C",layout:{page:65535,usage:2,sizes:[[2,65,4096]]}},
      }, {
        id:"controls",product:"controls",engine:"Windows",name:"Controllers",
        hardwareModels:["2DC8:2072 8BitDo Ultimate 3 Controller for Xbox","3537:1015 GameSir Cyclone Pro"],
      }, {
        id:"audio",product:"audio",engine:"Windows",name:"Headphones",
        searchNames:["huawei freebuds 6"],
      }] : []
      if (action==="rulePreview") {
        const {id, name, adapter:engine, config} = JSON.parse(data.json)
        const flow = config.flows[0]
        Object.assign(config, {reports:[], transactions:[]})
        Object.assign(flow.steps[0], {attempts:1, delay:0, copy:[], ignore:[], waits:[], stale:[], stop:[]})
        Object.assign(flow.fields[0], {when:[], full:[], mask:255, shift:0, scale:1, divide:1, add:0})
        const imported = {batteryhubRule:1, id, engine, name, config, templates:{}, icon:null, source:{adapter:engine}}
        return {id, name, engine, imported, product:id, local:true, adding:true, revision:7, formats:1}
      }
      if (action==="ruleInstall") {
        const {id, engine, name} = data.file
        installed = {id, name, product:id, engine, local:true}
        return null
      }
      return invoke.call(this, cmd, args, ...rest)
    }
    window.restoreProfileBridge = () => { api.invoke = invoke }
  })
  const button = name => page.getByRole("button",{name, exact:true}).first()
  try {
    await button("导入配置").click()
    const dialog=page.getByRole("dialog").last()
    await dialog.locator('input[type=file]').setInputFiles({
      name:"Desk.json", mimeType:"application/json", buffer:Buffer.from(JSON.stringify(profile))
    })
    await button("打开配置").click()
    await button("添加到设备库").waitFor()
    assert.equal(await dialog.getByText("与本机规则相同").count(),0)
    assert.equal(await dialog.getByText("替换本机规则").count(),0)
    assert.equal(await page.evaluate(()=>window.importActions.filter(c=>/Install|Edit|Delete|^read$/.test(c.action)).length),0)
    await dialog.getByRole("textbox").first().fill("Desk sensor · 2")
    await button("添加到设备库").click()
    await page.getByText("本机导入",{exact:true}).first().waitFor()
    await page.getByText("Desk sensor · 2",{exact:true}).first().waitFor()
    const calls=await page.evaluate(()=>window.importActions.filter(c=>c.action==="ruleInstall"))
    assert.equal(calls.length,1)
    assert.equal(calls[0].data.rule,profile.id)
    assert.equal(calls[0].data.revision,7)
    assert.deepEqual(calls[0].data.file.config.flows[0].steps[0].request,[71,3])
    const search=page.locator('.shell[data-page="library"] .bh-bar input').first()
    const beforeSearch=await page.evaluate(()=>window.importActions.length)
    await search.fill("华为FreeBuds6")
    await page.locator("li.library-row").getByText("huawei freebuds 6",{exact:true}).waitFor()
    for (const q of ["VID_2DC8&PID_2072","八位堂 Ultimate 3"]) {
      await search.fill(q)
      const row=page.locator("li.library-row").filter({hasText:"Controllers"})
      await row.getByText("2DC8:2072 8BitDo Ultimate 3 Controller for Xbox",{exact:true}).waitFor()
      assert.doesNotMatch(await row.innerText(),/GameSir/)
      assert.equal(await page.locator('li[role="status"]').count(),0)
    }
    assert.equal(await page.evaluate(()=>window.importActions.length),beforeSearch)
    await search.fill("VID_DA3C&PID_E107")
    const hint=page.locator('li[role="status"]')
    await page.locator("li.library-row").filter({hasText:"DA3C:E107"}).waitFor()
    assert.equal(await hint.count(),0)
    await search.fill("da3c:e108")
    await hint.getByText(/FFFF:0002.*Feature 65–4096/).waitFor()
    assert.equal(await page.locator("li.library-row").count(),0)
    await hint.getByRole("button",{name:"申请设备支持"}).click()
    await page.waitForFunction(()=>document.querySelector("#request-model")?.value==="Target receiver")
    await page.keyboard.press("Escape")
    await page.locator("#request-model").waitFor({state:"hidden"})
    await hint.getByRole("button",{name:"查看",exact:true}).click()
    await page.locator("li.library-row").filter({hasText:"Receiver family"}).waitFor()
    await search.fill("")
    // Support requests can include the same unlisted rule as an attachment.
    // An issue number enables a feedback link but never grants a test result.
    await page.evaluate(()=>window.fire("route","support"))
    await button("试用候选配置").click()
    const rule2 = structuredClone(profile)
    rule2.id = "DA3C:E108"
    rule2.config.flows[0].key = "hid:" + rule2.id
    await page.locator("#trial-json").fill(JSON.stringify(rule2))
    await button("打开配置").click()
    await button("取消").click()
    assert.equal(await page.locator("#trial-json").inputValue(),JSON.stringify(rule2))
    await page.locator("#trial-issue").fill("#123")
    await button("打开配置").click()
    await button("添加到设备库").click()
    await button("回到原申请反馈结果").waitFor()
    assert.equal(await page.evaluate(()=>window.actions.filter(a=>a.name==="requestFeedback").length),0)
    assert.equal(await page.evaluate(()=>window.importActions.filter(c=>/trialProfile|trialRead/.test(c.action)).length),0)
    const installed=await page.evaluate(()=>window.importActions.filter(c=>c.action==="ruleInstall").map(c=>c.data.rule))
    assert.deepEqual(installed,[profile.id,rule2.id])
    await button("回到原申请反馈结果").click()
    await page.waitForFunction(()=>window.actions.some(a=>a.name==="requestFeedback" && a.data.issue===123))
    await dialog.getByRole("button",{name:"关闭",exact:true}).click()
    await page.locator("#trial-json").waitFor({state:"hidden"})
  } finally {
    await page.evaluate(()=>window.restoreProfileBridge())
  }
}

function imageFixture(page) {
  // In-memory fixtures only. No file path or original encoded image should
  // reach the preferences sent to the native shell.
  return async (type, fill) => {
    const data = await page.evaluate(({type, fill}) => {
      const canvas=document.createElement("canvas")
      canvas.width=120
      canvas.height=60
      const ctx=canvas.getContext("2d")
      if(fill) {
        ctx.fillStyle=fill
        ctx.fillRect(0,0,120,60)
      }
      return canvas.toDataURL("image/"+type).split(",")[1]
    }, {type,fill})
    return {name:"fixture."+type,mimeType:"image/"+type,buffer:Buffer.from(data,"base64")}
  }
}

async function importIcons(page, device, tray, dock, pref) {
  const fixture = imageFixture(page)
  const button=(area,name)=>area.getByRole("button",{name,exact:true})
  const choose = async (area, file) => {
    const chooser = page.waitForEvent("filechooser")
    await button(area,"导入图片").click()
    await (await chooser).setFiles(file)
  }
  const confirm = async area => {
    await button(area,"确认导入").click()
    await area.locator(".channel-preview .taskbar-preview canvas").waitFor()
    await page.waitForFunction(tray=>window.badgeRequests.some(req=>
      req.key==="k1" && req.tray===tray && req.draft?.[tray?"tray_image":"dock_image"]?.length===32768
    ),area===tray)
  }
  const png = await fixture("png","rgba(255,0,0,0.5)")
  await button(device,"托盘外观").click()
  await choose(tray,{...png,buffer:Buffer.from("bad file")})
  await tray.getByRole("alert").filter({hasText:/有效的 PNG/}).waitFor()
  const huge=Buffer.from(png.buffer)
  huge.writeUInt32BE(4097,16)
  await choose(tray,{...png,buffer:huge})
  await tray.getByRole("alert").filter({hasText:/4096/}).waitFor()
  await choose(tray,await fixture("png",null))
  await tray.getByRole("alert").filter({hasText:/完全透明/}).waitFor()
  assert(await button(tray,"确认导入").isDisabled())
  await button(tray,"取消").click()
  await choose(tray,await fixture("jpeg","#ffd500"))
  const imported = tray.locator(".image-adjust .display-image-icon")
  await imported.waitFor()
  assert(await imported.evaluate(c=>c.width===Math.round(64*devicePixelRatio) && c.height===c.width))
  await button(tray,"取消").click()
  assert.equal((await pref()).tray_image,null)
  await choose(tray,png)
  await tray.getByRole("slider").press("End")
  await confirm(tray)
  const pixels=(await pref()).tray_image
  assert.match(pixels,/^[0-9a-f]{32768}$/)
  const pixel=(x,y)=>pixels.slice((y*64+x)*8,(y*64+x+1)*8)
  assert.equal(pixel(0,32),"00000000")
  assert.equal(pixel(1,32),"ff000080")
  assert.equal(pixel(62,32),"ff000080")
  assert.equal(pixel(63,32),"00000000")
  assert.equal(pixel(32,15),"00000000")
  assert.equal(pixel(32,16),"ff000080")
  assert.equal(pixel(32,47),"00000000")
  await page.waitForFunction(()=> {
    const c=document.querySelector('[data-icon-channel="tray"] .channel-preview canvas')
    return c?.width===Math.round(16*devicePixelRatio) &&
      c.getContext("2d").getImageData(c.width/2,c.height/2,1,1).data[3]===128
  })
  assert.deepEqual(await tray.locator(".channel-preview canvas").evaluate(c=>
    Array.from(c.getContext("2d").getImageData(c.width/2,c.height/2,1,1).data)),[255,0,0,128])
  await changeTraySide(page, '[data-icon-channel="tray"] .channel-preview canvas', [24,32])
  const webp=await fixture("webp","#00ffff")
  await button(device,"任务栏外观").click()
  await choose(dock,webp)
  await confirm(dock)
  const both=await pref()
  assert.match(both.dock_image,/^[0-9a-f]{32768}$/)
  assert.notEqual(both.dock_image,pixels)
  assert.equal(both.tray_image,pixels)
  assert(!JSON.stringify(both).includes("fixture."))
  await button(device,"托盘外观").click()
  await button(tray,"移除图片").click()
  await button(tray,"移除图片").waitFor({state:"detached"})
  assert.equal((await pref()).tray_image,null)
  assert.equal((await pref()).dock_image,both.dock_image)
  // All paths back to a built-in design clear this side only.
  for (const name of ["圆环","键盘","#f472b6"]) {
    await choose(tray,png)
    await confirm(tray)
    await button(tray,name).click()
    await button(tray,"移除图片").waitFor({state:"detached"})
    assert.equal((await pref()).tray_image,null)
    assert.equal((await pref()).dock_image,both.dock_image)
  }
  await button(device,"任务栏外观").click()
  await button(dock,"图标＋电量条").click()
  await button(dock,"移除图片").waitFor({state:"detached"})
  assert.equal((await pref()).dock_image,null)
}

async function checkInterruptedDrag(page, layer) {
  for (const reason of ["Escape","blur","hidden","cancel"]) {
    await layer.scrollIntoViewIfNeeded()
    const start=await layer.boundingBox()
    const x=start.x+start.width/2, y=start.y+start.height/2
    await page.mouse.move(x,y)
    await page.mouse.down()
    try {
      await page.mouse.move(x+34,y+16,{steps:4})
      const moved=await layer.boundingBox()
      assert(moved.x>start.x+5,"preview follows pointer")
      if (reason==="Escape") await page.keyboard.press("Escape")
      if (reason==="blur") await page.evaluate(()=>window.dispatchEvent(new Event("blur")))
      if (reason==="hidden") await page.evaluate(()=>{window.hide(true);window.hide(false)})
      if (reason==="cancel") await layer.dispatchEvent("pointercancel",{pointerId:1})
    } finally {
      await page.mouse.up()
    }
    await page.waitForFunction(({nodeClass,kind,left})=>{
      const node = document.querySelector("." + nodeClass + '[data-layer-kind="' + kind + '"]')
      return node && Math.abs(node.getBoundingClientRect().left-left)<1
    },{nodeClass:await layer.getAttribute("class"),kind:await layer.getAttribute("data-layer-kind"),left:start.x})
    assert.equal(await page.getByRole("alertdialog").count(),0,reason)
  }
}

// Simulate a shell transition independently of the WebView scale. Do
// not trigger the app's normal scan event or resize the editor.
async function changeTraySide(page, selector, sides) {
  const ratio = await page.evaluate(()=>devicePixelRatio)
  for (const side of [...sides,16]) {
    await page.evaluate(n=>{ window.traySide=n; window.fire("tray-raster") }, side)
    await page.waitForFunction(([selector,n])=>{
      const c = document.querySelector(selector)
      return c?.width===n && c.height===n && Math.abs(c.getBoundingClientRect().width * devicePixelRatio - n)<0.1
    },[selector,side])
  }
  assert.equal(await page.evaluate(()=>devicePixelRatio),ratio)
}

async function checkBulkIconReset(page, tab) {
  await page.evaluate(()=>{
    window.savedPrefs = structuredClone(window.devicePrefs)
    for (const key of ["k1","k2"]) Object.assign(window.devicePrefs[key],
      {tray_color:"#123456", dock_color:"#654321", dock_floating:true})
    window.fire("changed")
  })
  const dialog = page.getByRole("alertdialog")
  const button = area => area.getByRole("button",{name:"恢复默认样式",exact:true})
  const tray = button(page.locator(".tray-defaults"))
  await tray.click()
  await dialog.getByRole("button",{name:"取消",exact:true}).click()
  assert.equal(await page.evaluate(()=>window.devicePrefs.k1.tray_color),"#123456")
  await page.evaluate(()=>window.rejectBulkReset=true)
  await tray.click()
  await button(dialog).click()
  await page.getByText("Reset failed",{exact:true}).first().waitFor()
  assert.equal(await page.evaluate(()=>window.devicePrefs.k2.tray_color),"#123456")
  await page.evaluate(()=>window.rejectBulkReset=false)
  await tray.click()
  await button(dialog).click()
  await page.waitForFunction(()=>Object.values(window.devicePrefs).every(p=>p.tray_color==null))
  await page.locator(".tray-defaults button:disabled").filter({hasText:"恢复默认样式"}).waitFor()
  assert(await page.evaluate(()=>window.devicePrefs.k2.dock_color==="#654321" && window.preferences.device_tray_style==="glyph"))
  await tab("任务栏与屏幕")
  await button(page.locator(".taskbar-devices")).click()
  await button(dialog).click()
  await page.waitForFunction(()=>Object.values(window.devicePrefs).every(p=>p.dock_color==null))
  await page.locator(".taskbar-devices button:disabled").filter({hasText:"恢复默认样式"}).waitFor()
  assert(await page.evaluate(()=>window.devicePrefs.k1.dock_floating))
  await page.evaluate(()=>{
    for (const [k,p] of Object.entries(window.devicePrefs)) {
      for (const field of Object.keys(p)) delete p[field]
      Object.assign(p,window.savedPrefs[k])
    }
    delete window.savedPrefs
    window.fire("changed")
  })
  await tab("托盘")
}

async function checkTrayModes(page) {
  const root = page.locator(".tray-defaults")
  const icon = page.locator(".icon-studio")
  const tray = root.locator(".tray-current")
  const press = (name, area=root) => area.getByRole("button",{name,exact:true}).click()
  const active = name => root.getByRole("button",{name,exact:true,pressed:true}).waitFor()
  const prefs = () => page.evaluate(()=>window.preferences)
  const focus = async name => {
    await root.locator(".tray-source button").click()
    await page.getByRole("option",{name,exact:true}).click()
  }
  const reset = async () => {
    await press("恢复预设")
    await press("恢复预设",page.getByRole("alertdialog"))
    await root.locator(".tray-faces").waitFor()
  }
  await active("单个图标")
  await tray.getByRole("img",{name:/^Test 17 · /}).waitFor()
  assert.equal(await tray.locator("canvas").count(),1)
  assert.equal(await tray.innerText(),"")
  assert.equal((await tray.locator("canvas").boundingBox()).width,16)
  await page.waitForFunction(()=>[".tray-current",".tray-faces"].every(s=>{
    const canvas=document.querySelector(s+" canvas")
    const n=s===".tray-current"?16:Math.round(26*devicePixelRatio)
    return canvas?.width===n && canvas.height===n && canvas.getContext("2d").getImageData(15,15,1,1).data[3]===128
  }))
  await page.waitForFunction(()=>{
    const tiles = [...document.querySelectorAll('.tray-faces[data-single="true"] canvas')]
    return tiles.length===7 && tiles.every((c,i)=>c.width===Math.round((i<4?26:32)*devicePixelRatio))
  })
  await changeTraySide(page, ".tray-current canvas", [20,24,28,32])
  const original=await tray.locator("canvas").evaluate(c=>c.toDataURL())
  await press("放大至两倍")
  await page.waitForFunction(()=>document.querySelector(".tray-current canvas")?.width===32)
  assert.equal((await tray.locator("canvas").boundingBox()).width,32)
  assert.notEqual(await tray.locator("canvas").evaluate(c=>c.toDataURL()),original)
  await press("查看原尺寸")
  await page.waitForFunction(()=>document.querySelector(".tray-current canvas")?.width===16)
  assert.equal(await tray.locator("canvas").evaluate(c=>c.toDataURL()),original)
  assert.equal((await tray.locator("canvas").boundingBox()).width,16)
  await focus("Test 2")
  await tray.getByRole("img",{name:/^Test 2 · /}).waitFor()
  await tray.getByRole("button",{name:/^设计合并图标 · Test 2/}).click()
  await icon.waitFor()
  assert.equal(await icon.locator(".icon-design-target").count(),0,"combined icon has no per-device targets")
  await changeTraySide(page, ".icon-real canvas", [28,20])
  await press("取消设计",icon)
  await icon.waitFor({state:"detached"})
  await page.evaluate(()=>window.setDeviceState(2,{live:false,connected:false}))
  await tray.getByRole("img",{name:/^Test 17 · /}).waitFor()
  await page.evaluate(()=>window.setDeviceState(2,{live:true,connected:true}))
  await tray.getByRole("img",{name:/^Test 2 · /}).waitFor()
  await press("数字")
  await root.locator('input[type=color]').fill("#ae532a")
  await press("每台设备一个图标")
  await active("图标＋电量环")
  await root.getByRole("group",{name:"电量环颜色",exact:true}).waitFor()
  await press("图标＋电量条")
  await active("图标＋电量条")
  const automatic = root.getByRole("switch",{name:"自动显示托盘图标",exact:true})
  assert(await automatic.isChecked())
  await root.getByText("自动显示托盘图标",{exact:true}).click()
  await page.waitForFunction(()=>window.preferences.tray_auto_show===false)
  assert(!await automatic.isChecked())
  await automatic.press("Space")
  await page.waitForFunction(()=>window.preferences.tray_auto_show===true)
  await root.getByRole("group",{name:"电量条颜色",exact:true}).waitFor()
  await root.getByText("彩色条越长，剩余电量越多。低电时电量条变色。").waitFor()
  await tray.locator("canvas").nth(7).waitFor()
  assert.equal(await tray.innerText(),"")
  await press("下一组图标")
  await tray.locator("[data-device-icon=k15]").waitFor()
  await press("下一组图标")
  await tray.locator("[data-device-icon=k17]").click()
  const target = icon.getByRole("button", { name: /设计对象$/ })
  await target.filter({hasText:"仅此设备 · Test 17"}).waitFor()
  const checkTarget = async () => {
    const metrics = await target.evaluate(el => {
      const value = el.querySelector(".select__value")
      const rect = el.getBoundingClientRect(), box = value.getBoundingClientRect()
      return [getComputedStyle(value).textAlign, Math.abs(box.left+box.right-rect.left-rect.right),
        Math.abs(box.top+box.bottom-rect.top-rect.bottom), box.width, el.scrollWidth-el.clientWidth]
    })
    const [align, dx, dy, width, overflow] = metrics
    assert(align==="center" && dx<=2 && dy<=2 && width>16 && overflow<=1, "Design target "+metrics)
  }
  await checkTarget()
  const previewState = async (name, mode) => {
    await icon.getByRole("button",{name:/^预览状态 · /}).click()
    await page.getByRole("menuitem",{name,exact:true}).click()
    await page.waitForFunction(reading=>window.canvasRequests.some(s=>s.key==="k17" && s.reading===reading), mode)
  }
  await previewState("未连接","offline")
  await previewState("暂无读数","unknown")
  await previewState("设备读数","device")
  await icon.locator(".icon-reading-control").getByText("66%",{exact:true}).waitFor()
  await page.evaluate(()=>window.setDeviceState(17,{connected:false,live:false}))
  await icon.locator(".icon-reading-control").getByText("未连接",{exact:true}).waitFor()
  await page.evaluate(()=>window.setDeviceState(17,{connected:true,live:true}))
  await previewState("示例电量","sample")
  await icon.getByRole("slider",{name:"示例电量",exact:true}).press("Home")
  await page.waitForFunction(()=>window.canvasRequests.some(s=>s.key==="k17" && s.reading==="sample" && s.percent===0))
  assert(!await page.evaluate(()=>window.devicePrefs.k17.tray_layout))
  assert(await icon.getByRole("button",{name:"撤销",exact:true}).isDisabled())
  await icon.locator("[data-add=text]").click()
  await icon.getByLabel("文字内容",{exact:true}).fill("B17")
  const switchTo = async label => {
    await target.click()
    await page.getByRole("option",{name:label,exact:true}).click()
  }
  await switchTo("仅此设备 · Test 16")
  await press("继续编辑",page.getByRole("alertdialog"))
  assert.match(await target.innerText(),/Test 17/)
  await switchTo("仅此设备 · Test 16")
  await press("保存并切换",page.getByRole("alertdialog"))
  await target.filter({hasText:"仅此设备 · Test 16"}).waitFor()
  assert.equal(await icon.locator('[data-layer-kind="text"]').count(),0)
  assert.equal(await page.evaluate(()=>window.devicePrefs.k17.tray_layout.items.at(-1).text),"B17")
  assert(!await page.evaluate(()=>window.devicePrefs.k16.tray_layout))
  assert(!(await prefs()).device_tray_layout)
  await switchTo("通用样式（跟随默认的设备）")
  await target.filter({hasText:"通用样式"}).waitFor()
  await press("取消设计",icon)
  await icon.waitFor({state:"detached"})
  await press("上一组图标")
  await press("上一组图标")
  await tray.locator("[data-device-icon=k0]").waitFor()
  await press("选择设备设计")
  const searchDevice = page.locator(".tray-device-picker").getByRole("searchbox")
  await searchDevice.fill("找不到这里的设备")
  await page.locator(".tray-device-picker").getByText("未找到设备").waitFor()
  await searchDevice.fill("鼠标 １７")
  await page.getByRole("menuitem",{name:/^Test 17/}).waitFor()
  assert.equal(await page.locator(".tray-device-picker [role=menuitem]").count(),1)
  await searchDevice.press("ArrowDown")
  await searchDevice.press("Enter")
  await target.filter({hasText:"仅此设备 · Test 17"}).waitFor()
  await icon.locator('[data-layer-kind="text"]').waitFor()
  await page.setViewportSize({width:480,height:360})
  await checkTarget()
  const board = icon.locator(".icon-studio-art")
  const inView = async () => {
    const rect=await board.boundingBox()
    assert(rect.width>80 && rect.height>80)
    assert(rect.x>=0 && rect.y>=0 && rect.x+rect.width<=480 && rect.y+rect.height<=360)
    assert(await icon.locator(".icon-body").evaluate(el=>el.scrollWidth<=el.clientWidth+1 && el.scrollHeight<=el.clientHeight+1))
  }
  await inView()
  await press("图层",icon)
  await icon.locator(".icon-stack-items button").filter({hasText:"B17"}).click()
  await inView()
  assert.equal(await icon.getByLabel("文字内容",{exact:true}).inputValue(),"B17")
  await press("元素",icon)
  await icon.locator("[data-add=ring]").dragTo(board)
  await icon.locator('[data-layer-kind="ring"]').waitFor()
  await inView()
  await press("撤销",icon)
  await press("取消设计",icon)
  await icon.waitFor({state:"detached"})
  await page.setViewportSize({width:1120,height:758})
  await press("仅彩色图标")
  await root.getByRole("group",{name:"图标颜色",exact:true}).waitFor()
  await root.getByText("不显示电量条。低电时图标变色，悬停可查看电量。").waitFor()
  await page.evaluate(()=>window.rejectInk=true)
  await press("#f472b6")
  await root.getByRole("alert").filter({hasText:"Color failed"}).waitFor()
  await active("#58a6ff")
  await page.evaluate(()=>{
    window.rejectInk=false
    window.resume=undefined
    window.blockNext=true
  })
  await press("#9470ff")
  await page.waitForFunction(()=>!!window.resume)
  await press("#34d4cf")
  await press("设计通用样式")
  const layers = () => icon.locator(".icon-hit").evaluateAll(list=>list.map(el=>el.dataset.layerKind))
  await icon.locator(".icon-hit").first().waitFor()
  assert.deepEqual(await layers(),["icon"])
  await page.waitForFunction(()=>window.canvasRequests.some(s=>s.layout.items[0]?.color==="#34d4cf"))
  await page.evaluate(()=>{
    window.resume()
    window.resume=undefined
  })
  await press("载入预设",icon)
  await page.getByRole("menuitem",{name:"图标＋电量条",exact:true}).click()
  await icon.locator("[data-layer-kind=bar]").waitFor()
  assert.deepEqual(await layers(),["icon","bar"])
  await icon.locator("[data-layer-kind=icon]").click()
  assert(await icon.getByRole("button",{name:"横向",exact:true,pressed:true}).isVisible())
  const followIcon=icon.getByRole("button",{name:"跟随设备",exact:true})
  assert.equal(await followIcon.getAttribute("aria-pressed"),"true")
  await press("鼠标",icon)
  await page.waitForFunction(()=>window.canvasRequests.some(s=>s.layout.items[0]?.icon==="mouse" && s.layout.items[0].iconFit==="wide"))
  assert.equal(await followIcon.getAttribute("aria-pressed"),"false")
  await press("撤销",icon)
  assert.equal(await followIcon.getAttribute("aria-pressed"),"true")
  await press("浅色背景",icon)
  await page.waitForFunction(()=>window.canvasRequests.some(s=>s.light && s.layout.items[0]?.iconFit==="wide"))
  await icon.locator("[data-layer-kind=bar]").click()
  const rect = kind => icon.locator("[data-layer-kind="+kind+"]").boundingBox()
  const originalMark = await rect("icon")
  await press("从下到上",icon)
  const smaller = await rect("icon")
  assert((await rect("bar")).x > smaller.x + smaller.width)
  await press("适配画布",icon)
  assert((await rect("bar")).height > smaller.height)
  await press("撤销",icon)
  await press("撤销",icon)
  assert.deepEqual(await rect("icon"),originalMark)
  await icon.getByText("轨道跟随任务栏",{exact:true}).click()
  assert(!await icon.getByRole("switch",{name:"轨道跟随任务栏",exact:true}).isChecked())
  await icon.getByLabel("轨道颜色",{exact:true}).fill("#882244")
  const trackSlider=icon.getByRole("slider",{name:"轨道不透明度",exact:true})
  assert.equal(await trackSlider.inputValue(),"25")
  await trackSlider.press("End")
  await page.waitForFunction(()=>window.canvasRequests.some(s=>s.layout.items[1]?.trackOpacity===100
    && s.layout.items[1].track==="#882244" && !s.layout.items[1].trackAuto))
  await press("撤销",icon)
  await press("撤销",icon)
  await press("撤销",icon)
  await press("撤销",icon)
  assert.deepEqual(await layers(),["icon"])
  await icon.locator("[data-add=bar]").click()
  // Pause monitor snapshots across multiple saves and target changes.
  // The next canvas must inherit the exact design that just succeeded.
  await page.evaluate(()=>{
    Object.assign(window.devicePrefs.k17,{dock_color:"#00beef",display_location:"both",show_offline_icons:false})
    window.blockNext=true
    window.fire("changed")
  })
  await page.waitForFunction(()=>!!window.resume)
  await switchTo("仅此设备 · Test 16")
  await press("保存并切换",page.getByRole("alertdialog"))
  await target.filter({hasText:"Test 16"}).waitFor()
  assert.deepEqual(await layers(),["icon","bar"])
  assert.equal(await icon.getByRole("button",{name:"恢复跟随"}).count(),0)
  await icon.locator("[data-add=ring]").click()
  await switchTo("仅此设备 · Test 17")
  await press("保存并切换",page.getByRole("alertdialog"))
  await target.filter({hasText:"Test 17"}).waitFor()
  await icon.locator('[data-layer-kind="text"]').waitFor()
  await switchTo("仅此设备 · Test 16")
  await target.filter({hasText:"Test 16"}).waitFor()
  assert.deepEqual(await layers(),["icon","bar","ring"])
  await switchTo("仅此设备 · Test 17")
  await target.filter({hasText:"Test 17"}).waitFor()
  await press("恢复跟随",icon)
  await press("取消",page.getByRole("alertdialog"))
  assert.equal(await page.evaluate(()=>window.devicePrefs.k17.tray_layout.items.at(-1).text),"B17")
  await page.evaluate(()=>window.rejectRestore=true)
  await press("恢复跟随",icon)
  await press("恢复跟随",page.getByRole("alertdialog"))
  await icon.getByText(/Restore failed/).waitFor()
  assert.equal(await page.evaluate(()=>window.devicePrefs.k17.tray_layout.items.at(-1).text),"B17")
  await page.evaluate(()=>window.rejectRestore=false)
  await press("恢复跟随",icon)
  await press("恢复跟随",page.getByRole("alertdialog"))
  await icon.waitFor({state:"detached"})
  const resetDevice=await page.evaluate(()=>window.devicePrefs.k17)
  for (const k of ["tray_layout","tray_icon","tray_image","tray_style","tray_color"]) assert.equal(resetDevice[k],null)
  assert.equal(resetDevice.dock_color,"#00beef")
  assert.equal(resetDevice.display_location,"both")
  assert.equal(resetDevice.show_offline_icons,false)
  assert.equal(await page.evaluate(()=>window.devicePrefs.k16.tray_layout.items.at(-1).kind),"ring")
  await press("选择设备设计")
  await page.getByRole("menuitem",{name:/^Test 17 跟随通用/}).click()
  await target.filter({hasText:"Test 17"}).waitFor()
  assert.deepEqual(await layers(),["icon","bar"])
  await press("从…复制",icon)
  await copyDesign(page,"Test 16")
  assert.deepEqual(await layers(),["icon","bar","ring"])
  await press("撤销",icon)
  assert.deepEqual(await layers(),["icon","bar"])
  assert.equal(await page.evaluate(()=>window.devicePrefs.k17.tray_layout),null)
  await press("取消设计",icon)
  await icon.waitFor({state:"detached"})
  await page.evaluate(()=>{window.resume();window.resume=undefined})
  await root.locator(".channel-result").waitFor()
  assert.equal(await root.locator(".tray-template-samples[data-dark=true] canvas").count(),5)
  await page.waitForFunction(()=>{
    const tiles = [...document.querySelectorAll(".tray-template-samples canvas")]
    return tiles.length>0 && tiles.every(c=>Math.abs(c.width-c.getBoundingClientRect().width*devicePixelRatio)<=1)
  })
  const device = (await prefs()).device_tray_layout
  assert.equal(device.items[0].color,"#34d4cf")
  assert.equal(device.items[0].tone,"adaptive")
  assert.equal(device.items.at(-1).kind,"bar")
  await press("单个图标")
  await active("数字")
  assert.equal(await root.locator('input[type=color]').inputValue(),"#ae532a")
  assert.equal((await prefs()).tray_focus,"k2")
  await press("设计合并图标")
  await icon.locator("[data-layer-kind=reading]").waitFor()
  assert.deepEqual(await layers(),["shape","reading"])
  await icon.locator("[data-add=text]").click()
  await page.evaluate(()=>window.rejectDesign=true)
  await press("保存设计",icon)
  await icon.getByText(/Save failed/).waitFor()
  assert.equal((await prefs()).single_tray_layout,undefined)
  await page.evaluate(()=>window.rejectDesign=false)
  await press("保存设计",icon)
  await root.locator(".channel-result").waitFor()
  const single = (await prefs()).single_tray_layout
  assert.equal(single.items[0].color,"#ae532a")
  assert.equal(single.items[1].tone,"contrast")
  assert.equal(single.items.at(-1).kind,"text")
  await press("每台设备一个图标")
  await press("设计通用样式")
  assert.equal(await icon.locator("[data-layer-kind=bar]").count(),1)
  assert.equal(await icon.locator("[data-layer-kind=text]").count(),0)
  await press("取消设计",icon)
  await icon.waitFor({state:"detached"})
  assert.deepEqual((await prefs()).device_tray_layout,device)
  await reset()
  await active("仅彩色图标")
  assert.equal((await prefs()).device_tray_color,"#34d4cf")
  assert.deepEqual((await prefs()).single_tray_layout,single)
  await press("单个图标")
  await reset()
  await active("数字")
  await focus("自动显示最低电量")
  assert.equal((await prefs()).tray_focus,null)
}

async function checkTaskbarDesigner(page) {
  const icon = page.locator(".icon-studio")
  const btn = (name, area=icon) => area.getByRole("button",{name,exact:true})
  const pref = key => page.evaluate(key=>window.devicePrefs[key],key)
  const open = n => btn("设计任务栏图标 · Test "+n,page).click()
  const target = icon.getByRole("button",{name:/设计对象$/})
  const switchTo = async n => {
    await target.click()
    await page.getByRole("option",{name:"任务栏图标 · Test "+n,exact:true}).click()
  }
  const marks = () => icon.locator(".icon-hit").evaluateAll(els=>els.map(el=>el.dataset.layerKind))
  const row = n => page.locator('[data-taskbar-design="k'+n+'"]')
  await row(0).scrollIntoViewIfNeeded()
  await page.waitForFunction(()=>document.querySelector('[data-taskbar-design="k0"] canvas')?.width===Math.round(81*devicePixelRatio))
  assert(!(await page.evaluate(()=>window.badgeRequests.some(s=>s.key==="k17"))),"off-screen previews stay lazy")
  // A taskbar resize can change rendering without a battery change. Use
  // the published surface, including on a different screen from settings.
  await page.evaluate(()=>window.setDeviceState(0,{taskbar:{display:2, floating:false,
    temporary:false, surface:{dpi:144,width:1920,height:38}}}))
  await page.waitForFunction(()=>document.querySelector('[data-taskbar-design="k0"] canvas')?.height===38)
  await page.evaluate(()=>window.setDeviceState(0,{taskbar:{display:2, floating:false,
    temporary:false, surface:{dpi:144,width:48,height:1080}}}))
  await page.waitForFunction(()=>document.querySelector('[data-taskbar-design="k0"] canvas')?.width===48)
  await page.evaluate(()=>window.setDeviceState(0,{taskbar:undefined}))
  await page.waitForFunction(()=>document.querySelector('[data-taskbar-design="k0"] canvas')?.width===Math.round(81*devicePixelRatio))
  const first = await pref("k0"), a = await pref("k16"), b = await pref("k17")
  const search=page.locator(".taskbar-device-tools").getByRole("searchbox")
  await search.fill("鼠标 １６")
  await row(0).waitFor({state:"detached"})
  assert.equal(await page.locator("[data-taskbar-design]").count(),1)
  await open(16)
  await target.filter({hasText:"Test 16"}).waitFor()
  assert.deepEqual(await marks(),["icon","reading","bar"])
  await btn("清空画布").click()
  await icon.locator("[data-add=text]").click()
  await icon.getByLabel("文字内容",{exact:true}).fill("A16")
  await page.evaluate(()=>{
    window.resume=undefined
    window.blockNext=true
    window.fire("changed")
  })
  await page.waitForFunction(()=>!!window.resume)
  await switchTo(17)
  await btn("保存并切换",page.getByRole("alertdialog")).click()
  await target.filter({hasText:"Test 17"}).waitFor()
  assert.deepEqual(await marks(),["icon","reading","bar"])
  await btn("从…复制").click()
  await copyDesign(page,"Test 16",{search:"Test 16"})
  assert.deepEqual(await marks(),["text"])
  assert.deepEqual(await pref("k17"),b)
  await btn("撤销").click()
  assert.deepEqual(await marks(),["icon","reading","bar"])
  await btn("重做").click()
  await icon.locator("[data-layer-kind=text]").click()
  const field=icon.getByLabel("文字内容",{exact:true})
  assert.equal(await field.inputValue(),"A16")
  await field.fill("B17")
  await page.evaluate(()=>window.rejectDesign=true)
  await btn("保存设计").click()
  await icon.getByText(/Save failed/).waitFor()
  assert.deepEqual(await pref("k17"),b)
  await page.evaluate(()=>window.rejectDesign=false)
  await btn("保存设计").click()
  await icon.waitFor({state:"detached"})
  const searchControl=page.locator(".taskbar-device-tools .search-field__group")
  assert(await searchControl.evaluate(el=>el.scrollWidth<=el.clientWidth+1))
  await searchControl.getByRole("button").click()
  assert.equal(await search.inputValue(),"")
  await open(17)
  await icon.locator("[data-layer-kind=text]").waitFor()
  assert.equal((await pref("k16")).dock_layout.items[0].text,"A16")
  assert.equal((await pref("k17")).dock_layout.items[0].text,"B17")
  assert.deepEqual((await pref("k16")).tray_layout,a.tray_layout)
  await page.evaluate(()=>{window.resume();window.resume=undefined})
  await btn("恢复默认外观").click()
  await btn("取消",page.getByRole("alertdialog")).click()
  assert.equal((await pref("k17")).dock_layout.items[0].text,"B17")
  await btn("恢复默认外观").click()
  await btn("恢复默认外观",page.getByRole("alertdialog")).click()
  await icon.waitFor({state:"detached"})
  const reset=await pref("k17")
  for(const k of ["dock_layout","dock_icon","dock_style","dock_image","dock_color","dock_label","dock_size"]) assert.equal(reset[k],null)
  for(const k of ["display_location","tray_layout","show_offline_icons","dock_position","dock_floating"]) assert.deepEqual(reset[k],b[k])
  assert.deepEqual(await pref("k0"),first)
  const original=page.viewportSize()
  for(const width of [480,720,1120]) {
    await page.setViewportSize({width,height:620})
    await row(16).scrollIntoViewIfNeeded()
    assert(await row(16).evaluate(node=>[node,node.parentNode,node.closest(".taskbar-devices")]
      .every(el=>el.scrollWidth<=el.clientWidth+1)), "taskbar design row fits at "+width)
  }
  await page.setViewportSize(original)
}

async function checkSameNames(page) {
  const tab = name => page.getByRole("tab",{name,exact:true}).click()
  const btn = name => page.getByRole("button",{name,exact:true})
  const studio = page.locator(".icon-studio")
  await page.evaluate(()=>{
    window.devicePrefs.k9.display_location="taskbar"
    window.setDeviceState(8,{via:"USB",title:"Twins"})
    window.setDeviceState(9,{via:"BLE",title:"Twins"})
  })
  await tab("托盘图标")
  await btn("选择设备设计").click()
  await page.getByRole("menuitem",{name:/#1 · USB · Twins 跟随通用/}).waitFor()
  await page.getByRole("menuitem",{name:/#2 · BLE · Twins 仅任务栏/}).click()
  await studio.getByRole("button",{name:/设计对象$/}).filter({hasText:"#2 · BLE · Twins · 仅任务栏"}).waitFor()
  await studio.locator("[data-add=text]").click()
  await studio.getByLabel("文字内容",{exact:true}).fill("unique")
  await btn("保存设计").click()
  await studio.waitFor({state:"detached"})
  assert.equal(await page.evaluate(()=>window.devicePrefs.k9.tray_layout.items.at(-1).text),"unique")
  assert.equal(await page.evaluate(()=>window.devicePrefs.k9.display_location),"taskbar")
  assert.equal(await page.evaluate(()=>window.devicePrefs.k8.tray_layout),undefined)
  await tab("设备设置")
  await btn("#2 · BLE · Twins · 设置此设备").waitFor()
  const devices = page.locator(".display-panel").getByRole("searchbox")
  await devices.fill("蓝牙 鼠标 Twins")
  await btn("#1 · USB · Twins · 设置此设备").waitFor({state:"detached"})
  assert.equal(await page.locator("[data-device-placement]").count(),1)
  await btn("#2 · BLE · Twins · 设置此设备").waitFor()
  await devices.fill("")
  await tab("任务栏与屏幕")
  await btn("设计任务栏图标 · #1 · USB · Twins").click()
  await btn("从…复制").click()
  await copyDesign(page,"#2 · BLE · Twins",{search:"BLE Twins",cancel:true})
  await btn("取消设计").click()
  await studio.waitFor({state:"detached"})
  await page.evaluate(()=>{
    delete window.devicePrefs.k9.tray_layout
    delete window.devicePrefs.k9.tray_image
    delete window.devicePrefs.k9.display_location
    window.setDeviceState(8,{title:"Test 8",via:"HID"})
    window.setDeviceState(9,{title:"Test 9",via:"HID"})
  })
}

async function checkZoomedIcon(page, studio) {
  const press = name => studio.getByRole("button",{name,exact:true}).click()
  const port = studio.locator(".icon-stage")
  const art = studio.locator(".icon-studio-art")
  const xValue = () => studio.locator(".icon-inspect").getByLabel("X",{exact:true}).inputValue().then(Number)
  await studio.locator("[data-add=ring]").click()
  await press("放大画布预览")
  await press("放大画布预览")
  const { x, y, width, height } = await port.boundingBox()
  const px = x + width/2, py = y + height/2
  const before = await xValue()
  const unit = (await art.boundingBox()).width / +await studio.getByLabel("画布宽度",{exact:true}).inputValue()
  const scroll = () => port.evaluate(el=>el.scrollLeft)
  const first = await scroll()
  await page.mouse.move(px,py)
  await page.mouse.down()
  await page.mouse.move(px + 32,py,{steps:2})
  await port.evaluate(el=>el.scrollLeft+=150)
  const moved = before + Math.round((32 + await scroll() - first)/unit)
  await page.waitForFunction(value=>Number(document.querySelector('.icon-inspect input[aria-label="X"]').value)===value,moved)
  await page.mouse.up()
  assert.equal(await xValue(),moved)
  await press("撤销")
  const last = await scroll()
  await page.mouse.move(px-150,py)
  await page.mouse.down()
  await page.mouse.move(x+width-10,py,{steps:6})
  await page.waitForFunction(left=>document.querySelector(".icon-stage").scrollLeft>left+36,last)
  await page.keyboard.press("Escape")
  await page.mouse.up()
  const stopped = await scroll()
  await page.waitForTimeout(80)
  assert.equal(await scroll(),stopped)
  assert.equal(await xValue(),before)
  await studio.locator(".icon-stack-items button").filter({hasText:"设备图案"}).click()
  const pos = await studio.locator(".icon-grip").boundingBox()
  assert(pos.x >= x && pos.x + pos.width <= x + width)
  assert(pos.y >= y && pos.y + pos.height <= y + height)
  await press("缩小画布预览")
  await press("缩小画布预览")
  await press("撤销")
  await art.locator("[data-layer-kind=ring]").waitFor({state:"detached"})
}

async function iconCanvas(page, device, pref) {
  const studio = page.locator(".icon-studio")
  const stage = studio.locator(".icon-studio-art")
  const layer = kind => stage.locator('[data-layer-kind="' + kind + '"]')
  const tool = name => studio.getByRole("button",{ name, exact:true })
  const add = name => studio.locator('[data-add="' + name + '"]')
  const click = (area, name) => area.getByRole("button",{ name, exact:true }).click()
  const value = name => studio.locator(".icon-inspect").getByLabel(name,{exact:true}).inputValue().then(Number)
  const closed = () => studio.waitFor({state:"detached"})
  const drag = async (from, dx, dy) => {
    const box = await from.boundingBox()
    const x = box.x + box.width / 2, y = box.y + box.height / 2
    await page.mouse.move(x,y)
    await page.mouse.down()
    await page.mouse.move(x+dx,y+dy,{steps:6})
    await page.mouse.up()
  }
  const before = await pref()
  await click(device,"设计任务栏图标")
  await stage.waitFor()
  await page.waitForFunction(()=>window.canvasRequests.some(s=>s.dock && s.key==="k1" && s.kind==="microphone"))
  await tool("清空画布").click()
  assert(await tool("保存设计").isDisabled())
  await tool("撤销").click()
  await layer("reading").waitFor()
  const percent = studio.getByRole("switch",{name:"显示百分号（%）",exact:true})
  const setPercent = async (dock, shown) => {
    assert.equal(await percent.isChecked(), !shown)
    const from = await page.evaluate(()=>window.canvasRequests.length)
    await studio.getByText("显示百分号（%）",{exact:true}).click()
    await page.waitForFunction(({dock,shown,from})=>window.canvasRequests.slice(from).some(s=>
      s.dock===dock && s.key==="k1" && s.layout.items.some(i=>i.kind==="reading" && i.percent===shown)
    ),{dock,shown,from})
    assert.equal(await percent.isChecked(),shown)
  }
  await layer("reading").click()
  await setPercent(true,false)
  await tool("撤销").click()
  assert(await percent.isChecked())
  await tool("重做").click()
  assert(!await percent.isChecked())
  assert.equal(await layer("bar").count(),1)
  await layer("bar").click()
  await tool("删除图层").click()
  assert.equal(await layer("bar").count(),0)
  await add("bar").click()
  const oldSize = [await value("宽度"), await value("高度")]
  await tool("从下到上").click()
  assert(await value("高度")>await value("宽度"))
  await tool("撤销").click()
  assert.deepEqual([await value("宽度"),await value("高度")],oldSize)
  await tool("从右到左").click()
  await studio.getByRole("slider",{name:"分段数",exact:true}).press("ArrowRight")
  await studio.getByRole("slider",{name:"分段间距",exact:true}).press("ArrowLeft")
  await checkZoomedIcon(page, studio)
  const frame = await stage.boundingBox()
  await add("text").dragTo(stage,{targetPosition:{x:Math.round(frame.width*.43),y:Math.round(frame.height*.45)}})
  const text = layer("text")
  await text.waitFor()
  await checkInterruptedDrag(page,text)
  await studio.getByLabel("文字内容",{exact:true}).fill("Mouse QA")
  const face = studio.getByRole("combobox",{name:"字体",exact:true})
  await face.fill("Studio Family 599")
  await face.press("ArrowDown")
  await face.press("Enter")
  await tool("恢复默认字体").click()
  assert.equal(await face.inputValue(),"Segoe UI")
  await tool("撤销").click()
  assert.equal(await face.inputValue(),"Studio Family 599")
  await face.fill("Consolas")
  await face.press("Enter")
  await studio.getByLabel("图层颜色",{exact:true}).fill("#ac72ef")
  const size = studio.getByRole("slider",{name:"字号"})
  await size.press("ArrowRight")
  const fontSize = +await size.inputValue()
  const x = await value("X"), y = await value("Y")
  await drag(text, frame.width*.08, frame.height*.1)
  assert(await value("X")>x)
  assert(await value("Y")>y)
  const w = await value("宽度"), h = await value("高度")
  await drag(stage.locator('[data-corner="se"]'),-frame.width*.15,-frame.height*.1)
  assert(await value("宽度")<w && await value("高度")<h)
  const moved = await value("X")
  await stage.press("ArrowRight")
  assert.equal(await value("X"),moved+1)
  await tool("下移一层").click()
  await tool("复制图层").click()
  assert.equal(await text.count(),2)
  await tool("删除图层").click()
  assert.equal(await text.count(),1)
  await tool("撤销").click()
  assert.equal(await text.count(),2)
  await tool("重做").click()
  assert.equal(await text.count(),1)
  await page.evaluate(()=>window.rejectDesign=true)
  await tool("保存设计").click()
  await studio.getByRole("alert").filter({hasText:"Save failed"}).waitFor()
  assert.deepEqual(await pref(), before)
  await page.evaluate(()=>window.rejectDesign=false)
  await tool("保存设计").click()
  await closed()
  const dock = (await pref()).dock_layout
  assert.equal(dock.items.find(i=>i.kind==="reading").percent,false)
  const chargeRail = dock.items.find(i=>i.kind==="bar").gauge
  assert.deepEqual([chargeRail.vertical,chargeRail.reverse,chargeRail.segments,chargeRail.gap],[false,true,2,17])
  const label = dock.items.find(item=>item.kind==="text")
  assert.deepEqual([label.text,label.font,label.size,label.color,label.x],["Mouse QA","Consolas",fontSize,"#ac72ef",moved+1])
  assert.equal(dock.items.at(-2).kind,"text")
  assert.equal((await pref()).tray_layout,before.tray_layout)
  await click(device,"托盘外观")
  await click(device,"设计托盘图标")
  await stage.waitFor()
  assert.equal(await layer("reading").count(),0)
  await layer("icon").click()
  await click(studio.locator(".icon-inspect"),"鼠标")
  await add("reading").click()
  await setPercent(false,true)
  await add("bar").click()
  assert.equal(await percent.count(),0)
  await tool("从上到下").click()
  await studio.getByText("区分 0% 和“暂无读数”",{exact:true}).click()
  await studio.getByLabel("轨道颜色",{exact:true}).fill("#222244")
  await tool("保存设计").click()
  await closed()
  const tray = (await pref()).tray_layout
  assert.equal(tray.width,64)
  assert.equal(tray.height,64)
  assert.equal(tray.items.find(l=>l.kind==="icon").icon,"mouse")
  assert.equal(tray.items.find(l=>l.kind==="reading").percent,true)
  assert.equal(tray.items.at(-1).track,"#222244")
  assert.deepEqual(tray.items.at(-1).gauge,{vertical:true,reverse:true,start:0,span:360,segments:1,gap:18,markers:false})
  assert.deepEqual((await pref()).dock_layout,dock)
  assert(!(await pref("k2")).tray_layout && !(await pref("k2")).dock_layout)
  await click(device,"任务栏外观")
  await click(device,"设计任务栏图标")
  await tool("清空画布").click()
  await page.keyboard.press("Escape")
  const confirm = page.getByRole("alertdialog")
  await click(confirm,"继续编辑")
  await confirm.waitFor({state:"detached"})
  assert(await tool("保存设计").isDisabled())
  await tool("取消设计").click()
  await click(confirm,"放弃修改")
  await closed()
  assert.deepEqual((await pref()).dock_layout,dock)
  await click(device,"设计任务栏图标")
  await studio.getByLabel("画布宽度",{exact:true}).fill("138")
  await page.keyboard.press("Control+s")
  await closed()
  assert.equal((await pref()).dock_layout.width,138)
  // A nested designer must apply edits only to the device dialog's draft.
  await click(device,"Test 1")
  const dialog=page.locator(".device-dialog")
  await click(dialog,"独立图标设计")
  await click(dialog,"设计托盘图标")
  await add("shape").click()
  await tool("菱形").click()
  await tool("描边").click()
  await tool("向右旋转 90°").click()
  await tool("撤销").click()
  await tool("重做").click()
  await tool("应用到详情").click()
  await closed()
  assert.deepEqual((await pref()).tray_layout,tray)
  await dialog.getByText("图标设计尚未保存").waitFor()
  await page.keyboard.press("Escape")
  await confirm.getByText("要保存对这台设备的修改吗？").waitFor()
  await page.keyboard.press("Escape")
  await confirm.waitFor({state:"detached"})
  await click(dialog,"电量历史")
  await click(confirm,"继续编辑")
  await confirm.waitFor({state:"detached"})
  await click(dialog,"取消")
  await page.evaluate(()=>window.rejectDesign=true)
  await click(confirm,"保存并继续")
  await confirm.getByRole("alert").filter({hasText:"Save failed"}).waitFor()
  assert.deepEqual((await pref()).tray_layout,tray)
  await page.evaluate(()=>window.rejectDesign=false)
  await click(confirm,"保存并继续")
  await dialog.waitFor({state:"detached"})
  assert.equal((await pref()).tray_layout.items.at(-1).kind,"shape")
  assert.deepEqual((await pref()).tray_layout.items.at(-1).geometry,
    {type:"diamond",turn:1,width:2,stroke:"",hollow:true})
  await click(device,"Test 1")
  const alias=dialog.getByLabel("设备别名")
  await alias.fill("do not save")
  await click(dialog,"取消")
  await click(confirm,"放弃修改")
  await dialog.waitFor({state:"detached"})
  assert.equal((await pref()).alias,"")
  await click(device,"Test 1")
  await alias.fill("temporary")
  await alias.fill("")
  await page.keyboard.press("Escape")
  await dialog.waitFor({state:"detached"})
  await click(device,"托盘外观")
  await click(device.locator('[data-icon-channel="tray"]'),"恢复默认外观")
  await click(page.getByRole("alertdialog"),"恢复默认外观")
  await device.locator('[data-icon-channel="tray"] .channel-faces').waitFor()
  assert.equal((await pref()).tray_layout,null)
  assert.deepEqual((await pref()).dock_layout,{...dock,width:138})

  // A navigation request from a different tray icon bypasses modal focus.
  // Give each open editor a chance to keep its own changes, inside out.
  const request = to => page.evaluate(to => window.fire("route",to),to)
  await click(device,"任务栏外观")
  await click(device,"设计任务栏图标")
  await add("ring").click()
  await request("device:k2")
  await click(confirm,"继续编辑")
  await confirm.waitFor({state:"detached"})
  assert(await layer("ring").count())
  await request("device:k2")
  await click(confirm,"放弃修改")
  await dialog.getByRole("heading",{name:"Test 2",exact:true}).waitFor()
  await alias.fill("retained draft")
  await click(dialog,"独立图标设计")
  await click(dialog,"设计托盘图标")
  await add("bar").click()
  await request("taskbar:k1")
  await click(confirm,"放弃修改")
  await closed()
  await confirm.getByText("要保存对这台设备的修改吗？").waitFor()
  await click(confirm,"继续编辑")
  await confirm.waitFor({state:"detached"})
  assert.equal(await alias.inputValue(),"retained draft")
  await request("taskbar:k1")
  await click(confirm,"放弃修改")
  await dialog.waitFor({state:"detached"})
  await device.locator(".device-appearance").waitFor()
  assert.equal((await pref("k2")).alias,"")
  assert.deepEqual((await pref()).dock_layout,{...dock,width:138})
}

async function checkChartTools(page,studio,art) {
  const press = (name, area=studio) => area.getByRole("button",{name,exact:true}).click()
  const pick = async (field,name) => {
    await studio.locator('button[aria-label="'+field+'"]').click()
    await page.getByRole("option",{name,exact:true}).click()
  }
  const chart = art.locator("[data-chart-kind]")
  const label = () => chart.getAttribute("aria-label")
  const before = await page.evaluate(()=>window.preferences.card_layouts)
  await page.evaluate(()=>{
    window.chartRequests=[]
    window.setDeviceState(1,{historyAt:1700000001})
    window.setDeviceState(2,{historyAt:1700000022})
    window.pauseChart="k1"
  })
  await press("清空画布")
  await studio.locator("[data-add=history]").click()
  await pick("预览设备","Test 1")
  await page.waitForFunction(()=>!!window.resumeChart)
  await pick("预览设备","Test 2")
  await chart.waitFor()
  assert.match(await label(),/^Test 2/)
  await page.evaluate(()=>window.resumeChart())
  assert.match(await label(),/^Test 2/)
  assert.equal(await chart.getAttribute("data-chart-runs"),"3")
  assert.equal(await page.evaluate(()=>window.chartRequests.length),2)
  await press("参考线")
  await press("采样点")
  await press("充电着色")
  await studio.getByLabel("充电段颜色",{exact:true}).fill("#40dd56")
  for (const [name,mode] of [["阶梯","step"],["柱状","bars"],["折线","line"],["面积","area"]]) {
    await press(name)
    assert.equal(await chart.getAttribute("data-chart-kind"), mode)
    assert.equal(await chart.locator('path[stroke-dasharray="2 2"]').count(),mode==="bars"?0:1)
    assert.equal(await chart.locator('g[stroke="#40dd56"]').count(),1)
    assert.equal(await chart.locator("line").count(),3)
  }
  assert.equal(await page.evaluate(()=>window.chartRequests.length),2,"styling a layer must not refetch its data")
  await pick("历史范围","7 天")
  await chart.waitFor()
  assert.match(await label(),/7 天/)
  await page.evaluate(()=>{ window.chartCount=1; window.setDeviceState(2,{historyAt:1700000024}) })
  await art.getByText("仅有 1 次记录").waitFor()
  await page.evaluate(()=>{ window.chartCount=0; window.setDeviceState(2,{historyAt:1700000025}) })
  await art.getByText("该时段暂无记录").waitFor()
  await page.evaluate(()=>{ window.chartError=true; window.setDeviceState(2,{historyAt:1700000026}) })
  await art.getByText("历史读取失败").waitFor()
  await page.evaluate(()=>{ window.chartError=false; window.chartCount=16;window.setDeviceState(2,{historyAt:undefined}) })
  await art.getByText("暂无电量记录").waitFor()
  await page.evaluate(()=>{ window.preferences.record=false; window.fire("changed") })
  await art.getByText("未开启电量记录").waitFor()
  await page.evaluate(()=>{ delete window.preferences.record; window.setDeviceState(2,{historyAt:1700000027}) })
  await chart.waitFor()
  await studio.locator("[data-add=historyStats]").click()
  await pick("统计内容","净变化")
  await art.getByText("净变化 +5 个百分点").waitFor()
  await pick("预览设备","示例数据")
  assert.match(await label(),/^示例数据/)
  await press("放弃草稿")
  await press("放弃草稿",page.getByRole("alertdialog"))
  assert.equal(await page.evaluate(()=>window.preferences.card_layouts),before)
  await page.evaluate(()=>{
    window.setDeviceState(1,{historyAt:undefined})
    window.setDeviceState(2,{historyAt:undefined})
  })
}

async function checkGaugeTools(page, studio, art) {
  const press = (name, area=studio) => area.getByRole("button",{name,exact:true}).click()
  const slider = name => studio.getByRole("slider",{name,exact:true})
  const previous = await page.evaluate(()=>window.preferences.card_layouts)
  await press("清空画布")
  await studio.locator("[data-add=icon]").click()
  const symbol=art.locator('[data-kind=icon] svg')
  const old=await symbol.getAttribute("class")
  await press("麦克风")
  await art.locator('[data-kind=icon] svg.lucide-mic').waitFor()
  await slider("图标线宽").press("ArrowRight")
  assert.equal(await symbol.getAttribute("stroke-width"),"2")
  await press("键盘")
  await art.locator('[data-kind=icon] svg.lucide-keyboard').waitFor()
  await press("跟随设备")
  assert.equal(await symbol.getAttribute("class"),old)
  await press("撤销")
  await art.locator('[data-kind=icon] svg.lucide-keyboard').waitFor()
  await press("清空画布")
  await studio.locator("[data-add=ring]").click()
  await press("仪表弧")
  assert.equal(await slider("圆弧角度").inputValue(),"270")
  assert.equal(await slider("起点角度").inputValue(),"225")
  await press("逆时针")
  assert.equal(await slider("起点角度").inputValue(),"135")
  await press("半圆")
  assert.equal(await slider("起点角度").inputValue(),"90")
  await slider("分段数").press("ArrowRight")
  await slider("分段数").press("ArrowRight")
  await slider("分段间距").press("ArrowRight")
  const ring=art.locator('[data-meter="ring"]')
  const path=ring.locator("path").first()
  assert.equal((await path.getAttribute("d")).split("M").length,4)
  await studio.getByLabel("轨道颜色",{exact:true}).fill("#197acb")
  assert.equal(await path.getAttribute("stroke"),"#197acb")
  await slider("轨道不透明度").press("End")
  assert.equal(await path.getAttribute("opacity"),"1")
  await studio.locator("[data-add=bar]").click()
  const bar=art.locator('[data-meter="bar"]')
  await bar.waitFor()
  const horizontal=await bar.boundingBox()
  await press("从下到上")
  const vertical=await bar.boundingBox()
  assert(horizontal.width>horizontal.height && vertical.width<vertical.height)
  await press("从上到下")
  await slider("分段数").press("End")
  const slots=await bar.locator("path").first().getAttribute("d")
  assert.equal(slots.split("M").length,41)
  assert(!slots.includes("NaN"))
  await press("放弃草稿")
  await press("放弃草稿",page.getByRole("alertdialog"))
  assert.equal(await page.evaluate(()=>window.preferences.card_layouts),previous)
}

async function checkShapeTools(page, studio, art) {
  const press = (name, area=studio) => area.getByRole("button",{name,exact:true}).click()
  const shelf = studio.locator(".shape-shelf")
  const vertex = i => studio.locator(".shape-edit-frame button").nth(i)
  const path = () => art.locator('[data-shape="custom"] path').getAttribute("d")
  await press("清空画布")
  await shelf.locator("summary").click()
  assert.equal(await shelf.locator("[data-add-shape]").count(),20)
  await shelf.locator('[data-add-shape="star"]').dragTo(art,{targetPosition:{x:40,y:53}})
  await art.locator('[data-shape="star"]').waitFor()
  const bounds = () => art.locator("[data-layer-kind=shape]").evaluate(el=>el.style.cssText)
  const initial = await bounds()
  await press("填充和描边")
  await studio.getByLabel("描边颜色",{exact:true}).fill("#9bea11")
  await press("自由多边形")
  await press("增加顶点")
  assert.equal(await studio.locator(".shape-edit-frame button").count(),7)
  await vertex(1).focus()
  await vertex(1).press("ArrowDown")
  const first = await path()
  await vertex(1).hover()
  const p = await vertex(1).boundingBox()
  await page.mouse.down()
  try {
    await page.mouse.move(p.x+20,p.y+19,{steps:4})
    await page.keyboard.press("Escape")
  } finally { await page.mouse.up() }
  assert.equal(await path(),first)
  await vertex(1).dragTo(studio.locator(".shape-edit-frame"),{targetPosition:{x:60,y:56}})
  assert.notEqual(await path(),first)
  assert.equal(await bounds(),initial)
  await press("撤销")
  assert.equal(await path(),first)
  await press("重做")
  assert.notEqual(await path(),first)
  await shelf.locator("summary").click()
  await press("放弃草稿")
  await press("放弃草稿",page.getByRole("alertdialog"))
}

async function checkLayerCapture(page, studio, art) {
  const press = (name, area=studio) => area.getByRole("button",{name,exact:true}).click()
  await press("清空画布")
  const text = studio.locator("[data-add=text]")
  await text.click()
  const original = page.viewportSize()
  const longLabel = "Test".repeat(24)
  await studio.getByLabel("文字内容",{exact:true}).fill(longLabel)
  for (const width of [875,480]) {
    await page.setViewportSize({width,height:600})
    assert(await studio.locator(".studio-layers button").evaluate(button=>{
      const text=button.querySelector(".select__value").getBoundingClientRect()
      const arrow=button.querySelector(".select__indicator").getBoundingClientRect()
      return text.right <= arrow.left && button.scrollWidth <= button.clientWidth+1
    }), "long layer titles must stop before the arrow at "+width)
  }
  await studio.locator(".studio-layers button").click()
  await page.getByRole("option",{name:"1 · "+longLabel, exact:true}).click()
  await page.setViewportSize(original)
  await text.click()
  const [a,b] = await art.locator("[data-layer-kind=text]").evaluateAll(nodes=>nodes.map(el=>el.getBoundingClientRect().toJSON()))
  assert(a.bottom<=b.top || b.bottom<=a.top || a.right<=b.left || b.right<=a.left,
    "clicking twice should use empty space when available")
  await press("撤销")
  // An intentional drop at the same centre must still overlap the first layer.
  await text.dragTo(art)
  await press("移至空位")
  assert.equal(await studio.getByRole("button",{name:"移至空位"}).count(),0)
  await press("撤销")
  await studio.locator(".studio-layers button").click()
  await page.getByRole("option").last().click()
  await art.scrollIntoViewIfNeeded()
  const grip = art.locator(".studio-grip")
  await grip.hover()
  const box = await grip.boundingBox()
  const x = box.x + box.width/2, y = box.y + box.height/2
  const bottom = art.locator("[data-layer-kind=text]").first()
  const position = () => bottom.evaluate(el=>el.style.cssText)
  const initial = await position()
  await page.mouse.down()
  try {
    // The temporary grip disappears as soon as the two layers separate.
    await page.mouse.move(x, y + 58, {steps:6})
    await grip.waitFor({state:"detached"})
    await page.mouse.move(x, 5, {steps:4})
  } finally {
    await page.mouse.up()
  }
  const dropped = await position()
  assert.notEqual(dropped,initial)
  await page.mouse.move(x + 42, y)
  assert.equal(await position(),dropped,"releasing off the canvas must finish the drag")
  await press("撤销")
  assert.equal(await position(),initial,"one undo restores the original position")
  await press("放弃草稿")
  await press("放弃草稿",page.getByRole("alertdialog"))
}

async function checkDirectCards(page) {
  const studio=page.locator(".card-studio")
  const art=studio.locator(".studio-art")
  const tile=n=>page.locator('[data-device-key="k'+n+'"]').first()
  const btn=name=>studio.getByRole("button",{name,exact:true})
  const enter=async (n, keyboard=false)=>{
    if (keyboard) await tile(n).press("Shift+F10")
    else await tile(n).click({button:"right"})
    await page.getByRole("menuitem",{name:"设计这张卡片"}).click()
    await studio.locator(".studio-owner button").getByText("Test "+n,{exact:true}).waitFor()
    assert.equal(await btn("设备总览").getAttribute("aria-pressed"),"true")
  }
  const overview=()=>page.evaluate(()=>window.fire("route","overview"))
  const add=studio.locator("[data-add=text]")
  const content=studio.getByLabel("文字内容")
  const apply=async()=>{
    await btn("应用设计").click()
    await btn("已应用").waitFor()
    return page.evaluate(()=>JSON.parse(window.preferences.card_layouts))
  }
  const menu=page.getByRole("menuitem",{name:"设计这张卡片"})
  await tile(1).click({button:"right"})
  await menu.waitFor()
  await page.evaluate(()=>{
    // Native accessibility focus can transiently leave and reenter WebView2.
    window.dispatchEvent(new Event("blur"))
    window.dispatchEvent(new Event("focus"))
  })
  await menu.focus()
  await page.waitForTimeout(100)
  assert(await menu.isVisible())
  await page.evaluate(()=>{
    window.nativeForeground=true
    window.foregroundChecks=0
    window.dispatchEvent(new Event("blur"))
  })
  await page.waitForFunction(()=>window.foregroundChecks>=2)
  assert(await menu.isVisible())
  await page.keyboard.press("Escape")
  await menu.waitFor({state:"detached"})
  await page.evaluate(()=>window.nativeForeground=false)
  await tile(1).press("Shift+F10")
  await menu.waitFor()
  await page.evaluate(()=>window.dispatchEvent(new Event("blur")))
  await menu.waitFor({state:"detached"})
  await enter(1)
  assert.equal(await art.locator("[data-kind=cells]").isVisible(),false)
  await art.locator("[data-layer-kind=cells]").click()
  await studio.getByText(/设备暂未提供分电池数据/).waitFor()
  await studio.locator("[data-add=ring]").click()
  const ring = await art.locator("[data-layer-kind=ring]").boundingBox()
  for (const kind of ["status","reading","bar","connection","name"]) {
    const el = await art.locator('[data-layer-kind="'+kind+'"]').boundingBox()
    assert(ring.y>=el.y+el.height-0.1 || ring.y+ring.height<=el.y+0.1 ||
      ring.x>=el.x+el.width-0.1 || ring.x+ring.width<=el.x+0.1,"ring should avoid "+kind)
  }
  await btn("撤销").click()
  await studio.locator("[data-add=history]").click()
  // With no cell readings, the built-in layout has room for the first
  // chart. A second chart should still offer the undoable height increase.
  const firstChart=await art.locator("[data-layer-kind=history]").boundingBox()
  const initialBar=await art.locator("[data-layer-kind=bar]").boundingBox()
  assert(firstChart.y+firstChart.height<=initialBar.y+0.1)
  await studio.locator("[data-add=history]").click()
  const h=async()=>(await art.boundingBox()).height
  const originalHeight=await h()
  await studio.getByRole("button",{name:/^移至底部并增高 \+\d+$/}).click()
  assert(await h()>originalHeight)
  const chart=await art.locator("[data-layer-kind=history]").last().boundingBox()
  const bar=await art.locator("[data-layer-kind=bar]").boundingBox()
  assert(chart.y>bar.y+bar.height)
  await btn("撤销").click()
  assert.equal(await h(),originalHeight)
  await btn("撤销").click()
  await btn("撤销").click()
  await add.click()
  await content.fill("From 1")
  await overview()
  await enter(2,true)
  await btn("托盘弹窗").click()
  await btn("从…复制").click()
  const inherited = page.locator(".copy-row[data-source=device]").filter({has:page.getByText("Test 1",{exact:true})})
  assert.match(await inherited.innerText(),/跟随默认/,"inherited tray cards are valid sources")
  assert.doesNotMatch(await inherited.innerText(),/草稿/,"start on the active surface")
  await copyDesign(page,"Test 1",{area:"设备总览",dirty:true,cancel:true})
  await btn("设备总览").click()
  for (const width of [480,875,1120]) {
    await page.setViewportSize({width,height:width===480?395:758})
    assert(await page.locator(".studio-scope").evaluate(el=>el.scrollWidth<=el.clientWidth+1))
  }
  await btn("从…复制").click()
  await copyDesign(page,"Test 1",{dirty:true})
  await art.getByText("From 1").waitFor()
  await btn("撤销").click()
  assert.equal(await art.getByText("From 1").count(),0)
  await btn("重做").click()
  await art.locator("[data-layer-kind=text]").click()
  await content.fill("To 2")
  const layouts=await apply()
  assert.deepEqual(Object.keys(layouts.byDevice).sort(),["k1","k2"])
  assert.equal(layouts.overview,undefined)
  assert.equal(layouts.byDevice.k1.overview.items.at(-1).text,"From 1")
  assert.equal(layouts.byDevice.k2.overview.items.at(-1).text,"To 2")
  await overview()
  await tile(1).getByText("From 1").waitFor()
  await tile(2).getByText("To 2").waitFor()
  assert.equal(await tile(2).locator("[data-kind=name]").innerText(),"Test 2")
  assert.match(await tile(2).locator("[data-kind=reading]").innerText(),/81%/)
  assert.equal(await tile(2).locator("[data-kind=cells]").isVisible(),false)
  // The menu must work on both built-in and completely redesigned cards.
  await enter(1)
  await btn("从…复制").click()
  await copyDesign(page,"Test 2")
  await art.getByText("To 2").waitFor()
  await art.locator("[data-layer-kind=text]").click()
  await content.fill("—")
  const next=await apply()
  assert.deepEqual(next.byDevice.k2,layouts.byDevice.k2)
  await overview()
  await tile(1).locator("[data-kind=text]").getByText("—",{exact:true}).waitFor()
}

async function checkCellLayers(page) {
  const studio=page.locator(".card-studio")
  const art=studio.locator(".studio-art")
  const lines=art.locator(".studio-cell-text")
  const btn=name=>studio.getByRole("button",{name,exact:true})
  const parts=["Left","Right","Case"].map((name,i)=>({
    name,percent:[100,76,85][i],charging:i===1,full:i===0,online:true,muted:false,
  }))
  const set=cells=>page.evaluate(batteries=>window.setDeviceState(6,{kind:"headset",batteries}),cells)
  await set(parts)
  const tile=page.locator('[data-device-key=k6]').first()
  const menu=page.getByRole("menuitem",{name:"设计这张卡片"})
  await tile.click({button:"right"})
  await menu.waitFor()
  // A queued scrollIntoView event with no movement should not close it.
  await page.locator("main").evaluate(el=>el.dispatchEvent(new Event("scroll")))
  await page.evaluate(()=>new Promise(resolve=>requestAnimationFrame(()=>resolve())))
  assert(await menu.isVisible())
  await page.locator("main").evaluate(el=>el.scrollTop+=el.scrollTop>25?-20:20)
  await menu.waitFor({state:"detached"})
  await tile.click({button:"right"})
  await menu.click()
  await studio.locator(".studio-owner button").getByText("Test 6",{exact:true}).waitFor()
  const fits=async () => {
    await page.waitForFunction(()=>document.querySelector(".studio-art .studio-cell-text")?.textContent)
    assert(await lines.evaluateAll(list=>list.every(el=>el.offsetWidth<=el.parentElement.clientWidth)))
    const text=(await lines.allTextContents()).join(" ")
    for (const word of ["左耳","右耳","充电盒","100%","76%","85%"]) assert(text.includes(word),text)
  }
  await fits()
  await art.locator('[data-layer-kind=cells]').click()
  await btn("按部件拆分").click()
  await fits()
  assert.equal(await lines.count(),3)
  await btn("撤销").click()
  assert.equal(await lines.count(),1)
  await btn("重做").click()
  await fits()
  await set([{...parts[2],percent:84},parts[1],parts[0]])
  await lines.last().filter({hasText:"84%"}).waitFor()
  assert.match(await lines.first().innerText(),/左耳 100%/)
  await set(parts.slice(1))
  await art.getByText("左耳 —",{exact:true}).waitFor()
  assert.deepEqual(await lines.allTextContents(),["左耳 —","右耳 76%","充电盒 85%"])
  await art.locator('[data-layer-kind=cells]').first().click()
  await studio.locator(".studio-cell-tools .select__trigger").last().click()
  await page.getByRole("option",{name:"仅读数",exact:true}).click()
  assert.equal(await lines.first().innerText(),"—")
  await set([...parts].reverse())
  await lines.first().filter({hasText:/^100%$/}).waitFor()
  assert.equal(await lines.first().innerText(),"100%")
  await btn("托盘弹窗").click()
  await fits()
  await btn("悬停详情").click()
  await fits()
  await btn("应用设计").click()
  // Saving while browsing the unedited hover template must only persist
  // the device's edited overview, never turn this template into an override.
  await btn("使用模板").waitFor()
  await btn("设备总览").click()
  await btn("已应用").waitFor()
  const pair=await page.evaluate(()=>JSON.parse(window.preferences.card_layouts).byDevice.k6)
  assert.deepEqual(Object.keys(pair),["overview"])
  const saved=pair.overview.items
  const split=saved.filter(l=>l.kind==="cells")
  assert.deepEqual(split.map(l=>l.cell),["Left","Right","Case"])
  assert.equal(split[0].cellView,"value")
  await page.evaluate(()=>window.fire("route","overview"))
  await page.locator('[data-device-key=k6] .studio-cell-text').first().waitFor()
  assert.equal(await page.locator('[data-device-key=k6] .studio-cell-text').first().innerText(),"100%")
}

async function checkCardDrafts(page) {
  const studio = page.locator(".card-studio")
  const art = studio.locator(".studio-art")
  const tab = name => page.getByRole("tab", {name, exact:true}).click()
  const press = (name, area=studio) => area.getByRole("button",{name,exact:true}).click()
  const route = pageName => page.evaluate(to=>window.fire("route",to),pageName)
  const design = () => page.evaluate(()=>window.preferences.card_layouts)
  const before = await design()
  const releases = await page.evaluate(()=>window.releases.length)
  await press("所有设备")
  await press("悬停详情")
  await checkLayerCapture(page, studio, art)
  await checkShapeTools(page, studio, art)
  await checkGaugeTools(page, studio, art)
  await checkChartTools(page, studio, art)
  await press("只保留卡片")
  await studio.locator("[data-add=text]").click()
  await studio.getByLabel("文字内容").fill("My draft")
  await checkInterruptedDrag(page,art.locator('[data-layer-kind=text]'))
  await art.locator('[data-layer-kind=text]').click()
  await tab("托盘")
  await page.locator("[data-card-draft]").waitFor()
  await tab("卡片设计")
  assert.equal(await studio.getByLabel("文字内容").inputValue(),"My draft")
  await press("撤销")
  assert.equal(await art.getByText("My draft").count(),0)
  await press("重做")
  await art.getByText("My draft").waitFor()
  await route("overview")
  await page.locator('.shell[data-page="overview"]').waitFor()
  await page.evaluate(()=>window.hide(true))
  await page.waitForTimeout(250)
  assert.equal(await page.evaluate(()=>window.releases.length),releases,"Hidden window must retain unsaved drafts")
  await page.evaluate(()=>window.hide(false))
  await route("taskbar:k2")
  await press("悬停设计",page.locator('[data-device-placement="k2"]'))
  await studio.locator("[data-add=open]").click()
  await studio.getByLabel("自定义标题").fill("Open Test 2")
  await press("放弃草稿")
  await press("取消",page.getByRole("alertdialog"))
  await page.evaluate(()=>window.rejectCards=true)
  await press("应用设计")
  await studio.getByText(/Card save failed/).waitFor()
  await route("overview")
  await page.locator('.shell[data-page="overview"]').waitFor()
  await route("settings")
  await tab("卡片设计")
  await art.getByText("Open Test 2").waitFor()
  await studio.getByText(/Card save failed/).waitFor()
  assert.equal(await design(),before)
  await page.evaluate(()=>window.rejectCards=false)
  await press("应用设计")
  await route("overview")
  await page.locator('.shell[data-page="overview"]').waitFor()
  await page.waitForFunction(()=>JSON.parse(window.preferences.card_layouts).byDevice.k2.hover.items.at(-1)?.text==="Open Test 2")
  const applied = await design()
  assert.equal(JSON.parse(applied).hover.items.at(-1).text,"My draft")
  await route("settings")
  await tab("卡片设计")
  assert.equal(await studio.getAttribute("data-retain"),null)
  await press("悬停详情")
  await press("清空画布")
  await press("放弃草稿")
  await press("放弃草稿",page.getByRole("alertdialog"))
  await art.getByText("My draft").waitFor()
  assert.equal(await design(),applied)
  assert.equal(await studio.getAttribute("data-retain"),null)
}

async function checkDisplayMap(page,device,pref) {
  const map=device.locator(".placement-map")
  const position=device.locator(".display-position")
  const marker=map.locator(".placement-marker")
  const screen=n=>map.locator('[data-screen="'+n+'"]')
  const move=async(n,x,y)=>{
    const r=await screen(n).boundingBox()
    await page.mouse.move(r.x+x*r.width,r.y+(y<0?r.height+y:y*r.height),{steps:5})
  }
  const start=async()=>{await marker.hover();await page.mouse.down()}
  const other=await pref("k2")
  await map.scrollIntoViewIfNeeded()
  const left=await screen(2).boundingBox()
  const primary=await screen(1).boundingBox()
  assert(left.x < primary.x && left.y < primary.y && left.width > primary.width)
  await screen(2).click()
  assert.equal((await pref()).dock_position.monitor,"second")
  assert.equal((await pref()).dock_floating,false)
  await position.getByRole("button",{name:"移到桌面"}).click()
  assert.equal((await pref()).dock_floating,true)
  assert.equal((await pref()).dock_position.y,5000)
  await position.getByRole("button",{name:"停靠任务栏"}).click()
  assert.equal((await pref()).dock_position.y,10000)
  assert.equal((await pref()).dock_floating,false)
  await screen(1).click()
  assert.equal((await pref()).dock_position.monitor,"main")
  const before=await pref()
  await start()
  await move(2,.38,-8)
  await screen(2).locator(".placement-marker").waitFor()
  assert.deepEqual(await pref(),before,"preview must not submit before pointer up")
  await page.mouse.up()
  const pinned=await pref()
  assert.equal(pinned.dock_position.monitor,"second")
  assert.equal(pinned.dock_position.y,10000)
  assert.equal(pinned.dock_floating,false)
  assert.equal(await page.evaluate(()=>document.activeElement.dataset.screen),"2")
  for(let i=0;i<9;i++) await page.keyboard.press("ArrowRight")
  const shifted=await pref()
  assert.equal(shifted.dock_position.x,pinned.dock_position.x+900)
  await page.keyboard.down("ArrowLeft")
  await page.keyboard.down("ArrowLeft")
  assert.deepEqual(await pref(),shifted)
  await page.keyboard.press("Escape")
  await page.keyboard.up("ArrowLeft")
  assert.deepEqual(await pref(),shifted)
  await start()
  await move(3,.5,.38)
  await page.keyboard.press("Escape")
  await page.mouse.up()
  assert.deepEqual(await pref(),shifted)
  await start()
  await move(3,.5,.38)
  await page.mouse.up()
  await position.getByText("桌面悬浮").waitFor()
  assert.equal((await pref()).dock_floating,true)
  assert.equal((await pref()).dock_position.monitor,"nonative")
  assert.deepEqual(await pref("k2"),other)
  await page.keyboard.down("ArrowLeft")
  await page.keyboard.down("ArrowLeft")
  const prior=await pref()
  await page.keyboard.up("ArrowLeft")
  assert.equal((await pref()).dock_position.x,prior.dock_position.x-200)
  // A drag onto the rail is manual even when an undocked device would
  // otherwise inherit the global auto-arrange policy.
  await page.evaluate(()=>{window.preferences.dock_auto=true;window.fire("changed")})
  await start()
  await move(2,.45,-8)
  await page.mouse.up()
  await page.waitForFunction(()=>window.devicePrefs.k1.dock_floating===false)
  assert.equal((await pref()).dock_auto,false)
  await screen(2).locator(".placement-marker").waitFor()
  await page.evaluate(p=>{
    window.preferences.dock_auto=false
    Object.assign(window.devicePrefs.k1,p,{dock_auto:p.dock_auto??null})
    window.fire("changed")
  },prior)
  await screen(3).locator(".placement-marker").waitFor()
  // Disconnect the saved screen, then reconnect it with a different
  // display number. Refresh on focus must not overwrite the preference.
  const original=await pref()
  await screen(3).focus()
  await page.keyboard.down("ArrowLeft")
  await page.evaluate(()=>{
    window.setDeviceState(1,{taskbar:{display:1,temporary:true,floating:false,
      position:{monitor:"main",x:7100,y:10000}}})
    window.testDisplays=[{
      monitor:"main",name:"DISPLAY1",number:1,primary:true,available:true,edge:"top",
      width:1920,height:1080,left:0,top:0,dpi:96,
    }]
    window.dispatchEvent(new Event("focus"))
  })
  await position.getByText("已保存的显示器未连接。").waitFor()
  await page.keyboard.up("ArrowLeft")
  assert.equal(await marker.count(),0)
  await screen(1).press("ArrowLeft")
  assert.deepEqual(await pref(),original,"a temporary placement must never become the saved anchor")
  await page.evaluate(()=>{
    window.testDisplays.push({
      monitor:"nonative",name:"DISPLAY7",number:7,primary:false,available:true,edge:"left",
      width:1080,height:1920,left:1920,top:0,dpi:192,
    })
    window.dispatchEvent(new Event("focus"))
  })
  await screen(7).locator(".placement-marker").waitFor()
  assert.match(await position.locator(".select__trigger").innerText(),/显示器 7.*200%/)
  assert.deepEqual(await pref(),original)
  await page.evaluate(()=>window.setDeviceState(1,{taskbar:undefined}))
  await screen(7).press("Enter")
  await position.getByText("任务栏停靠").waitFor()
  assert.deepEqual((await pref()).dock_position,{monitor:"nonative",x:0,y:5000})
  await page.evaluate(()=>{window.testDisplays=undefined;window.dispatchEvent(new Event("focus"))})
  await screen(2).waitFor()
  await position.getByRole("button",{name:"重置到主屏"}).click()
  await screen(1).locator(".placement-marker").waitFor()
  assert.equal((await pref()).dock_position,null)
}

async function checkIslandSettings(page) {
  await page.goto("http://127.0.0.1/index.html")
  const nav = name => page.locator(".sidebar nav").getByRole("button",{name,exact:true})
  const option = (group,name) => page.getByRole("group",{name:group,exact:true}).getByRole("button",{name,exact:true})
  await page.locator(".tile-inner").first().waitFor()
  await page.evaluate(()=>{window.rejectNextSnapshot=1})
  await nav("灵动岛").click()
  await page.locator(".island-config").waitFor()
  assert.equal(await page.evaluate(()=>window.snapshots.filter(s=>s.page==="island").length),2)
  assert.equal(await page.locator(".settings-tabs").count(),0)
  const checkAlertRows = async () => {
    const layout = await page.locator(".island-alerts").evaluate(el => {
      const rows = [...el.querySelectorAll(".island-alert-events .game-inline")]
      return {
        count: rows.length,
        fits: rows.every(row => row.getBoundingClientRect().height >= 35 && row.scrollWidth <= row.clientWidth + 1),
        gap: el.getBoundingClientRect().bottom - el.querySelector(".game-slider").getBoundingClientRect().bottom,
      }
    })
    assert.equal(layout.count,4)
    assert.ok(layout.fits && Math.abs(layout.gap) < 2, JSON.stringify(layout))
  }
  await checkAlertRows()
  const sleepSwitch = page.locator(".island-alert-events .game-inline").filter({hasText:"休眠或唤醒"}).locator(".switch__control")
  for(const enabled of [false,true]){
    await sleepSwitch.click()
    await page.waitForFunction(value=>window.preferences.island?.on_sleep===value,enabled)
  }
  await option("展开方式","鼠标穿透").click()
  await checkAlertRows()
  const distance = name => page.locator(".island-config").getByRole("slider",{name,exact:true})
  const inset = () => page.locator(".island-stage").evaluate(el => parseFloat(getComputedStyle(el).paddingTop))
  const fromTop = distance("距顶部")
  assert.equal(await fromTop.inputValue(),"8")
  await fromTop.press("End")
  await page.waitForFunction(()=>window.preferences.island?.inset===64)
  assert.equal(await inset(),64)
  await option("浮窗外观","刘海").click()
  assert.equal(await fromTop.count(),0)
  assert.equal(await inset(),0)
  await option("屏幕边缘","左侧").click()
  assert.equal(await fromTop.count(),0)
  assert.equal(await distance("纵向位置").inputValue(),"50")
  await option("屏幕边缘","顶部").click()
  await option("浮窗外观","胶囊").click()
  assert.equal(await fromTop.inputValue(),"64")
  await option("显示时机","贴边收起").click()
  await page.waitForFunction(()=>window.preferences.island?.interaction==="hover")
  assert.equal(await option("展开方式","鼠标穿透").count(),0)
  assert.equal(await fromTop.inputValue(),"0")
  await fromTop.press("ArrowRight")
  await page.waitForFunction(()=>window.preferences.island?.edge_inset===1)
  assert.equal(await inset(),1)
  await option("预览","收起").click()
  assert.equal(await inset(),0)
  await option("预览","动态提醒").click()
  assert.equal(await inset(),1)
  await option("浮窗外观","刘海").click()
  assert.equal(await fromTop.count(),0)
  assert.equal(await inset(),0)
  await option("浮窗外观","胶囊").click()
  assert.equal(await inset(),1)
  for(const [name,mode] of [["低电时常驻","low"],["充电时常驻","charging"],["仅提醒时显示","events"]]){
    await option("显示时机",name).click()
    await page.waitForFunction(v=>window.preferences.island?.visibility===v,mode)
    assert.equal(await fromTop.inputValue(),"64")
  }
  await option("屏幕边缘","右侧").click()
  assert.equal(await distance("距右侧").inputValue(),"64")
  await page.waitForFunction(()=>document.querySelector(".island-stage")?.dataset.edge==="right")
  await page.waitForFunction(()=>window.islandStages?.includes("event"))
  await nav("设置").click()
  await page.getByRole("tab",{name:"快捷键",exact:true}).click()
  const quick=page.locator(".quick-list")
  assert.equal(await quick.locator(".quick-position").count(),0)
  await quick.locator(".shortcut-row .switch__control").click()
  await quick.locator(".quick-preview").scrollIntoViewIfNeeded()
  await page.waitForFunction(()=>document.querySelector(".quick-preview .quick-display")?.getBoundingClientRect().width>28)
  assert.equal(await page.evaluate(()=>window.preferences.shortcuts.quick),"Ctrl+Alt+Q")
  const quickKeys=quick.locator(".game-key .select__trigger")
  assert.equal(await quickKeys.count(),3)
  for (const [index, optionName, expected] of [
    [1,"不限","Ctrl+Q"],
    [1,"Alt+Shift","Ctrl+Alt+Shift+Q"],
    [1,"Alt","Ctrl+Alt+Q"],
    [0,"Alt","Alt+Ctrl+Q"],
  ]) {
    await quickKeys.nth(index).click()
    // Both menus offer Alt. The previous popover can remain in the DOM
    // during its exit animation, so scope the choice to the field being edited.
    const menu=page.getByRole("listbox",{name:index===0?"第一个修饰键":"第二个修饰键（可选）",exact:true})
    await menu.getByRole("option",{name:optionName,exact:true}).click()
    await menu.waitFor({state:"hidden"})
    await page.waitForFunction(v=>window.preferences.shortcuts.quick===v,expected)
  }
  const monitor=quick.locator(".quick-placement .select__trigger")
  await monitor.click()
  await page.getByRole("option",{name:/显示器 2.*150%/}).click()
  await page.waitForFunction(()=>window.preferences.quick_view?.monitor==="second")
  for(let i=0;i<9;i++) {
    await quick.locator(".game-spots button").nth(i).click()
    await page.waitForFunction(i=>{
      const v=window.preferences.quick_view
      return v?.x===i%3*50 && v.y===Math.floor(i/3)*50
    },i)
    await quick.locator(".quick-preview").scrollIntoViewIfNeeded()
    const error=await quick.locator(".quick-preview").evaluate((el,i)=>{
      const box=el.getBoundingClientRect(), canvas=el.querySelector(".quick-display").getBoundingClientRect()
      const x=canvas.x-box.x-el.clientLeft-(el.clientWidth-canvas.width)*(i%3)/2
      const y=canvas.y-box.y-el.clientTop-(el.clientHeight-canvas.height)*Math.floor(i/3)/2
      return Math.max(Math.abs(x),Math.abs(y))
    },i)
    assert(error<1.1,"Preview must align actual pixels at anchor "+i)
  }
  // Changing the monitor number and DPI does not alter its stable ID.
  const original=await page.evaluate(()=>window.preferences.quick_view)
  await page.evaluate(()=>{
    window.testDisplays=[{monitor:"main",name:"DISPLAY1",number:1,primary:true,available:true,
      width:1920,height:1080,left:0,top:0,dpi:96,edge:"bottom"}]
    window.fire("display-layout")
  })
  await quick.getByText("暂时使用主屏，重新连接后恢复原位。").waitFor({timeout:3000})
  await page.evaluate(()=>{
    window.testDisplays.push({monitor:"second",name:"DISPLAY6",number:6,primary:false,available:true,
      left:-1080,top:-820,width:1080,height:1920,dpi:192,edge:"right"})
    window.fire("display-layout")
  })
  await monitor.getByText(/显示器 6.*200%/).waitFor({timeout:3000})
  assert.deepEqual(await page.evaluate(()=>window.preferences.quick_view),original)
  const master=page.getByText("启用快捷键",{exact:true}).locator("..").locator(".switch__control")
  const only=page.getByText("游戏模式下仅保留游戏浮窗快捷键",{exact:true}).locator("..").locator(".switch__control")
  const saved=await page.evaluate(()=>window.preferences.shortcuts)
  await only.click()
  await page.waitForFunction(()=>window.preferences.game_keys_only===true)
  await quick.getByText("按住显示设备列表，松开即隐藏。",{exact:true}).waitFor()
  await master.click()
  await page.waitForFunction(()=>window.preferences.shortcuts_enabled===false)
  await page.getByText("快捷键已停用，已保留按键设置。",{exact:true}).waitFor()
  assert.deepEqual(await page.evaluate(()=>window.preferences.shortcuts),saved)
  await master.click()
  await page.waitForFunction(()=>window.preferences.shortcuts_enabled===true)
  assert.equal(await page.evaluate(()=>window.preferences.game_keys_only),true)
  await only.click()
  await page.waitForFunction(()=>window.preferences.game_keys_only===false)
  assert.deepEqual(await page.evaluate(()=>window.preferences.shortcuts),saved)
  const toggle=page.getByRole("group",{name:"显示或隐藏主窗口",exact:true})
  await toggle.locator(".switch__control").click()
  // Ctrl+Alt+Q would conflict with the quick list's Alt+Ctrl+Q.
  await toggle.locator(".game-key .select__trigger").last().click()
  await page.getByRole("option",{name:"Q",exact:true}).click()
  await toggle.getByRole("alert").waitFor()
  assert.equal(await page.evaluate(()=>window.preferences.shortcuts.toggle),"Ctrl+Alt+W")
  await page.evaluate(()=>{window.reservedShortcuts=["Ctrl+Alt+O","Ctrl+Alt+A"]})
  const overviewKeys=page.locator(".shortcut-list").last().locator(".shortcut-row").first()
  await overviewKeys.locator(".switch__control").click()
  await page.waitForFunction(()=>window.preferences.shortcuts.overview==="Ctrl+Alt+B")
  // Windows availability only influences the initial suggestion, never a manual edit.
  await overviewKeys.locator(".game-key .select__trigger").last().click()
  await page.getByRole("option",{name:"O",exact:true}).click()
  await page.waitForFunction(()=>window.preferences.shortcuts.overview==="Ctrl+Alt+O")
  await overviewKeys.locator(".switch__control").click()
  assert.equal(await page.evaluate(()=>window.actions.some(a=>a.name==="refresh")),false)
  await quick.locator(".shortcut-row .switch__control").click()
  await quick.locator(".quick-position").waitFor({state:"detached"})
  await quick.locator(".shortcut-row .switch__control").click()
  await option("快捷定位","右下角").waitFor()
  assert.equal(await option("快捷定位","右下角").getAttribute("aria-pressed"),"true")
}

async function checkPageRecovery(page) {
  await page.goto("http://127.0.0.1/index.html")
  await page.locator(".tile-inner").first().waitFor()
  const reject = count => page.evaluate(count => { window.rejectNextSnapshot = count }, count)
  const nav = name => page.locator(".sidebar nav").getByRole("button",{name,exact:true})
  const calls = target => page.evaluate(target => window.snapshots.filter(s => s.page === target).length, target)
  await reject(1)
  await openGamePage(page)
  assert.equal(await calls("game"),2)
  await reject(2)
  await nav("设置").click()
  const retry = page.getByRole("button",{name:"重新加载",exact:true})
  await retry.waitFor()
  assert.equal(await calls("settings"),2)
  await retry.click()
  await page.locator(".settings-tabs").waitFor()
  assert.equal(await calls("settings"),3)
  assert.equal(await page.evaluate(()=>window.actions.some(a=>a.name==="refresh")),false)

  // A late reply must never replace the page selected in the meantime.
  await page.evaluate(()=>{window.blockNext=true})
  await nav("游戏模式").click()
  await page.waitForFunction(()=>!!window.resume)
  await nav("设备总览").click()
  await page.evaluate(()=>window.resume())
  await page.waitForFunction(()=>window.snapshots.at(-1).page==="overview")
  await page.locator(".tile-inner").first().waitFor()
  assert.equal(await page.locator(".game-status").count(),0)
}

async function openGamePage(page) {
  const nav = page.locator(".sidebar nav")
  const game = nav.getByRole("button",{name:"游戏模式",exact:true})
  assert.deepEqual(await nav.locator("button").evaluateAll(items =>
    items.slice(0,4).map(item => item.getAttribute("aria-label"))), ["设备总览","游戏模式","灵动岛","电量历史"])
  await game.click()
  await page.locator(".game-status").waitFor()
  assert.equal(await game.getAttribute("aria-current"),"page")
  assert.equal(await page.evaluate(()=>window.snapshots.at(-1).page),"game")
}

async function alertSounds(page,tab,button) {
  await tab("提示声音")
  assert.equal(await page.getByRole("tab",{name:"游戏模式",exact:true}).count(),0)
  const picker=button("导入声音")
  await picker.click()
  await page.waitForFunction(()=>window.pickedCount===1)
  assert.equal(await page.locator(".sound-import").count(),0)
  await page.evaluate(()=>window.failedPicker=true)
  await picker.click()
  await page.locator(".sound-library [role=alert]").waitFor()
  await page.evaluate(()=>window.failedPicker=false)
  const wav=Buffer.alloc(44+4800)
  wav.write("RIFF",0);wav.writeUInt32LE(wav.length-8,4);wav.write("WAVEfmt ",8)
  wav.writeUInt32LE(16,16);wav.writeUInt16LE(1,20);wav.writeUInt16LE(1,22);wav.writeUInt32LE(24000,24)
  wav.writeUInt32LE(48000,28);wav.writeUInt16LE(2,32);wav.writeUInt16LE(16,34)
  wav.write("data",36);wav.writeUInt32LE(4800,40)
  for(let i=0;i<2400;i++) wav.writeInt16LE(Math.round(3800*Math.sin(i/5)*Math.exp(-i/480)),44+i*2)
  const fname="无线键盘 · 温柔电子音.wav"
  const prepare = async buffer => {
    const length=Buffer.alloc(2)
    length.writeUInt16LE(Buffer.byteLength(fname))
    await page.evaluate(bytes=>window.pickedBytes=bytes,[...Buffer.concat([length,Buffer.from(fname),buffer])])
  }
  await prepare(wav)
  await picker.click()
  await page.locator(".sound-import").waitFor()
  const row=page.locator('[data-sound-device="k1"]')
  const pickTone=async(index,name)=>{
    await row.locator(".select__trigger").nth(index).click()
    await page.getByRole("option",{name,exact:true}).click()
  }
  await pickTone(0,fname)
  await pickTone(1,"静音")
  await page.waitForFunction(()=>window.devicePrefs.k1.normal_sound?.startsWith("local-") && window.devicePrefs.k1.game_sound==="mute")
  await page.locator(".sound-import button[disabled]").last().waitFor()
  await page.locator(".sound-clip").first().click()
  assert.deepEqual(await page.evaluate(()=>window.lastSound),{id:"drop",volume:35,
    playback:{loop_enabled:false,play_count:3,interval_ms:500}})
  assert.equal(await page.evaluate(()=>window.sounds[0].duration),100)
  await page.locator('.sound-profile[data-mode=game_sound] .switch__control').first().click()
  await page.waitForFunction(()=>window.preferences.game_sound.enabled)
  const profile=page.locator('.sound-profile[data-mode=game_sound]')
  await profile.locator(".switch__control").nth(1).click()
  const values=profile.locator(".sound-repeat input:not([type=hidden])")
  for (const [i,v] of ["4","0.2"].entries()) {
    await values.nth(i).fill(v)
    await values.nth(i).press("Tab")
  }
  await page.waitForFunction(()=>window.preferences.game_sound.play_count===4 && window.preferences.game_sound.interval_ms===200)
  assert.equal(await page.evaluate(()=>window.preferences.normal_sound?.loop_enabled ?? false),false)
  const second = page.locator('[data-sound-device=k2]')
  const pickFile = async buffer => {
    await second.locator(".select__trigger").nth(1).click()
    await prepare(buffer)
    await page.getByRole("option",{name:"导入并使用",exact:false}).click()
  }
  await pickFile(Buffer.from("unreadable"))
  await second.getByRole("alert").waitFor()
  assert.equal(await page.evaluate(()=>window.devicePrefs.k2?.game_sound),undefined)
  await pickFile(wav)
  await page.waitForFunction(()=>window.devicePrefs.k2?.game_sound===window.sounds[0].id)
  await second.locator(".tone-choice").nth(1).locator("button.button").click()
  await page.waitForFunction(()=>window.lastSound?.id===window.sounds[0].id)
  assert.deepEqual(await page.evaluate(()=>window.lastSound.playback),{loop_enabled:true,play_count:4,interval_ms:200})
  assert.equal(await page.evaluate(()=>window.devicePrefs.k2.normal_sound),undefined)
  assert.equal(await page.evaluate(()=>window.devicePrefs.k1.game_sound),"mute")
  await second.locator(".select__trigger").nth(1).click()
  await page.getByRole("option",{name:"静音",exact:true}).click()
  for(const w of [1100,840,620,480,418]){
   await page.setViewportSize({width:w,height:765})
   const overflow=await page.locator(".workspace").evaluate(w=>w.scrollWidth-w.clientWidth)
   assert(overflow<=1,"sounds at "+w)
  }
  await pickTone(0,"水滴")
  const events=page.locator(".sound-events")
  const eventRow=id=>events.locator('[data-event="'+id+'"]')
  const chooseEvent=async(id,name)=>{
    await eventRow(id).locator(".select__trigger").click()
    await page.getByRole("option",{name,exact:typeof name==="string"}).click()
  }
  assert.equal(await events.locator(".sound-event").count(),7)
  await chooseEvent("low","轻扣")
  await chooseEvent("emergency","静音")
  await chooseEvent("charge_limit",fname)
  await page.waitForFunction(()=>window.preferences.normal_sound.event_tones.charge_limit===window.sounds[0].id)
  assert.equal(await eventRow("emergency").locator("button.button").isDisabled(),true)
  // The imported tone is referenced by one event only.
  assert.equal(await page.locator(".sound-import button[aria-label*='从声音库删除']").isDisabled(),true)
  await eventRow("charge_limit").locator("button.button").click()
  await page.waitForFunction(()=>window.lastSound?.id===window.sounds[0].id)
  await events.getByRole("button",{name:"游戏模式",exact:true}).click()
  assert.equal(await events.locator(".sound-event").count(),3)
  await chooseEvent("low","微风")
  await eventRow("low").locator("button.button").click()
  await page.waitForFunction(()=>window.lastSound?.id==="air")
  assert.equal(await page.evaluate(()=>window.lastSound.playback.interval_ms),200)
  await events.getByRole("button",{name:"普通模式",exact:true}).click()
  assert.equal(await page.locator("[data-style-files]").count(),0)
  await chooseEvent("charge_limit",/^跟随默认/)
  await page.waitForFunction(()=>!window.preferences.normal_sound.event_tones.charge_limit)
  assert.deepEqual(await page.evaluate(()=>window.preferences.normal_sound.event_tones),{low:"click",emergency:"mute"})
  assert.deepEqual(await page.evaluate(()=>window.preferences.game_sound.event_tones),{low:"air"})
  // Two devices can override the same event independently. Local clips used
  // only by one status must still be retained in the sound library.
  await row.locator(".sound-expand").click()
  await second.locator(".sound-expand").click()
  const perEvent=(device,id)=>device.locator('[data-event="'+id+'"]')
  const chooseOverride=async(device,id,name)=>{
    await perEvent(device,id).locator(".select__trigger").click()
    await page.getByRole("option",{name,exact:typeof name==="string"}).click()
  }
  assert.equal(await row.locator(".sound-event").count(),7)
  await chooseOverride(row,"low",fname)
  await chooseOverride(second,"low","玻璃轻响")
  await chooseOverride(row,"critical","静音")
  await chooseOverride(row,"likely_full","木鱼")
  await page.waitForFunction(()=>window.devicePrefs.k1.normal_event_tones?.likely_full==="wood")
  assert.deepEqual(await page.evaluate(()=>window.devicePrefs.k1.normal_event_tones),
    {low:"local-"+"e".repeat(64),critical:"mute",likely_full:"wood"})
  assert.deepEqual(await page.evaluate(()=>window.devicePrefs.k2.normal_event_tones),{low:"glass"})
  await perEvent(row,"low").locator("button.button").click()
  await page.waitForFunction(()=>window.lastSound?.id===window.sounds[0].id)
  assert(await perEvent(row,"critical").locator("button.button").isDisabled())
  assert(await page.locator(".sound-import button[aria-label*='从声音库删除']").isDisabled())
  await row.getByRole("button",{name:"游戏模式",exact:true}).click()
  assert.equal(await row.locator(".sound-event").count(),3)
  await row.getByText(/该设备已静音/).waitFor()
  await pickTone(1,/^跟随状态设置/)
  await chooseOverride(row,"low","轻扣")
  await page.waitForFunction(()=>window.devicePrefs.k1.game_event_tones?.low==="click")
  assert.equal(await page.evaluate(()=>window.devicePrefs.k2.game_event_tones?.low),undefined)
  assert.equal(await page.evaluate(()=>window.preferences.game_sound.event_tones.low),"air")
  await row.locator(".sound-expand").click()
  await row.locator(".sound-expand").click()
  assert.match(await perEvent(row,"low").innerText(),/无线键盘/)
  await chooseOverride(row,"low",/^跟随上级/)
  await page.waitForFunction(()=>!window.devicePrefs.k1.normal_event_tones.low)
  assert.equal(await page.evaluate(()=>window.devicePrefs.k2.normal_event_tones.low),"glass")
  await perEvent(row,"low").locator("button.button").click()
  await page.waitForFunction(()=>window.lastSound?.id==="drop")
  assert.equal(await page.locator("[data-style-files]").count(),0)
  await page.locator(".sound-import button[aria-label*='从声音库删除']").click()
  await button("删除").click()
  await page.locator(".sound-import").waitFor({state:"detached"})
  await page.setViewportSize({width:1120,height:758})
  // Leaving before playback has acknowledged must also cancel that audition.
  await page.evaluate(()=>window.delaySound=true)
  await page.locator(".sound-clip").last().click()
  await page.waitForFunction(()=>window.lastSound.id==="click" && window.completeSound)
  await openGamePage(page)
  await page.waitForFunction(()=>window.lastSound.id===null)
  await page.evaluate(()=>{window.delaySound=false; window.completeSound()})
  await button("游戏模式 · 设置提示声音").click()
  await page.locator(".sound-profile[data-mode=game_sound] .select__trigger:focus").waitFor()
  await tab("低电提醒")
  const example=page.locator(".level-preview")
  const previewReading=()=>example.locator(".tray-sample canvas").evaluateAll(nodes=>nodes.map(
    n=>n.getContext("2d").getImageData(0,0,1,1).data[0]))
  await example.locator(".ba-example").waitFor()
  await page.waitForFunction(()=>window.levelSample?.key)
  await page.waitForFunction(()=>[...document.querySelectorAll(".level-row canvas")].every(c=>c.width===Math.round(28*devicePixelRatio))
    && [...document.querySelectorAll(".level-preview .tray-sample canvas")].every((c,i)=>c.width===(i%2?16:Math.round(44*devicePixelRatio))))
  await changeTraySide(page, ".level-preview .tray-sample canvas:nth-of-type(2)", [20,32])
  await example.getByRole("button",{name:"已充满",exact:true}).click()
  await example.locator('[data-stage=full]').waitFor()
  assert.deepEqual(await previewReading(),[100,100,100,100])
  await example.getByRole("button",{name:"低电提醒",exact:true}).click()
  assert.deepEqual(await previewReading(),Array(4).fill(await page.evaluate(()=>window.levelSample.levels[0])))
  await button("普通模式 · 设置提示声音").click()
  await page.locator(".sound-profile[data-mode=normal_sound] .select__trigger:focus").waitFor()
}

async function conditionalDesigns(page, tab) {
  const card = page.locator(".card-studio"), icon = page.locator(".icon-studio")
  const click = (area, name) => area.getByRole("button", { name, exact: true }).click()
  const addBand = async area => {
    await click(area, "添加电量区间")
    const box = page.locator(".rule-dialog")
    assert.equal(await box.getByLabel("最低电量").inputValue(), "0")
    assert.equal(await box.getByLabel("最高电量").inputValue(), "10")
    await click(box, "创建设计")
    await box.waitFor({ state: "detached" })
  }
  const fill = async (area, text) => {
    await click(area, "清空画布")
    await area.locator("[data-add=text]").click()
    await area.getByLabel("文字内容", { exact: true }).fill(text)
  }
  const clear = await page.evaluate(() => window.preferences.card_layouts)
  await tab("卡片设计")
  const kinds = () => card.locator(".studio-hit").evaluateAll(els=>els.map(el=>el.dataset.layerKind))
  const initial = await kinds()
  assert(initial.includes("icon") && initial.includes("shape"),"stock layers are immediately editable")
  await addBand(card)
  await card.locator('.studio-art [data-layer-kind=icon]').click()
  await click(card, "像素")
  await click(card, "键盘")
  await card.locator('.studio-art [data-pixel-device=keyboard]').waitFor()
  await click(card, "默认设计")
  assert.equal(await card.locator(".studio-art [data-pixel-device]").count(), 0)
  await click(card, "0–10%")
  await card.locator('.studio-art [data-pixel-device=keyboard]').waitFor()
  await fill(card, "only 0 to 10")
  await click(card, "添加电量区间")
  const box = page.locator(".rule-dialog")
  await box.getByLabel("最低电量").fill("10")
  assert(await box.getByRole("button",{name:"创建设计"}).isDisabled())
  await click(box, "取消")
  await click(card, "添加设备状态")
  await page.getByRole("menuitem", { name: "满格或已充满", exact: true }).waitFor()
  await page.getByRole("menuitem", { name: "充电中", exact: true }).click()
  assert.deepEqual(await kinds(),initial,"start every new condition from the default")
  await click(card,"从…复制")
  await copyDesign(page,"0–10%")
  await card.locator(".studio-art").getByText("only 0 to 10").waitFor()
  await click(card,"从…复制")
  await copyDesign(page,"默认设计")
  assert.deepEqual(await kinds(),initial)
  await click(card,"撤销")
  await card.locator(".studio-art").getByText("only 0 to 10").waitFor()
  await fill(card, "only charging")
  await click(card, "应用设计")
  await card.getByRole("button", {name:"已应用", exact:true}).waitFor()
  await page.evaluate(() => {
    window.setDeviceState(1, { percent: 10, level: "" })
    window.fire("route", "overview")
  })
  const text = name => page.locator('.studio-tile[data-device-key="k1"]').getByText(name)
  await text("only 0 to 10").waitFor()
  await page.evaluate(() => window.setDeviceState(1, { charging: true }))
  await text("only charging").waitFor()
  await page.evaluate(() => window.setDeviceState(1, { charging: false, percent: 11 }))
  await text("11%").first().waitFor()
  assert.equal(await page.getByText("only 0 to 10").count(), 0)
  await page.evaluate(original => {
    window.preferences.card_layouts = original
    window.setDeviceState(1, { charging:false, percent:82, level:undefined })
    window.fire("route", "settings")
  }, clear)
  await tab("托盘")
  await tab("任务栏与屏幕")
  const open = n => click(page, "设计任务栏图标 · Test " + n)
  await open(2)
  await addBand(icon)
  await icon.locator(".icon-hit[data-layer-kind=icon]").click()
  await click(icon, "像素")
  await click(icon, "麦克风")
  await icon.locator('[aria-label="图案风格"] [data-pixel-device=microphone]').waitFor()
  await fill(icon, "conditional icon")
  await click(icon,"从…复制")
  await copyDesign(page,"默认设计")
  await icon.locator(".icon-hit[data-layer-kind=reading]").waitFor()
  await click(icon,"撤销")
  await icon.locator(".icon-hit[data-layer-kind=text]").waitFor()
  await click(icon, "删除条件设计")
  await click(icon, "撤销")
  await click(icon, "0–10%")
  await click(icon, "保存设计")
  await icon.waitFor({ state: "detached" })
  await open(1)
  assert.equal(await icon.getByText("0–10%").count(), 0)
  await click(icon, "取消设计")
  await icon.waitFor({ state: "detached" })
  await open(2)
  await click(icon, "0–10%")
  assert.equal(await icon.locator(".icon-hit").count(), 1)
  await icon.locator(".icon-hit").click()
  assert.equal(await icon.getByLabel("文字内容",{ exact: true }).inputValue(), "conditional icon")
  await click(icon, "取消设计")
  await icon.waitFor({ state: "detached" })
  await open(1)
  await click(icon,"从…复制")
  await copyDesign(page,"Test 2",{all:true,preview:"0–10%"})
  await click(icon,"0–10%")
  await icon.locator(".icon-hit[data-layer-kind=text]").waitFor()
  await click(icon,"从…复制")
  await copyDesign(page,"内置默认设计",{area:"独立托盘图标"})
  await icon.locator(".icon-hit[data-layer-kind=ring]").waitFor()
  await icon.locator(".copy-trigger:focus").waitFor()
  await page.keyboard.press("Control+z")
  await icon.locator(".icon-hit[data-layer-kind=text]").waitFor()
  await page.keyboard.press("Control+y")
  await icon.locator(".icon-hit[data-layer-kind=ring]").waitFor()
  await page.keyboard.press("Control+s")
  await icon.waitFor({state:"detached"})
  const [from,to] = await page.evaluate(()=>["k2","k1"].map(k=>window.devicePrefs[k].dock_layout))
  assert.equal(from.rules[0].design.items[0].text,"conditional icon")
  assert.deepEqual(from.rules[0].condition,to.rules[0].condition)
  assert.deepEqual(from.items,to.items)
  assert.equal(to.rules[0].design.width,to.rules[0].design.height)
  // A range can keep different artwork from the default. Both must survive
  // whole-design copying, and a subsequent edit must be local to one device.
  const fixture = imageFixture(page)
  const picture = async color => {
    await icon.locator(".image-import input[type=file]").setInputFiles(await fixture("png",color))
    await click(icon,"确认导入")
  }
  const finish = async () => {
    await click(icon,"保存设计")
    await icon.waitFor({state:"detached"})
    return page.evaluate(()=>[window.devicePrefs.k1,window.devicePrefs.k2])
  }
  await open(1)
  await icon.locator("[data-add=image]").click()
  await picture("#1144bb")
  await click(icon,"0–10%")
  await click(icon,"从…复制")
  await copyDesign(page,"默认设计")
  await icon.locator(".icon-hit[data-layer-kind=image]").click()
  await picture("#ef4700")
  const [original]=await finish()
  const low = original.dock_layout.rules[0].image
  assert(original.dock_image.includes("1144bbff") && low.includes("ef4700ff"))
  await open(2)
  await click(icon,"从…复制")
  await copyDesign(page,"Test 1",{all:true,preview:"0–10%"})
  const [,copy]=await finish()
  assert.equal(copy.dock_image,original.dock_image)
  assert.deepEqual(copy.dock_layout,original.dock_layout)
  await open(2)
  await click(icon,"0–10%")
  await icon.locator(".icon-hit[data-layer-kind=image]").click()
  await picture("#aacb62")
  const [unchanged,revised]=await finish()
  assert.deepEqual(unchanged,original)
  assert.equal(revised.dock_image,original.dock_image)
  assert(revised.dock_layout.rules[0].image.includes("aacb62ff"))
  await page.evaluate(() => {
    delete window.devicePrefs.k1.dock_layout
    delete window.devicePrefs.k1.dock_image
    delete window.devicePrefs.k2.dock_layout
    delete window.devicePrefs.k2.dock_image
    window.fire("changed")
  })
  await tab("托盘图标")
}

async function checkMotion(page, tab) {
  await tab("主题")
  const options = page.getByRole("group", { name: "界面动效", exact: true })
  const pick = async (label, mode) => {
    await options.getByRole("button",{name:label,exact:true}).click()
    await page.locator('html[data-motion="' + mode + '"]').waitFor()
  }
  await pick("不开启", "off")
  await page.getByRole("button",{name:"模拟电量变化"}).click()
  assert.equal(await page.locator(".motion-example output").textContent(), "43%")
  await pick("完整","full")
  await page.evaluate(()=>window.fire("route","overview"))
  const tile = page.locator('[data-device-key="k1"]').first()
  const delta = tile.locator(".charge-delta")
  await tile.waitFor()
  const set = async state => page.evaluate(state=>window.setDeviceState(1, state),state)
  assert.equal(await delta.textContent(),"")
  await set({percent:18})
  await page.waitForFunction(()=>document.querySelector("[data-device-key=k1] .charge-delta")?.textContent === "−64%")
  assert.equal(await tile.locator(".runtime-reading strong").textContent(), "18%")
  await set({percent:16, charging:true})
  await page.waitForFunction(()=>document.querySelector("[data-device-key=k1] .charge-delta")?.textContent === "−2%")
  await page.waitForFunction(()=>document.querySelector("[data-device-key=k1] .charge-track > span")?.style.width === "16%")
  await set({percent:60, charging:false, level:"Low"})
  await tile.locator(".label-value").waitFor()
  assert.equal(await delta.textContent(),"")
  assert.equal(await tile.locator(".charge-track").count(),0)
  await set({percent:53, level:""})
  await tile.locator(".charge-track").waitFor()
  assert.equal(await delta.textContent(),"")
  await page.evaluate(()=>{ window.preferences.game_mode="on"; window.fire("changed") })
  await page.locator("html[data-motion=reduced][data-gaming]").waitFor()
  await set({percent:82, level:undefined})
  await tile.getByText("82%").first().waitFor()
  assert.equal(await delta.textContent(),"")
  await page.evaluate(()=>{ window.preferences.game_mode="off"; window.fire("changed") })
  await page.locator("html[data-motion=full]:not([data-gaming])").waitFor()
  await page.evaluate(()=>window.fire("route","settings"))
  await tab("主题")
  await pick("跟随系统", "reduced")
}

async function personalization(page) {
  const tab = name => page.getByRole("tab", {name, exact:true}).click()
  const button = name => page.getByRole("button", {name, exact:true})
  await alertSounds(page,tab,button)
  await conditionalDesigns(page, tab)
  await checkMotion(page, tab)
  await tab("主题")
  assert.equal(await page.locator("footer button").count(),0)
  assert.equal(await page.getByRole("radio").count(), 51)
  const newYear = page.getByRole("radio",{name:"新年 2027",exact:true})
  await page.locator('.theme-swatches [data-palette-id="new-year-2027"] .radio__content').click()
  await page.waitForFunction(()=>window.preferences.theme_dark==="new-year-2027" && window.preferences.dark===true)
  await page.locator('html.dark[data-palette="new-year-2027"]:not([data-pixel])').waitFor()
  assert.ok(await newYear.isChecked())
  const yearArt = page.locator(".shell .heading .year-art")
  await yearArt.waitFor()
  assert.ok(await yearArt.evaluate(el=>getComputedStyle(el,"::after").backgroundImage!=="none"))
  await page.emulateMedia({colorScheme:"light"})
  assert.equal(await page.locator("html").getAttribute("data-palette"), "new-year-2027")
  await page.locator(".theme-swatches").getByText("初雪",{exact:true}).click()
  await page.waitForFunction(()=>window.preferences.dark===false && document.documentElement.dataset.palette==="snow")
  assert.equal(await newYear.isChecked(),false)
  assert.equal(await yearArt.isVisible(),false)
  assert.equal(await page.getByRole("group",{name:"外观模式"}).count(),0)
  await page.emulateMedia({colorScheme:"light"})
  await page.evaluate(()=>{window.preferences.dark=null;window.preferences.theme_light="snow";window.fire("changed")})
  await page.locator('html[data-palette="snow"] .theme-swatches .radio[data-automatic]').waitFor()
  await page.locator(".theme-swatches").getByText("初雪",{exact:true}).click()
  await page.waitForFunction(()=>window.preferences.dark===false && document.querySelector('input[value="snow"]')?.checked)
  await page.emulateMedia({colorScheme:"dark"})
  assert.equal(await page.locator("html").getAttribute("data-palette"),"snow")
  await page.emulateMedia({colorScheme:"light"})
  const pixels = page.locator(".pixel-swatches")
  assert.deepEqual(await page.locator(".theme-choices .theme-swatches").evaluateAll(rows => rows.map(row => row.classList.contains("pixel-swatches"))), [false, false, true])
  assert.equal(await pixels.locator(".pixel-mark").count(),10)
  for(const [label,id] of [["薄荷新芽","sprout"],["深空飞船","ship"]]) {
    await pixels.getByText(label,{exact:true}).click()
    await page.locator('html[data-pixel="'+id+'"] .pixel-scene').waitFor()
    assert.equal(await page.evaluate(()=>window.preferences.dark), id==="ship")
    await page.evaluate(()=>window.fire("route","overview"))
    await page.locator('[data-device-key=k1] [data-pixel-device]').first().waitFor()
    await page.evaluate(()=>window.fire("route","settings"))
    await tab("主题")
  }
  await page.evaluate(()=>window.fire("route","capture"))
  await page.locator("html:not([data-palette],[data-pixel]) .shell[data-page=capture]").waitFor()
  assert.equal(await page.locator(".pixel-scene").count(),0)
  await page.evaluate(()=>window.fire("route","settings"))
  await page.locator("html[data-pixel=ship]").waitFor()
  await tab("主题")
  await page.locator(".theme-swatches").filter({has:page.locator('input[value="aurora"]')}).getByText("极光",{exact:true}).click()
  await page.locator('html[data-palette="aurora"]').waitFor()
  assert.equal(await page.locator("html[data-pixel]").count(),0)
  await tab("托盘")
  await checkTrayModes(page)
  await button("每台设备一个图标").click()
  await button("圆环").click()
  await button("#58a6ff").click()
  await page.waitForFunction(()=>window.preferences.device_tray_color==="#58a6ff")
  assert.equal(await page.evaluate(()=>window.preferences.tray_mode),"device")
  await button("图标＋电量条").click()
  await page.locator('.tray-device-face[aria-pressed="true"]').waitFor()
  assert.equal(await page.locator('.tray-device-face[aria-pressed="true"] canvas').count(),5)
  async function checkAlertSamples(dock) {
    const rows = await page.evaluate(dock => ["device","halo","glyph"].map(style =>
      window.previewRequests.filter(x => x.dock === dock && x.style === style && x.kind)
        .slice(-5).map(x => x.percent)), dock)
    // The fixture uses custom levels. All three styles should preview all three warnings.
    for (const row of rows) assert.deepEqual(row, [100,75,30,20,10])
  }
  await checkAlertSamples(false)
  await button("图标＋电量环").click()
  await page.waitForFunction(()=>window.preferences.device_tray_style==="halo")
  await page.waitForFunction(()=>[...document.querySelectorAll(".tray-device-face canvas")].every(c=>
    c.width===Math.round(32*devicePixelRatio) && c.height===c.width && c.getBoundingClientRect().width===32 && c.style.imageRendering!=="pixelated"))
  for (const [name,rounded] of [["经典线框",false],["圆润线框",true]]) {
    await page.locator(".tray-defaults").getByRole("button",{name,exact:true}).click()
    await page.waitForFunction(v=>window.preferences.tray_rounded_icons===v,rounded)
  }
  const trayProfile = page.locator(".tray-defaults .tray-design-profile")
  await trayProfile.getByRole("button",{name:"图标颜色",exact:true}).click()
  await trayProfile.getByRole("button",{name:"#9470ff",exact:true}).click()
  await page.waitForFunction(()=>window.preferences.device_tray_symbol_color==="#9470ff" &&
    window.previewRequests.some(p=>p.style==="halo" && p.symbolColor==="#9470ff" && p.color==="#58a6ff"))
  await trayProfile.getByRole("button",{name:"恢复自动",exact:true}).click()
  await page.waitForFunction(()=>window.preferences.device_tray_symbol_color===null)
  await button("数字").click()
  await trayProfile.getByRole("button",{name:"数字颜色",exact:true}).click()
  await trayProfile.getByRole("button",{name:"#34d4cf",exact:true}).click()
  await page.waitForFunction(()=>window.preferences.device_tray_digit_color==="#34d4cf" &&
    window.previewRequests.some(p=>p.style==="number" && p.digitColor==="#34d4cf" && p.color==="#58a6ff"))
  await button("图标＋电量环").click()
  const strokeControl = name => page.locator(".tray-defaults").getByRole("slider",{name,exact:true})
  await strokeControl("电量环 · 线宽").press("ArrowLeft")
  await page.waitForFunction(()=>window.preferences.tray_ring_width===3)
  await strokeControl("图标线宽").press("ArrowRight")
  await page.waitForFunction(()=>window.preferences.tray_symbol_weight===105 && window.preferences.tray_ring_width===3)
  await page.locator(".tray-design-profile").getByRole("button",{name:"恢复默认",exact:true}).click()
  await page.waitForFunction(()=>window.preferences.tray_symbol_weight===100 && window.preferences.tray_ring_width===4)
  await button("仅彩色图标").click()
  await page.waitForFunction(()=>window.preferences.device_tray_style==="glyph")
  await checkBulkIconReset(page, tab)
  await tab("显示规则")
  assert.equal(await page.locator(".tray-defaults:visible,.display-device:visible,.taskbar-defaults:visible").count(),0)
  await page.getByText("悬停显示电量",{exact:true}).waitFor()
  const row = key => page.locator('[data-device-placement="' + key + '"]')
  const device = row("k1")
  const click = (area, name) => area.getByRole("button", {name, exact:true}).click()
  const selected = (area, name) => area.getByRole("button", {name, exact:true, pressed:true}).waitFor()
  const pref = (key = "k1") => page.evaluate(k => window.devicePrefs[k], key)
  const channel = (area, id) => area.locator('[data-icon-channel="' + id + '"]')
  const tray = channel(device, "tray")
  const dock = channel(device, "taskbar")
  async function openDeviceHover() {
    await tab("托盘")
    await tab("设备设置")
    const expand = device.locator(".display-design-toggle")
    if (await expand.getAttribute("aria-expanded") !== "true") await expand.click()
    await click(device,"悬停设计")
  }
  const offline = row("k14")
  const sleeping = row("k15")
  const showOffline = page.locator('[data-global-icons="offline"]')
  const showSleeping = page.locator('[data-global-icons="sleeping"]')
  const hidden = r => r.getByText(/图标已隐藏/)
  await page.evaluate(()=>{
    window.setDeviceState(14,{connected:false,live:false,asleep:true})
    window.setDeviceState(15,{asleep:true,live:false})
  })
  assert(await showOffline.locator("input").isChecked())
  assert(await showSleeping.locator("input").isChecked())
  await showOffline.click()
  await tab("设备设置")
  await hidden(offline).waitFor()
  assert.equal(await hidden(sleeping).count(),0)
  await tab("显示规则")
  await showSleeping.click()
  await button("Test 14 · 休眠与离线").click()
  await hidden(sleeping).waitFor()
  const control=offline.locator('[data-icon-visibility="offline"]')
  await selected(offline,"休眠与离线")
  await selected(control,"跟随全局")
  await click(control,"显示")
  await hidden(offline).waitFor({state:"detached"})
  assert.equal((await pref("k14")).show_offline_icons,true)
  await click(control,"隐藏")
  await hidden(offline).waitFor()
  await tab("显示规则")
  await showOffline.click()
  await page.waitForFunction(()=>window.preferences.show_offline_icons===true)
  await button("Test 14 · 休眠与离线").click()
  await hidden(offline).waitFor()
  await click(control,"跟随全局")
  await hidden(offline).waitFor({state:"detached"})
  assert.equal((await pref("k14")).show_offline_icons,null)
  await offline.locator(".display-design-toggle").click()
  await page.evaluate(()=>{
    window.setDeviceState(14,{connected:true,live:true,asleep:false})
    window.setDeviceState(15,{asleep:false,live:true})
  })
  await hidden(sleeping).waitFor({state:"detached"})
  await tab("显示规则")
  await showSleeping.click()
  await page.waitForFunction(()=>window.preferences.show_sleeping_icons===true)
  await tab("任务栏与屏幕")
  const defaults = page.locator(".taskbar-defaults")
  await defaults.locator(".tray-device-face canvas").first().waitFor()
  await checkAlertSamples(true)
  await click(defaults,"自定义")
  await page.waitForFunction(()=>window.preferences.dock_icon_size===20)
  await defaults.locator(".dock-tuning .switch").first().click()
  await defaults.getByText("图标间距",{exact:true}).waitFor()
  const trayStyle = await page.evaluate(()=>window.preferences.device_tray_style)
  await selected(defaults,"读数下方电量条")
  for(const [label,style] of [["经典","classic"],["彩色电池","battery"],["圆环","ring"],["数字","number"],
    ["仅彩色图标","glyph"],["读数下方电量条","inline"],["图标＋电量条","device"],["图标＋电量环","halo"]]) {
    await click(defaults,label)
    await page.waitForFunction(v=>window.preferences.dock_default_style===v,style)
    await selected(defaults,label)
  }
  await defaults.getByText("轨道不透明度",{exact:true}).waitFor()
  await selected(defaults,"仅图标")
  await click(defaults,"图标、名称和读数")
  await click(defaults,"#9470ff")
  await page.waitForFunction(()=>window.preferences.dock_default_label==="name" && window.preferences.dock_default_color==="#9470ff")
  await tab("托盘图标")
  await tab("任务栏与屏幕")
  await selected(defaults,"图标＋电量环")
  const distinguish = page.getByRole("switch",{name:"用短标签区分同类设备"})
  assert.equal(await distinguish.isChecked(),true)
  await distinguish.press("Space")
  await page.waitForFunction(el=>!el.checked && window.preferences.dock_distinguish===false,await distinguish.elementHandle())
  await distinguish.press("Space")
  await page.waitForFunction(el=>el.checked && window.preferences.dock_distinguish===true,await distinguish.elementHandle())
  await selected(defaults,"图标、名称和读数")
  await selected(defaults,"#9470ff")
  const family = defaults.locator(".icon-palette .select__trigger")
  for (const [name,hex] of [["国风","#a52c35"],["莫兰迪","#bd9295"],["马卡龙","#f795b8"],
    ["穆夏","#78444a"],["宫崎骏","#226ca5"],["浮世绘","#213d63"]]) {
    await family.click()
    await page.getByRole("option",{name,exact:true}).click()
    await defaults.getByRole("button",{name:hex,exact:true}).waitFor()
    assert.equal(await page.evaluate(()=>window.preferences.dock_default_color),"#9470ff")
  }
  await click(defaults,"#213d63")
  await page.waitForFunction(()=>window.preferences.dock_default_color==="#213d63")
  const hex = defaults.getByRole("textbox",{name:/HEX/})
  await hex.fill("not rgb")
  await hex.press("Enter")
  assert.equal(await hex.inputValue(),"#213D63")
  await hex.fill("aa26F1")
  await hex.press("Enter")
  await page.waitForFunction(()=>window.preferences.dock_default_color==="#aa26f1")
  await click(defaults,"恢复默认外观")
  await selected(defaults,"读数下方电量条")
  await selected(defaults,"图标和读数")
  assert.equal(await page.evaluate(()=>window.preferences.device_tray_style),trayStyle)
  await defaults.locator(".dock-tuning .switch").first().click()
  await click(defaults,"标准")
  await page.waitForFunction(()=>window.preferences.dock_icon_size===0 && !window.preferences.dock_auto && !window.preferences.dock_halo)
  await checkTaskbarDesigner(page)
  await checkSameNames(page)
  await button("Test 1 · 位置与大小").click()
  await selected(device,"位置与大小")
  const arrangement = device.getByRole("group",{name:"自动排列",exact:true})
  // A saved monitor must not silently opt out of the global arrangement.
  const previousSpot = (await pref()).dock_position
  await page.evaluate(() => {
    Object.assign(window.devicePrefs.k1, {dock_position:{monitor:"main",x:3600,y:9967},dock_floating:false})
    window.preferences.dock_auto=true
    window.fire("changed")
  })
  await selected(arrangement,"默认")
  await device.locator(".placement-map").waitFor({state:"detached"})
  const displayPicker=device.locator(".display-position .select__trigger")
  await displayPicker.click()
  await page.getByRole("option",{name:/显示器 2 /}).click()
  await page.waitForFunction(()=>window.devicePrefs.k1.dock_position.monitor==="second")
  assert.equal((await pref()).dock_auto ?? null,null)
  await click(arrangement,"已停用")
  await device.locator(".placement-map").waitFor()
  await click(arrangement,"默认")
  await device.locator(".placement-map").waitFor({state:"detached"})
  await page.evaluate(() => {
    window.preferences.dock_auto=false
    window.fire("changed")
  })
  await device.locator(".placement-map").waitFor()
  assert.equal((await pref()).dock_position.monitor,"second")
  await page.evaluate(spot=>{
    window.devicePrefs.k1.dock_position=spot
    window.fire("changed")
  }, previousSpot)
  await click(arrangement,"已启用")
  await page.waitForFunction(()=>window.devicePrefs.k1.dock_auto===true)
  await device.locator(".placement-map").waitFor({state:"detached"})
  await click(arrangement,"默认")
  await device.locator(".placement-map").waitFor()
  assert.equal(await device.locator(".channel-design:visible").count(),0)
  await selected(device,"跟随全局")
  await click(device,"仅任务栏")
  await selected(device,"仅任务栏")
  await click(device,"Test 1")
  const dialog=page.locator(".device-dialog")
  await selected(dialog, "仅任务栏")
  await click(dialog, "两处显示")
  await click(dialog, "麦克风")
  await dialog.locator(".device-symbol .lucide-mic").waitFor()
  // A taskbar drag during a details edit must not be overwritten on save.
  await page.evaluate(() => {
    Object.assign(window.devicePrefs.k1, {dock_position:{monitor:"second",x:3500,y:4550}, dock_floating:true})
    window.fire("changed")
  })
  await click(dialog, "保存")
  await selected(device,"两处显示")
  assert.deepEqual((await pref()).dock_position,{monitor:"second",x:3500,y:4550})
  await click(device,"托盘外观")
  await tray.locator(".channel-faces canvas").first().waitFor()
  await selected(tray,"仅彩色图标")
  assert.equal(await dock.count(),0)
  await click(tray,"圆环")
  await selected(tray,"圆环")
  await click(tray,"键盘")
  await selected(tray,"仅彩色图标")
  await selected(tray,"键盘")
  await click(tray,"#f472b6")
  await selected(tray,"#f472b6")
  await click(device,"任务栏外观")
  await selected(dock,"读数下方电量条")
  const tagField=device.getByRole("textbox",{name:"任务栏短标签"})
  assert.equal(await tagField.getAttribute("maxlength"),"3")
  await tagField.fill("S21")
  await page.waitForFunction(()=>window.devicePrefs.k1.dock_tag==="S21")
  for (const bad of ["办公","A-B"]) {
    await tagField.fill(bad)
    assert.equal(await tagField.inputValue(),"S21")
    assert.equal(await tagField.getAttribute("aria-invalid"),"true")
  }
  await tagField.fill("Key")
  await page.waitForFunction(()=>window.badgeRequests.some(r=>r.key==="k1" && r.draft?.dock_tag==="Key"))
  await tagField.fill("")
  await page.waitForFunction(()=>window.devicePrefs.k1.dock_tag===null)
  await click(dock,"手柄")
  await selected(dock,"手柄")
  await click(dock,"经典")
  await selected(dock,"经典")
  const sameColor = dock.getByRole("textbox",{name:/HEX/})
  await sameColor.fill((await sameColor.inputValue()).slice(1))
  await sameColor.press("Enter")
  await selected(dock,"彩色电池")
  await click(dock,"图标＋电量条")
  await selected(dock,"图标＋电量条")
  await dock.locator('input[type="color"]').fill("#9a16df")
  await page.waitForFunction(() => document.querySelector('[data-icon-channel="taskbar"] .icon-custom-color input[type=text]')?.value === "#9A16DF")
  await click(device,"位置与大小")
  await click(device,"图标、名称和读数")
  await selected(device,"图标、名称和读数")
  await click(device,"大号")
  await selected(device,"大号")
  await click(device,"任务栏外观")
  await dock.locator('.channel-preview[data-size="large"] canvas').waitFor()
  await page.waitForFunction(()=>window.badgeRequests.some(req=>req.key==="k1" && !req.tray &&
    req.draft?.dock_label==="name" && req.draft.dock_size==="large" && req.draft.dock_color==="#9a16df"))
  const designs=await pref()
  assert.deepEqual([designs.tray_style,designs.tray_icon,designs.tray_color],["glyph","keyboard","#f472b6"])
  assert.deepEqual([designs.dock_style,designs.dock_icon,designs.dock_color],["device","gamepad","#9a16df"])
  assert.equal(designs.dock_label,"name")
  assert.equal(designs.dock_size,"large")
  assert.equal(designs.display_icon,"microphone")
  assert.equal((await pref("k0")).tray_icon,undefined)
  await page.waitForFunction(()=>window.previewRequests.some(x=>x.kind==="gamepad"&&x.style==="device"&&x.color==="#9a16df"))
  await device.locator(".channel-faces canvas").nth(6).waitFor()
  assert.equal(await device.locator(".channel-faces canvas").count(),8)
  await page.waitForFunction(()=>[...document.querySelectorAll(".channel-faces")].every(group=>
    [...group.querySelectorAll("canvas")].every((c,i)=>{
      if(c.closest(".inline-level-face")) return c.width>c.height && c.height>0
      const size = i >= 4 && group.closest('[data-icon-channel="tray"]') ? 32 : 26
      return c.width===Math.round(size*devicePixelRatio) && c.height===c.width && c.getBoundingClientRect().width===size && c.style.imageRendering!=="pixelated"
    })))
  await importIcons(page,device,tray,dock,pref)
  await click(device,"位置与大小")
  const position=device.locator(".display-position")
  const chooseDisplay = async (number) => {
    await position.locator(".select__trigger").click()
    await page.getByRole("option",{name:new RegExp("显示器 "+number+" ")}).click()
  }
  await position.getByText("桌面悬浮").waitFor()
  await chooseDisplay(3)
  await position.getByText(/没有可用任务栏/).waitFor()
  await chooseDisplay(2)
  await position.getByText("任务栏停靠").waitFor()
  assert.deepEqual((await pref()).dock_position,{monitor:"second",x:7500,y:10000})
  assert.equal((await pref()).dock_floating,false)
  await row("k2").locator(".display-design-toggle").click()
  await click(row("k2"),"仅系统托盘")
  await selected(row("k2"),"仅系统托盘")
  await click(channel(row("k2"),"tray"),"数字")
  await selected(channel(row("k2"),"tray"),"数字")
  assert.equal(await device.locator(".device-appearance").count(),0)
  await device.locator(".display-design-toggle").click()
  await click(tray,"恢复默认外观")
  await selected(tray,"麦克风")
  const restored=await pref()
  assert.deepEqual([restored.tray_style,restored.tray_color,restored.tray_icon],[null,null,null])
  assert.equal(restored.dock_icon,"gamepad")
  assert.deepEqual(restored.dock_position,{monitor:"second",x:7500,y:10000})
  assert.equal((await pref("k2")).tray_style,"number")
  await click(device,"位置与大小")
  await click(position,"重置到主屏")
  await position.locator(".select__trigger").getByText(/主屏/).waitFor()
  assert.equal((await pref()).dock_position,null)
  assert.equal((await pref()).dock_floating,false)
  assert.equal((await pref()).dock_color,"#9a16df")
  await checkDisplayMap(page,device,pref)
  await page.evaluate(()=>window.fire("route","overview"))
  await page.locator('.shell[data-page="overview"]').waitFor()
  await page.evaluate(()=>window.fire("route","taskbar:k1"))
  await position.waitFor()
  await device.locator(".display-design-toggle").click()
  await position.waitFor({state:"detached"})
  await page.evaluate(()=>window.fire("route","taskbar:k1"))
  await position.waitFor()
  assert.equal(await page.getByRole("tab",{name:"托盘",exact:true}).getAttribute("aria-selected"),"true")
  assert.equal(await row("k2").locator(".device-appearance").count(),0)
  await click(device,"任务栏外观")
  await selected(dock,"手柄")
  for (const width of [1120,875,620,490]) {
    await page.setViewportSize({width,height:width<700?495:800})
    const overflow=await device.evaluate(el=>[el,...el.querySelectorAll(".display-row,.channel-design,.dock-controls,.mode-buttons,.display-channels,.display-position")].filter(box => box.scrollWidth>box.clientWidth+1).map(box=>box.className))
    assert.deepEqual(overflow,[],"Device controls at "+width)
    if(width===490) assert.equal(await tray.count(),0)
    if(process.env.RENDERER_SCREENSHOTS)
      await page.screenshot({path:resolve(outDir,"placement-"+width+".png")})
  }
  await page.setViewportSize({width:1120,height:758})
  await click(dock,"恢复默认外观")
  await selected(dock,"麦克风")
  const clearDock=await pref()
  assert.deepEqual([clearDock.dock_style,clearDock.dock_icon,clearDock.dock_color,clearDock.dock_size,clearDock.dock_label],[null,null,null,null,null])
  assert.equal(clearDock.display_location,"both")
  await iconCanvas(page,device,pref)
  await page.evaluate(()=>{window.widgetState="missing";window.widgetAction=undefined})
  await openGamePage(page)
  // Desktop mode offers one optional step. An existing widget skips the second step.
  const optional = page.locator(".game-overlay .game-downloads")
  await optional.getByRole("button",{name:"安装 Xbox Game Bar"}).waitFor()
  assert.match(await optional.innerText(),/可选安装/)
  assert.equal(await optional.getByRole("button").count(),1)
  assert.equal(await page.evaluate(()=>window.widgetAction),undefined)
  await optional.getByRole("button",{name:"安装 Xbox Game Bar"}).click()
  assert.equal(await page.evaluate(()=>window.widgetAction),"xbox")
  await page.evaluate(()=>{window.widgetState="widget-only";window.dispatchEvent(new Event("focus"))})
  await optional.getByRole("button",{name:"安装 Xbox Game Bar"}).waitFor()
  assert.equal(await optional.getByRole("button").count(),1)
  assert.equal(await optional.getByRole("button",{name:"安装 Xbox Game Bar"}).count(),1)
  await page.evaluate(()=>window.widgetState="ready")
  await optional.waitFor({state:"detached"})
  assert.equal(await page.evaluate(()=>window.preferences.game_overlay?.backend ?? "desktop"),"desktop")
  await button("始终开启").click()
  await page.locator(".game-status[data-active=true]").waitFor()
  await page.evaluate(()=>{
    window.setDeviceState(12,{live:false,percent:-1,kind:"headset",batteries:[
      {name:"Left",percent:85,online:true,charging:true},
      {name:"Right",percent:4,online:true,charging:false},
      {name:"Case",percent:0,online:false,charging:false},
    ],gameCheck:[{index:0,low:false,hardwareLow:false},{index:1,low:true,hardwareLow:false}]})
    window.setDeviceState(13,{live:false,percent:42,gameCheck:[{chargeOnly:true}]})
  })
  const preflight=page.locator(".game-devices > div")
  await preflight.filter({hasText:"右耳"}).waitFor()
  assert.match(await preflight.first().innerText(),/右耳[\s\S]*4%/)
  assert.equal(await preflight.first().locator("strong.text-danger").count(),1)
  assert.match(await preflight.filter({hasText:"左耳"}).innerText(),/充电中[\s\S]*85%/)
  assert.equal(await preflight.filter({hasText:"充电盒"}).count(),0)
  assert.equal(await preflight.filter({hasText:"Test 13"}).locator("strong").innerText(),"充电中")
  await page.evaluate(()=>{
    window.setDeviceState(12,{live:true,percent:71,kind:"mouse",batteries:undefined,gameCheck:undefined})
    window.setDeviceState(13,{live:true,percent:70,gameCheck:undefined})
  })
  await page.evaluate(()=>{
    window.demoSession={active:true,seconds:60,readings:{k1:[
      {part:"Left",start:91,last:89,charged:false},{part:"Right",start:88,last:90,charged:true},
    ]}}
    window.fire("changed")
  })
  const parts=page.locator(".game-results > div")
  await parts.nth(1).waitFor()
  assert.equal(await parts.count(),2)
  assert.match(await parts.first().innerText(),/91% → 89%\s+-2/)
  assert.match(await parts.nth(1).innerText(),/88% → 90%\s+\+2/)
  assert.equal(await parts.first().locator(".game-charged").count(),0)
  assert.equal(await parts.nth(1).locator(".game-charged").count(),1)
  await page.evaluate(()=>{window.demoSession=null;window.fire("changed")})
  await parts.first().waitFor({state:"detached"})
  await button("全屏自动").click()
  await page.getByText("等待全屏",{exact:true}).waitFor()
  const game=page.locator(".game-overlay")
  const config=()=>page.evaluate(()=>window.preferences.game_overlay)
  await game.locator(":scope > .game-inline .switch__control").click()
  await button("按键查看").click()
  await game.locator(".game-key").waitFor()
  assert.deepEqual(await config(),{enabled:true,mode:"shortcut",shortcut:"Ctrl+Alt+B"})
  const gameKeys=game.locator(".game-key .select__trigger")
  assert.equal(await gameKeys.count(),3)
  for (const [choice, expected] of [["不限","Ctrl+B"],["Alt","Ctrl+Alt+B"]]) {
    await gameKeys.nth(1).click()
    await page.getByRole("option",{name:choice,exact:true}).click()
    await page.waitForFunction(v=>window.preferences.game_overlay.shortcut===v,expected)
  }
  assert.equal(await page.evaluate(()=>window.preferences.overlay),undefined)
  await button("试显 8 秒").click()
  await button("结束试显").waitFor()
  await button("拖动定位").click()
  await button("取消定位").click()
  const edge=page.locator(".game-edge")
  await edge.getByRole("button",{name:"试显指示条"}).click()
  await page.waitForFunction(()=>window.hud?.edge===true)
  await edge.getByRole("button",{name:"结束试显"}).click()
  for (const label of ["拖动定位","试显指示条"]) {
    await button(label).click()
    await page.waitForFunction(()=>window.hud?.preview===true)
    await page.locator(".sidebar nav").getByRole("button",{name:"设备总览",exact:true}).click()
    await page.waitForFunction(()=>window.hud?.preview===false)
    await openGamePage(page)
    assert.equal((await config()).enabled,true)
    assert.equal((await config()).shortcut,"Ctrl+Alt+B")
  }
  await tab("位置和外观")
  await button("左下角").click()
  await button("带名称").click()
  await button("纵向排列").click()
  await game.locator(".game-field .select__trigger").click()
  await page.getByRole("option",{name:/显示器 2/}).click()
  assert.deepEqual(await config(),{enabled:true,mode:"shortcut",shortcut:"Ctrl+Alt+B",
    x:150,y:9800,style:"name",vertical:true,monitor:"second"})
  await game.getByRole("button",{name:"自定义",exact:true}).click()
  const foreground=game.locator('input[type=color][aria-label="文字和图标"]')
  await foreground.fill("#aaccff")
  await foreground.blur()
  await page.waitForFunction(()=>window.preferences.game_overlay.foreground==="#AACCFF")
  await game.getByRole("button",{name:"跟随主题",exact:true}).click()
  await page.waitForFunction(()=>window.preferences.game_overlay.appearance==="theme")
  await edge.getByRole("button",{name:"左侧",exact:true}).click()
  await page.waitForFunction(()=>window.preferences.game_overlay.edge_side==="left")
  const warningColor=edge.locator('input[type=color][aria-label="电量偏低"]')
  await warningColor.fill("#aa5500")
  await warningColor.blur()
  await page.waitForFunction(()=>window.preferences.game_overlay.edge_colors?.[0]==="#AA5500")
  await edge.getByRole("tab",{name:"触发设备"}).click()
  const triggers=edge.locator(".game-picker button")
  const totalTriggers=await triggers.count()
  assert(totalTriggers>1)
  await triggers.first().click()
  await page.waitForFunction(n=>window.preferences.game_overlay.edge_devices?.length===n-1,totalTriggers)
  const selectedTriggers=(await config()).edge_devices
  assert.equal((await config()).devices,undefined)
  await edge.getByRole("tab",{name:"位置和颜色"}).click()
  await tab("浮窗设备")
  const picker=game.locator(".game-picker button")
  const count=await picker.count()
  assert(count>1)
  await picker.nth(1).click()
  await page.waitForFunction(n=>window.preferences.game_overlay.devices?.length===n-1,count)
  assert.equal(await picker.nth(1).getAttribute("aria-pressed"),"false")
  await picker.nth(0).click()
  await page.waitForFunction(n=>window.preferences.game_overlay.devices?.length===n-2,count)
  assert.equal(await picker.nth(1).getAttribute("aria-pressed"),"false")
  assert.equal(await picker.nth(0).getAttribute("aria-pressed"),"false")
  await button("全部设备").click()
  await page.waitForFunction(()=>window.preferences.game_overlay.devices===null)
  assert.deepEqual((await config()).edge_devices,selectedTriggers)
  assert.equal((await config()).edge_side,"left")
  await tab("指示条显示器")
  await button("所有显示器").click()
  assert.deepEqual((await config()).edge_monitors,[])
  await button("选择显示器").click()
  await edge.getByRole("button",{name:/显示器 1/}).click()
  assert.deepEqual((await config()).edge_monitors,["second","main"])
  await button("跟随游戏浮窗").click()
  assert.equal((await config()).edge_monitors,null)
  await tab("位置和外观")
  for (const [name,id] of [["环形仪表","ring"],["横条电量","bar"],["分段电量","segments"],["极简数字","minimal"]]) {
    await game.getByRole("button",{name,exact:true}).click()
    assert.equal((await config()).style,id)
  }
  assert.equal(await game.locator("[data-style-files]").count(),0)
  assert.equal((await config()).monitor,"second")
  assert.deepEqual((await config()).edge_devices,selectedTriggers)
  await game.getByRole("button",{name:"试显 8 秒"}).click()
  await page.waitForFunction(()=>window.hud?.preview===true)
  const output = game.locator(".game-output")
  await output.locator(".select__trigger").click()
  assert.equal(await page.getByRole("option",{name:"自动切换",exact:true}).count(),0)
  await page.getByRole("option",{name:"Xbox Game Bar",exact:true}).click()
  await page.waitForFunction(()=>window.hud?.preview===false)
  await output.getByRole("button",{name:"打开并定位"}).click()
  assert.equal(await page.evaluate(()=>window.widgetAction),"open")
  for (const [name, key] of [["桌面浮窗","desktop"],["Xbox Game Bar","gamebar"]]) {
    await output.locator(".select__trigger").click()
    await page.getByRole("option",{name,exact:true}).click()
    await page.waitForFunction(v=>window.preferences.game_overlay.backend===v,key)
    assert.equal((await config()).monitor,"second")
    assert.deepEqual((await config()).edge_devices,selectedTriggers)
    const desktop = key==="desktop"
    if (!desktop) await output.getByRole("button",{name:"打开并定位"}).waitFor()
    assert.equal(await output.locator(".game-actions").count(),desktop?0:1)
    assert.doesNotMatch(await output.innerText(),/BatteryHub Game Bar Widget|1\.1\.1\.0|常驻模式下/)
    assert.equal(await game.locator(".game-placement").count(),desktop?1:0)
    assert.equal(await game.locator(".game-looks button").count(),7)
    assert.equal(await game.getByRole("button",{name:"纵向排列"}).count(),1)
    assert.equal(await game.getByRole("button",{name:"拖动定位"}).count(),desktop?1:0)
    assert.equal(await edge.getByRole("tab",{name:"指示条显示器"}).count(),1)
    assert.equal(await edge.getByRole("button",{name:"试显指示条"}).count(),1)
    const saved = await config()
    assert.deepEqual([saved.x,saved.y,saved.vertical],[150,9800,true])
    if(desktop) {
      await tab("指示条显示器")
      await button("选择显示器").click()
      await game.getByRole("button",{name:"拖动定位"}).click()
      await page.waitForFunction(()=>window.hud?.editing===true)
    }
  }
  await page.waitForFunction(()=>window.hud?.preview===false)
  assert.deepEqual((await config()).edge_monitors,["second"])
  const stripOutput=edge.locator(".game-output")
  await stripOutput.locator(".select__trigger").click()
  await page.getByRole("option",{name:"Xbox Game Bar",exact:true}).click()
  await page.waitForFunction(()=>window.preferences.game_overlay.edge_backend==="gamebar")
  assert.equal(await edge.getByRole("tab",{name:"指示条显示器"}).count(),0)
  assert.equal(await edge.getByRole("button",{name:"试显指示条"}).count(),0)
  await stripOutput.getByRole("button",{name:"定位指示条"}).click()
  assert.equal(await page.evaluate(()=>window.widgetAction),"open-strip")
  await output.locator(".select__trigger").click()
  await page.getByRole("option",{name:"桌面浮窗",exact:true}).click()
  await stripOutput.getByRole("button",{name:"定位指示条"}).waitFor()
  assert.equal((await config()).edge_backend,"gamebar")
  // With only the strip using Game Bar, keep the guide next to that output.
  await page.evaluate(()=>{window.widgetState="install";window.dispatchEvent(new Event("focus"))})
  await stripOutput.getByRole("button",{name:"从 Microsoft Store 安装"}).waitFor()
  assert.equal(await output.locator(".game-downloads").count(),0)
  await page.evaluate(()=>{window.widgetState="ready";window.dispatchEvent(new Event("focus"))})
  await stripOutput.getByRole("button",{name:"定位指示条"}).waitFor()
  assert.equal(await page.locator(".game-downloads").count(),0)
  assert.equal(await game.locator(".game-placement").count(),1)
  await output.locator(".select__trigger").click()
  await page.getByRole("option",{name:"Xbox Game Bar",exact:true}).click()
  const hint = game.locator(".game-hint")
  for (const [monitors,expected] of [[[2],"显示器 2 · 低电指示条已亮起"],[[1],"显示器 2 · 低电指示条已亮起 · 显示器 1"],[[],"显示器 2 · 低电指示条已亮起"]]) {
    await page.evaluate(edge_displays=>{
      window.hud={game_bar:true,game_bar_edge:true,edge:true,visible:true,display:2,shown:1,total:1,edge_displays}
      window.fire("changed")
    },monitors)
    await hint.filter({hasText:new RegExp("^正在显示 · "+expected+"$")}).waitFor()
  }
  await page.evaluate(()=>{window.hud={game_bar_pinned:true,strip_pinned:false};window.fire("changed")})
  assert.equal(await edge.getByRole("button",{name:"试显指示条"}).count(),0)
  await page.evaluate(()=>{window.hud={strip_pinned:true};window.fire("changed")})
  await edge.getByRole("button",{name:"试显指示条"}).click()
  await edge.getByRole("button",{name:"结束试显"}).click()
  await page.waitForFunction(()=>window.hud?.preview===false)
  // Older builds register only the battery view. Keep the upgrade path
  // available in the strip panel without opening the wrong view.
  await page.evaluate(()=>window.widgetState="legacy-local")
  await output.getByRole("button",{name:"刷新"}).click()
  assert.equal(await page.locator(".game-downloads").count(),0)
  await stripOutput.getByRole("button",{name:"更新小组件"}).click()
  assert.equal(await page.evaluate(()=>window.widgetAction),"install")
  await page.evaluate(()=>window.widgetState="legacy")
  await output.getByRole("button",{name:"刷新"}).click()
  await stripOutput.getByRole("button",{name:"更新小组件"}).click()
  assert.equal(await page.evaluate(()=>window.widgetAction),"update")
  await page.evaluate(()=>{window.dispatchEvent(new Event("focus"));window.widgetState="ready"})
  await stripOutput.getByRole("button",{name:"定位指示条"}).waitFor()
  await output.getByRole("button",{name:"卸载小组件"}).click()
  await output.getByRole("alert").waitFor()
  await page.evaluate(()=>window.dispatchEvent(new Event("focus")))
  await output.getByRole("alert").waitFor({state:"detached"})
  assert.equal(await page.evaluate(()=>window.widgetAction),"update")
  await output.getByRole("button",{name:"卸载小组件"}).click()
  await output.getByRole("alert").getByRole("button",{name:"取消"}).click()
  assert.equal(await page.evaluate(()=>window.widgetAction),"update")
  await output.getByRole("button",{name:"卸载小组件"}).click()
  await output.getByRole("alert").getByRole("button",{name:"卸载小组件"}).click()
  assert.equal(await page.evaluate(()=>window.widgetAction),"remove:1.2.0.0")
  await output.getByRole("button",{name:"从 Microsoft Store 安装"}).waitFor()
  assert.equal(await page.locator(".game-downloads").count(),1)
  await page.evaluate(()=>window.widgetState="unavailable")
  await output.getByRole("button",{name:"刷新"}).click()
  await output.getByRole("alert").waitFor()
  assert.equal(await page.locator(".game-downloads").count(),0)
  await page.evaluate(()=>window.widgetState="old-local")
  await output.getByRole("button",{name:"刷新"}).click()
  await output.getByRole("button",{name:"更新小组件"}).waitFor()
  assert.equal(await page.locator(".game-downloads").count(),0)
  await page.evaluate(()=>window.widgetState="local")
  await output.getByRole("button",{name:"刷新"}).click()
  await output.getByRole("button",{name:"打开并定位"}).waitFor()
  assert.equal(await output.getByRole("button",{name:"卸载小组件"}).count(),0)
  assert.equal(await page.locator(".game-downloads").count(),0)
  await page.evaluate(()=>window.widgetState="missing")
  await output.getByRole("button",{name:"刷新"}).click()
  await output.getByRole("button",{name:"安装 Xbox Game Bar"}).waitFor()
  assert.equal(await page.locator(".game-downloads button").count(),1)
  assert.equal(await game.locator(".game-hint").count(),0)
  await page.setViewportSize({width:480,height:600})
  assert(await output.locator(".game-downloads").evaluate(el=>el.scrollWidth<=el.clientWidth+1))
  assert.equal(await page.locator(".game-output").getByRole("button",{name:/定位/}).count(),0)
  assert.equal(await stripOutput.locator(".game-downloads").count(),0)
  await output.getByRole("button",{name:"安装 Xbox Game Bar"}).click()
  assert.equal(await page.evaluate(()=>window.widgetAction),"xbox")
  // Registration takes longer than one poll and can finish after focus returns.
  const checks=await page.evaluate(()=>window.widgetChecks)
  await page.waitForFunction(n=>window.widgetChecks>n,checks)
  assert.equal(await output.getByRole("button",{name:"安装 Xbox Game Bar"}).count(),1)
  assert.equal(await page.locator(".game-downloads button").count(),1)
  await page.evaluate(()=>window.widgetState="install")
  await output.getByRole("button",{name:"安装 Xbox Game Bar"}).waitFor({state:"detached"})
  assert.equal(await page.evaluate(()=>window.widgetAction),"xbox")
  assert.equal(await page.locator(".game-downloads button").count(),1)
  await output.getByRole("button",{name:"从 Microsoft Store 安装"}).click()
  assert.equal(await page.evaluate(()=>window.widgetAction),"install")
  await page.evaluate(()=>{window.dispatchEvent(new Event("focus"));window.widgetState="ready"})
  await output.getByRole("button",{name:"打开并定位"}).waitFor()
  assert.equal(await page.locator(".game-downloads").count(),0)
  assert.equal(await page.getByText("未检测到 Xbox Game Bar").count(),0)
  assert.equal(await page.getByText("安装 BatteryHub 电量小组件").count(),0)
  for(const width of [480,875,1120]){
    await page.setViewportSize({width,height:600})
    for (const panel of [game,edge]) {
      assert(await panel.getByRole("tab").evaluateAll(tabs=>tabs.length===(tabs[0].closest(".game-edge")?2:3) &&
        tabs.every(t=>t.offsetTop===tabs[0].offsetTop && Math.abs(t.offsetWidth-tabs[0].offsetWidth)<=1)),
        "Game tabs share one row at "+width)
    }
    for (const name of ["显示与快捷键","浮窗外观","浮窗设备"]){
      await tab(name)
      if (name==="浮窗外观") {
        assert(await game.locator(".game-looks .mode-buttons").evaluate(group=>{
          const buttons=group.querySelectorAll("button")
          const {columnGap,paddingLeft,paddingRight}=getComputedStyle(group)
          const inner=group.clientWidth-parseFloat(paddingLeft)-parseFloat(paddingRight)
          const half=(inner-parseFloat(columnGap))/2
          return buttons.length===7 && [...buttons].every((b,i)=>Math.abs(b.offsetWidth-(i===6?inner:half))<=1)
        }),"Overlay style buttons fill their cells at "+width)
      }
      assert(await page.locator(".workspace").evaluate(w=>w.scrollWidth<=w.clientWidth+1),name+" at "+width)
    }
  }
  for (const [width,height] of [[480,360],[620,430],[875,758],[1081,458],[1120,360],[1120,758]]) {
    await page.setViewportSize({width,height})
    await openGamePage(page)
    assert(await page.locator(".settings-page.game").evaluate(grid => {
      const panels = grid.children
      return (panels[0].offsetTop === panels[1].offsetTop) === (grid.clientWidth > 775)
    }),"game panels follow available width at " + width)
    assert(await page.locator(".sidebar").evaluate(sidebar => {
      const {top,bottom} = sidebar.getBoundingClientRect()
      return sidebar.scrollHeight <= sidebar.clientHeight + 1 &&
        Array.from(sidebar.querySelectorAll("nav button")).every(button => {
          const rect = button.getBoundingClientRect()
          return rect.top >= top && rect.bottom <= bottom && rect.height >= 30
        })
    }),"navigation fits at " + width + "×" + height)
    assert(await page.locator(".workspace").evaluate(w=>w.scrollWidth<=w.clientWidth+1),"游戏模式 at "+width)
    await page.locator(".sidebar nav").getByRole("button",{name:"设置",exact:true}).click()
    for (const name of ["托盘","主题","卡片设计"]) {
      await tab(name)
      assert(await page.locator(".workspace").evaluate(w=>w.scrollWidth<=w.clientWidth+1),name+" at "+width)
    }
  }
  const add = page.locator('[data-add="text"]')
  const art = page.locator(".studio-art")
  await add.dragTo(art, {targetPosition:{x:211,y:91}})
  await page.getByLabel("文字内容").fill("Layer QA")
  await button("托盘弹窗").click()
  await page.evaluate(()=>{window.maskPicks=0})
  await button("图片轮廓").click()
  await page.locator('[data-contour="image"][aria-pressed="true"]').waitFor()
  const useContour=page.getByRole("switch",{name:"将图片用作背景",exact:true})
  // Inspect decoded pixels rather than comparing object URLs. The cache can
  // legitimately assign a new URL on a tab switch or a fresh import.
  const checkPaint=mode=>page.waitForFunction(async mode=>{
    const face=document.querySelector(".studio-art .studio-face")
    if (!face) return false
    const css=getComputedStyle(face)
    const fill=document.querySelector(".studio-art .studio-contour-fill")
    const contour=fill ? getComputedStyle(fill).backgroundImage : "none"
    const sample=async value=>{
      const url=/url\("([^"]+)"\)/.exec(value)?.[1]
      if (!url) return
      const img=new Image()
      img.src=url
      await img.decode()
      const canvas=document.createElement("canvas")
      canvas.width=40
      canvas.height=20
      const ctx=canvas.getContext("2d")
      ctx.drawImage(img,0,0,40,20)
      return [ctx.getImageData(10,10,1,1).data,ctx.getImageData(20,10,1,1).data]
    }
    try {
      const mask=await sample(css.maskImage)
      if (!mask || mask[0][3]<240 || mask[1][3]>10) return false
      if (mode==="empty") return css.backgroundImage==="none" && contour==="none"
      if (mode==="independent") {
        const bg=await sample(css.backgroundImage)
        return contour==="none" && !!bg && bg[0][0]>200 && bg[0][2]<40 && bg[1][3]>240
      }
      const source=await sample(contour)
      return css.backgroundImage==="none" && !!source && source[0][1]>100 &&
        source[0][0]<30 && source[0][3]>240 && source[1][3]<10
    } catch { return false } // A source may be replaced as it finishes decoding.
  },mode)
  if (await useContour.isChecked()) await useContour.press("Space")
  await checkPaint("empty")
  await button("上传背景图片").click()
  await checkPaint("independent")
  await useContour.press("Space")
  await checkPaint("contour")
  await button("应用设计").click()
  await button("已应用").waitFor()
  const layout = await page.evaluate(()=>JSON.parse(window.preferences.card_layouts))
  assert.equal(layout.overview.items.at(-1).text,"Layer QA")
  assert.equal(layout.tray.outline,undefined)
  assert.deepEqual(layout.tray.mask.media,{id:"d".repeat(64),mime:"image/svg+xml"})
  assert.equal(layout.tray.mask.background,true)
  assert.deepEqual(layout.tray.backgroundImage,{id:"e".repeat(64),mime:"image/svg+xml"})
  await page.locator(".studio-toolbar").getByRole("button",{name:"设备总览",exact:true}).click()
  await button("托盘弹窗").click()
  await checkPaint("contour")
  assert(await useContour.isChecked())
  await useContour.press("Space")
  await checkPaint("independent")
  await button("移除背景图片").click()
  await checkPaint("empty")
  await button("撤销").click()
  await checkPaint("independent")
  await button("应用设计").click()
  await button("已应用").waitFor()
  const restoredTray=await page.evaluate(()=>JSON.parse(window.preferences.card_layouts).tray)
  assert.equal(restoredTray.mask.background,false)
  assert.deepEqual(restoredTray.mask.media,layout.tray.mask.media)
  assert.deepEqual(restoredTray.backgroundImage,layout.tray.backgroundImage)
  assert.equal(await page.evaluate(()=>window.maskPicks),2)
  // A document can contain valid bytes yet request an impossible cutout.
  // The transparent corners of this SVG have no opaque matte to remove.
  await button("导出样式").click()
  await page.waitForFunction(()=>window.designFile?.kind==="card-tray")
  await page.evaluate(()=>{
    const file=JSON.parse(window.designFile.json)
    file.data.mask.removeMatte=true
    window.designFile.json=JSON.stringify(file)
  })
  await button("导入样式").click()
  await page.getByText("无法识别纯色底，请使用透明背景图片。",{exact:true}).first().waitFor()
  assert(!await page.getByRole("switch",{name:"移除纯色底",exact:true}).isChecked())
  await checkPaint("independent")
  await page.evaluate(()=>{delete window.designFile})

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
  await openDeviceHover()
  const studio = page.locator(".card-studio")
  await selected(studio,"悬停详情")
  await selected(studio,"指定设备")
  await studio.locator(".studio-owner button").getByText("Test 1",{exact:true}).waitFor()
  const hit = kind => art.locator('[data-layer-kind="'+kind+'"]')
  const layers = ["connection","batteryInfo","lowAlert","updated"]
  const defaultsHover = ["connection","batteryInfo","runtime","historyStats","history"]
  assert.equal(await hit("lowAlert").count(),0)
  for (const kind of defaultsHover) assert.equal(await hit(kind).count(),1)
  const controls = ["hoverTitle","refresh","pin","settings","inspect"]
  for (const kind of controls) assert.equal(await hit(kind).count(),1)
  const axis = n => studio.locator('.studio-axis input[type=number]').nth(n)
  const dims = async () => Promise.all([0,1].map(async i=>Number(await axis(i).inputValue())))
  const initial = await dims()
  assert.deepEqual(initial,[344,348])
  await hit("history").click()
  const axisSwitch = studio.getByRole("switch",{name:"显示标签",exact:true})
  assert(await axisSwitch.isChecked())
  await studio.locator(".studio-label").click()
  assert(!await axisSwitch.isChecked())
  await click(studio,"撤销")
  // Undo can clear the selection when restoring an inherited design.
  await hit("history").click()
  assert(await axisSwitch.isChecked())
  await click(studio,"只保留卡片")
  assert.deepEqual(await dims(),[326,236])
  assert.equal(await art.locator(".studio-control").count(),0)
  for(const kind of defaultsHover) assert.equal(await hit(kind).count(),1)
  await click(studio,"撤销")
  assert.deepEqual(await dims(),initial)
  await click(studio,"重做")
  for(const [i,value] of [448,222].entries()) {
    await axis(i).fill(String(value))
    await axis(i).press("Enter")
  }
  assert.deepEqual(await dims(),[448,222])
  const grip = studio.locator(".studio-resize")
  await grip.scrollIntoViewIfNeeded()
  const start = await grip.boundingBox()
  await page.mouse.move(start.x+9,start.y+9)
  await page.mouse.down()
  await page.mouse.move(start.x-28,start.y-22,{steps:5})
  await page.mouse.up()
  const changed = await dims()
  assert(changed[0]<448 && changed[1]<222,changed)
  await click(studio,"撤销")
  assert.deepEqual(await dims(),[448,222])
  const surface = await art.boundingBox()
  await studio.locator('[data-add=open]').dragTo(art,{targetPosition:{x:surface.width*.68,y:surface.height*.83}})
  await hit("open").waitFor()
  await click(studio.locator(".studio-control-mode"),"文字")
  await studio.getByLabel("自定义标题").fill("My BatteryHub")
  await click(studio,"应用设计")
  await button("已应用").waitFor()
  const popup = await page.evaluate(()=>JSON.parse(window.preferences.card_layouts).byDevice.k1.hover)
  assert.deepEqual([popup.width,popup.height,popup.items.at(-1).kind,popup.items.at(-1).showIcon,popup.items.at(-1).text],
    [448,222,"open",false,"My BatteryHub"])
  assert(popup.items.at(-1).x > 190)
  await openDeviceHover()
  await hit("open").waitFor()
  assert.deepEqual(await dims(),[448,222])
  await hit("open").click()
  await page.keyboard.press("Delete")
  assert.equal(await art.locator(".studio-control").count(),0)
  for (const width of [480,875,1120]) {
    await page.setViewportSize({width,height:width===480?360:758})
    assert(await page.locator(".workspace").evaluate(el=>el.scrollWidth<=el.clientWidth+1),"popup editor at "+width)
  }
  // Replace the complete card. All four fields can be dragged onto a blank
  // surface in any order, and the ordinary card controls apply to each one.
  await click(studio,"清空画布")
  assert.equal(await art.locator(".studio-content").count(),0)
  const box = await art.boundingBox()
  for (const [i,kind] of [...layers].reverse().entries()) {
    await studio.locator('[data-add="'+kind+'"]').dragTo(art,{targetPosition:{
      x:box.width/2, y:box.height*(i+.5)/4,
    }})
    await hit(kind).waitFor()
  }
  const oldY = (await hit("connection").boundingBox()).y
  await hit("connection").dragTo(art,{targetPosition:{x:box.width/2,y:box.height*.8}})
  assert((await hit("connection").boundingBox()).y < oldY - 4)
  await page.keyboard.press("Alt+ArrowLeft")
  await studio.locator(".studio-label").click()
  const face = studio.getByRole("combobox",{name:"字体",exact:true})
  await studio.locator(".studio-fonts .combo-box__trigger").click()
  const common = page.getByRole("option",{name:"Consolas",exact:true})
  await common.waitFor()
  assert(await page.getByRole("option").count()<40,"only mount visible font samples")
  await common.click()
  await face.fill("霞鹜")
  await page.getByRole("option",{name:"霞鹜文楷",exact:true}).click()
  assert.deepEqual(await art.locator('[data-kind="connection"]').evaluate(el=>{
    const style=getComputedStyle(el)
    return [style.fontFamily.replaceAll('"',""),style.fontWeight]
  }),["LXGW WenKai","300"])
  await click(studio,"恢复默认字体")
  assert.equal(await face.inputValue(),"")
  await click(studio,"撤销")
  assert.equal(await face.inputValue(),"霞鹜文楷")
  await click(studio,"撤销")
  assert.equal(await face.inputValue(),"Consolas","undo selection without retaining the partial search")
  await click(studio,"重做")
  assert.equal(await face.inputValue(),"霞鹜文楷")
  await face.fill("Studio Family")
  await face.press("Escape")
  assert.equal(await face.inputValue(),"霞鹜文楷")
  await click(studio,"加粗")
  await click(studio,"左对齐")
  await studio.locator('input[type=color]').fill("#37b78d")
  await hit("lowAlert").click()
  await page.keyboard.press("Delete")
  assert.equal(await hit("lowAlert").count(),0)
  await click(studio,"撤销")
  await hit("lowAlert").waitFor()
  await click(studio,"重做")
  assert.equal(await hit("lowAlert").count(),0)
  await choose(2)
  await hit("runtime").waitFor()
  await click(studio,"清空画布")
  await click(studio,"应用设计")
  await button("已应用").waitFor()
  const result=await page.evaluate(()=>JSON.parse(window.preferences.card_layouts))
  const items=result.byDevice.k1.hover.items
  assert.deepEqual([result.byDevice.k1.hover.width,result.byDevice.k1.hover.height],[448,222])
  assert.deepEqual([result.byDevice.k2.hover.width,result.byDevice.k2.hover.height],initial)
  assert.deepEqual(items.map(l=>l.kind),["updated","batteryInfo","connection"])
  assert(items[0].y < items[1].y && items[1].y < items[2].y)
  assert.deepEqual([items[2].font,items[2].bold,items[2].color,items[2].align,items[2].w,items[2].showLabel],
    ["霞鹜文楷",true,"#37b78d","left",293,false])
  assert.deepEqual(result.byDevice.k2.hover.items,[])
  assert.deepEqual(result.tray,reset.tray)
  assert.deepEqual(result.overview,reset.overview)
  assert.deepEqual(result.byDevice.k0,reset.byDevice.k0)
  await openDeviceHover()
  await selected(studio,"悬停详情")
  await hit("updated").waitFor()
  assert.equal(await art.locator(".studio-detail-label").count(),2)
  assert.equal(await hit("lowAlert").count(),0)
  await hit("connection").click()
  assert.equal(await face.inputValue(),"霞鹜文楷")
  assert.equal(await page.evaluate(()=>window.fontRequests),1)
  await click(studio,"恢复跟随")
  await hit("runtime").waitFor()
  await click(studio,"应用设计")
  await button("使用模板").waitFor()
  assert.equal(await page.evaluate(()=>JSON.parse(window.preferences.card_layouts).byDevice.k1),undefined)
  await checkCardDrafts(page)
  await page.evaluate(()=>window.fire("route","capture"))
  await page.locator('.shell[data-page="capture"]').waitFor()
  assert.equal(await page.evaluate(()=>getComputedStyle(document.documentElement).getPropertyValue("--background").trim()),"#030805")
  await page.evaluate(()=>window.fire("route","overview"))
  await page.locator('html[data-palette="aurora"]').waitFor()
  await page.reload()
  await page.locator(".tile-inner").first().waitFor()
}

async function checkHoverUpdates(page) {
  // Deliver more changes before the first reading resolves, then hold the
  // second one. The first must become visible while still on that icon.
  await page.evaluate(() => {
    window.preferences.pinned=false
    window.resume=undefined
    window.blockNext=true
    window.fire("hover-target",window.hoverKey="k5")
  })
  await page.waitForFunction(()=>!!window.resume)
  await page.evaluate(()=>{
    const resume=window.resume
    window.resume=undefined
    window.blockNext=true
    for(let i=0;i<12;i++) {
      window.fire("changed")
      window.fire("hover-target","k5")
    }
    resume()
  })
  await page.waitForFunction(()=>!!window.resume)
  await page.locator('[data-hover-key="k5"]').waitFor()
  // Hide and reopen on a new icon. An older response and a rejected first
  // request for the new target must not strand an empty or stale window.
  const count=await page.evaluate(()=>{
    window.hide(true)
    window.fire("hover-target",window.hoverKey="k6")
    window.fire("changed")
    window.resume()
    return window.snapshots.length
  })
  await page.locator("[data-hover-key]").waitFor({state:"detached"})
  await page.waitForTimeout(140)
  assert.equal(await page.evaluate(()=>window.snapshots.length),count)
  await page.evaluate(()=>{
    window.rejectNextSnapshot=true
    window.hide(false)
  })
  await page.locator('[data-hover-key="k6"]').waitFor()
  assert.equal(await page.evaluate(()=>window.snapshots.length),count+2)
}

async function checkDecorations(page) {
  await page.reload()
  await page.locator(".tile-inner").first().waitFor()
  await page.evaluate(()=>window.fire("route","settings"))
  await page.getByRole("tab",{name:"卡片设计",exact:true}).click()
  const studio=page.locator(".card-studio"), art=studio.locator(".studio-art")
  const press=name=>studio.getByRole("button",{name,exact:true}).click()
  const add=kind=>studio.locator("[data-add="+kind+"]").click()
  await press("清空画布")
  await page.evaluate(()=>{window.cancelMedia=true})
  await add("image")
  await studio.locator(".studio-art").waitFor()
  assert.equal(await art.locator("[data-kind]").count(),0)
  await page.evaluate(()=>{window.cancelMedia=false})
  assert.equal(await studio.locator("[data-contour]").count(),8)
  assert(await studio.locator(".studio-outline-sample").evaluateAll(nodes=>nodes.every(n=>n.offsetWidth>=20 && n.offsetHeight>=12)))
  assert.equal(await studio.getByRole("button",{name:"圆角矩形"}).count(),0)
  await press("票券")
  const kinds=["image","svg","gif","divider","statusLight","scale","tag","corners"]
  for(const kind of kinds){
    await add(kind)
    const node=art.locator("[data-kind="+kind+"]")
    await node.waitFor()
    if (["image","svg","gif"].includes(kind)) await node.locator("img").evaluate(img=>img.decode())
  }
  await press("导出样式")
  await page.waitForFunction(()=>window.designFile?.kind==="card-overview")
  assert.equal(await page.evaluate(()=>window.designFile.media.length),3)
  await press("清空画布")
  await press("导入样式")
  await art.locator("[data-kind=tag]").waitFor()
  assert.equal(await art.locator("[data-kind=scale] [data-limit]").count(),3)
  assert.equal(await art.locator("[data-kind=statusLight] [data-state]").count(),1)
  await press("应用设计")
  await studio.getByRole("button",{name:"已应用",exact:true}).waitFor()
  const saved=await page.evaluate(()=>window.preferences.card_layouts)
  assert.deepEqual(JSON.parse(saved).overview.items.map(i=>i.kind),kinds)
  assert(!saved.includes("blob:") && !saved.includes("data:"))
  // A new window has an empty image cache and must resolve the saved IDs.
  await page.reload()
  await page.locator(".tile-inner").first().waitFor()
  await page.evaluate(layout=>{window.preferences.card_layouts=layout;window.fire("changed")},saved)
  const tile=page.locator(".studio-tile").first()
  await tile.locator("img").nth(2).waitFor()
  assert.deepEqual(await tile.locator("[data-kind]").evaluateAll(nodes=>nodes.map(n=>n.dataset.kind)),kinds)
  await tile.locator("img").evaluateAll(images=>Promise.all(images.map(img=>img.decode())))
  assert.equal(await page.evaluate(()=>window.assetReads),3)
  assert.equal(await tile.locator("[data-kind=scale] [data-limit]").count(),3)
  await page.evaluate(()=>{window.preferences.low_alerts=false;window.fire("changed")})
  await tile.locator("[data-kind=scale] [data-limit]").first().waitFor({state:"detached"})
  assert.equal(await page.evaluate(()=>window.assetReads),3)
}

async function rendererPage(folder, options) {
  const page = await browser.newPage(options)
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
  return {page, errors, loaded}
}

async function checkFullAlert() {
  const {page,errors}=await rendererPage(outDir,{viewport:{width:376,height:180}})
  await page.addInitScript(()=>{
    window.alertMotion="off"
    window.alertFixture={stage:"full",title:"已充满",preview:"示例",name:"Keychron Q10 Max",percent:100}
  })
  await page.goto("http://127.0.0.1/index.html#battery-alert")
  await page.locator('.ba-desktop[data-visible=true]').waitFor()
  for(const wide of [false,true]) for(const width of [376,268]){
    if(wide) await page.evaluate(()=>document.documentElement.style.setProperty("--font-sans", "Verdana, DejaVu Sans, sans-serif"))
    await page.locator(".ba-desktop").evaluate((el,width)=>{el.style.width=width+"px"},width)
    await page.locator(".ba-copy strong").hover()
    assert.equal(await page.locator(".ba-body [title]").count(),0)
    assert.equal(await page.locator(".ba-body").evaluate(el=>getComputedStyle(el).backgroundColor),"rgba(0, 0, 0, 0)")
    const ring=await page.locator(".ba-gauge").boundingBox()
    const text=await page.locator(".ba-gauge > span").boundingBox()
    assert.ok(text.width<=ring.width-11 && Math.abs(text.x+text.width/2-ring.x-ring.width/2)<1,`full reading leaves a margin (card ${width}, ring ${ring.width}, text ${text.width}, wide ${wide})`)
  }
  await page.locator(".ba-body").click()
  await page.waitForFunction(()=>window.alertSignals.includes("close"))
  assert.deepEqual(errors,[])
  await page.close()
}

async function checkIslandHost(){
  const {page,errors}=await rendererPage(outDir,{viewport:{width:330,height:94}})
  await page.goto("http://127.0.0.1/index.html#island")
  await page.waitForFunction(()=>window.islandInputs?.some(i=>i.action==="ready"))
  const frame=await page.evaluate(()=>window.__TAURI_INTERNALS__.invoke("island_model",{stage:"expanded"}))
  async function send(ticket,frame){
    await page.evaluate(p=>window.fire("island-frame",p),{ticket,frame,exit:true})
    if(frame) await page.waitForFunction(t=>window.islandInputs.some(i=>i.ticket===t && i.action==="painted"),ticket)
  }
  await send(1,frame)
  await page.locator(".island-slot.button").click()
  assert.ok(await page.evaluate(()=>window.islandInputs.some(i=>i.action==="device"&&i.key==="k1")))
  const icons=["mouse","keyboard","headset","gamepad","microphone","phone","speaker","tablet","battery","laptop"]
  let geometryTicket=100
  async function checkCenters(count){
    const centers=await page.locator(".orb .island-glyph").evaluateAll(glyphs=>glyphs.map(g=>{
      const b=g.getBBox(), ring=g.closest(".orb").querySelector(".orbit").getBoundingClientRect()
      const p=new DOMPoint(b.x+b.width/2,b.y+b.height/2).matrixTransform(g.getScreenCTM())
      return Math.hypot(p.x-ring.left-ring.width/2,p.y-ring.top-ring.height/2)
    }))
    assert.equal(centers.length,count)
    assert.ok(centers.every(delta=>delta<.08),"Glyph bounds must stay centred in each ring: "+centers.join(","))
  }
  for(const scale of [1,1.25,1.5,1.75,2]){
    await page.setViewportSize({width:356*scale,height:Math.round(150*scale)})
    for(const offset of [0,5]){
      const rows=icons.slice(offset,offset+5).map(icon=>({...frame.hero,key:icon,icon,name:icon}))
      await send(++geometryTicket,{...frame,stage:"expanded",motion:"off",total:10,pages:2,page:offset/5,rows})
      await checkCenters(5)
    }
    for(const [stage,edge,w,h] of [["event","top",286,66],["compact","bottom",122,36],["compact","right",54,84]]){
      await page.setViewportSize({width:Math.round(w*scale),height:Math.round(h*scale)})
      await send(++geometryTicket,{...frame,stage,edge,motion:"off",tab:false,hero:{...frame.hero,icon:"laptop",charging:true}})
      await checkCenters(1)
    }
  }
  await page.setViewportSize({width:122,height:36})
  await send(2,null)
  await send(3,{...frame,motion:"off",stage:"compact",tab:true})
  await page.locator(".island-face").click()
  assert.equal(await page.locator("canvas[data-particles]").count(),0)
  await page.setViewportSize({width:286,height:66})
  await send(4,{...frame,stage:"event",motion:"reduced",hero:{...frame.hero,gauge:null,value:"",live:false,subtitle:"休眠"}})
  await page.getByText("休眠").waitFor()
  assert.equal(await page.locator(".orbit,.island-value,canvas[data-particles]").count(),0)
  await send(5,null)
  await page.waitForFunction(()=>window.islandInputs.some(i=>i.ticket===5&&i.action==="hidden"))
  // Match the HWND protocol: commit the larger frame while the viewport
  // is still just a handle, and only resize after the acknowledgement.
  const handle={...frame,stage:"compact",edge:"top",tab:true,notch:false,width:78,height:6,motion:"full"}
  const panel={...frame,tab:true,notch:false,motion:"full"}
  const particles=page.locator("canvas[data-particles=island]")
  await page.setViewportSize({width:78,height:6})
  await send(6,handle)
  await particles.waitFor({state:"attached"})
  await particles.waitFor({state:"detached"})
  assert.equal(await page.locator(".island-face").getAttribute("aria-label"),"Expand")
  const face=page.locator(".island-face")
  async function checkHandle(color){
    assert.equal(await face.evaluate(el=>getComputedStyle(el).backgroundColor),"rgba(0, 0, 0, 0)")
    const outline=await face.locator(".island-notch path").evaluate(path=>[
      getComputedStyle(path).fill,...[[10,5],[10,95],[50,95],[90,95],[90,5]].map(([x,y])=>path.isPointInFill(new DOMPoint(x,y)))
    ])
    assert.deepEqual(outline,[color,true,false,true,false,true])
  }
  await checkHandle("rgb(0, 0, 0)")
  await send(7,{...handle,notch:true,light:true,hero:{...frame.hero,severity:"Emergency"}})
  await checkHandle("rgb(255, 255, 255)")
  await face.click()
  assert.ok(await page.evaluate(()=>window.islandInputs.some(i=>i.ticket===7&&i.action==="toggle")))
  await send(8,panel)
  await page.setViewportSize({width:frame.width,height:frame.height})
  await particles.waitFor({state:"attached"})
  assert.ok(await particles.evaluate((c,w)=>c.width>=w,frame.width))
  await particles.waitFor({state:"detached"})
  assert.equal(await page.locator(".island-glass").getAttribute("data-notch"),"false")
  assert.equal(await page.locator(".island-notch").count(),0)
  await page.evaluate(frame=>window.fire("island-frame",{ticket:9,frame}),handle)
  await particles.waitFor({state:"attached"})
  assert.equal(await page.locator(".island-glass").getAttribute("data-stage"),"expanded")
  await send(10,panel)
  await particles.waitFor({state:"detached"})
  assert.equal(await page.locator(".island-glass").getAttribute("data-stage"),"expanded")
  assert.equal(await page.evaluate(()=>window.islandInputs.some(i=>i.ticket===9&&i.action==="painted")),false)
  await send(11,handle)
  await page.setViewportSize({width:78,height:6})
  await particles.waitFor({state:"detached"})
  assert.equal(await page.locator(".island-glass").getAttribute("data-tab"),"true")
  await page.emulateMedia({reducedMotion:"reduce"})
  await send(12,{...panel,motion:"auto"})
  assert.equal(await particles.count(),0)
  await page.emulateMedia({reducedMotion:"no-preference"})
  await page.setViewportSize({width:356,height:150})
  const devices=icons.slice(0,5).map(icon=>({...frame.hero,key:icon,icon,name:icon}))
  const paged={...panel,total:10,pages:2,page:0,rows:devices,motion:"off",
    labels:{...panel.labels,next:"Next",previous:"Previous"}}
  await send(13,paged)
  const header=page.locator(".island-toolbar strong")
  await page.locator(".island-slot").nth(1).hover()
  assert.equal(await header.innerText(),"keyboard")
  // Swapping out a hovered row can remove it without a pointerleave.
  await send(14,{...paged,stage:"event",rows:[],width:286,height:66})
  await page.mouse.move(5,5)
  await send(15,paged)
  assert.equal(await header.innerText(),"BatteryHub")
  await page.getByRole("button",{name:"Next",exact:true}).click()
  await send(16,{...paged,page:1})
  assert.ok(await page.getByRole("button",{name:"Next",exact:true}).isDisabled())
  for(const name of ["Previous","Overview","Settings","Collapse"]){
    await page.getByRole("button",{name,exact:true}).click()
  }
  const actions=await page.evaluate(()=>window.islandInputs.filter(i=>i.ticket===15||i.ticket===16).map(i=>i.action))
  for(const action of ["next","previous","overview","settings","toggle"]) assert.ok(actions.includes(action),action)
  // A monitor change must supersede an exit in progress. A late completion
  // must not restore the previous monitor's horizontal tab.
  await page.evaluate(h=>{
    window.fire("island-frame",{ticket:17,frame:h})
    window.fire("island-frame",{ticket:18,frame:{...h,edge:"right",width:6,height:64},reposition:true})
  },handle)
  await page.waitForFunction(()=>window.islandInputs.some(i=>i.ticket===18&&i.action==="painted"))
  await page.setViewportSize({width:6,height:64})
  await page.waitForTimeout(850)
  assert.equal(await page.locator(".island-glass").getAttribute("data-edge"),"right")
  assert.equal(await page.evaluate(()=>window.islandInputs.some(i=>i.ticket===17&&i.action==="painted")),false)
  assert.equal(await particles.count(),0)
  assert.equal(await page.evaluate(()=>window.snapshots.length),0)
  assert.deepEqual(errors,[])
  await page.close()
}

async function checkAlertMotion() {
  for (const [preference, action, signal] of [["full",".ba-body","open"],["full",".ba-x","close"],["off",".ba-body","open"]]) {
    const {page, errors} = await rendererPage(outDir, {viewport:{width:376,height:180}})
    await page.addInitScript(value => {
      window.alertMotion = value
      window.animatedAlert = []
      const animate = Element.prototype.animate
      Element.prototype.animate = function(...args) {
        for (const token of this.classList) window.animatedAlert.push(token)
        return animate.apply(this,args)
      }
    },preference)
    await page.goto("http://127.0.0.1/index.html#battery-alert")
    await page.locator('.ba-desktop[data-visible=true]').waitFor()
    await page.locator(action).click()
    await page.waitForFunction(s=>window.alertSignals?.includes(s),signal)
    assert.deepEqual(await page.evaluate(()=>window.alertSignals),["show",signal])
    const played = await page.evaluate(()=>window.animatedAlert)
    for (const token of ["ba-gauge", "ba-copy", action.slice(1)])
      assert.equal(played.includes(token), preference === "full", token + " obeys the alert motion policy")
    assert.deepEqual(errors,[])
    await page.close()
  }
}

// A skipped query retains the prior gauge for display only. The raw sample
// still has its original clock and reports lastKnown to non-display readers.
const retainedGauge = {percent:74,level:"",charging:false,full:false,hardwareLow:false}
const currentGauge = {
  ...retainedGauge, connected:true, live:true, asleep:false, holding:false, pendingReading:false,
  readingReason:"reported", readingState:"current", lastReadingAt:1700000000, readingAgeSeconds:0,
  cachedAt:undefined, retainedDisplay:undefined,
}
const skippedGauge = {
  ...currentGauge, live:false, readingReason:"deferred", readingState:"lastKnown",
  cachedAt:currentGauge.lastReadingAt, readingAgeSeconds:480, retainedDisplay:retainedGauge,
}

async function checkWindowReveal() {
  const {page,errors}=await rendererPage(outDir,{viewport:{width:1000,height:640},reducedMotion:"no-preference"})
  await page.addInitScript(()=>{
    window.particlePhases=[]
    window.framesSeen=[]
    const sample=()=>{
      const el=document.querySelector(".shell")
      if(el) {
        const layer=document.querySelector('canvas[data-particles="window"]')
        if(layer?.width>1 && layer.height>1) {
          const phase=el.dataset.departing==="true"?"exit":"enter"
          if(window.particlePhases.at(-1)!==phase) window.particlePhases.push(phase)
        }
        const gate=getComputedStyle(document.body).opacity==="0"
        const state=gate?"blank":getComputedStyle(el).maskImage!=="none"?"assembling":"complete"
        if(window.framesSeen.at(-1)!==state) window.framesSeen.push(state)
      }
      requestAnimationFrame(sample)
    }
    requestAnimationFrame(sample)
  })
  await page.goto("http://127.0.0.1/index.html")
  await page.waitForFunction(()=>window.framesSeen.at(-1)==="complete")
  assert.deepEqual(await page.evaluate(()=>window.framesSeen.filter(s=>s!=="blank")),["assembling","complete"])
  await page.waitForFunction(()=>window.surfacePaints?.length===1)
  assert.deepEqual(await page.evaluate(()=>window.surfacePaints),[["1","none"]])
  await page.evaluate(()=>window.dispatchEvent(new CustomEvent("bh-window-exit",{detail:{ticket:85}})))
  await page.waitForFunction(()=>window.exitTickets?.includes(85))
  assert.equal(await page.evaluate(()=>getComputedStyle(document.body).opacity),"0")
  await page.evaluate(()=>{
    window.hide(true)
    window.framesSeen=[]
    const invoke=window.__TAURI_INTERNALS__.invoke
    window.__TAURI_INTERNALS__.invoke=async(cmd,args)=>{
      if(cmd==="snapshot") await new Promise(done=>setTimeout(done,160))
      return invoke(cmd,args)
    }
  })
  await page.waitForFunction(()=>document.documentElement.hasAttribute("data-hidden"))
  await page.evaluate(()=>{window.hide(false); window.dispatchEvent(new Event("bh-window-enter"))})
  await page.waitForFunction(()=>window.framesSeen.includes("assembling"))
  await page.evaluate(()=>window.dispatchEvent(new Event("bh-window-enter")))
  await page.waitForFunction(()=>window.framesSeen.at(-1)==="complete")
  assert.deepEqual(await page.evaluate(()=>window.framesSeen),["blank","assembling","complete"])
  await page.waitForFunction(()=>window.surfacePaints?.length===2)
  assert.deepEqual(await page.evaluate(()=>window.surfacePaints),[["1","none"],["1","none"]])
  assert.deepEqual(await page.evaluate(()=>window.particlePhases),["enter","exit","enter"])
  assert.equal(await page.locator("canvas[data-particles]").count(),0)
  assert.deepEqual(errors,[])
  await page.close()
}

async function checkControlMotion() {
  const {page, errors} = await rendererPage(outDir, {viewport:{width:1120,height:758}, reducedMotion:"no-preference"})
  await page.goto("http://127.0.0.1/index.html")
  await page.waitForFunction(()=>window.ready)
  // Capture actual WAAPI starts on the control itself, even if a short press
  // finishes between Playwright calls. CSS transitions and icons don't count.
  await page.evaluate(()=>{
    window.animatedControls = new Set()
    const animate = Element.prototype.animate
    Element.prototype.animate = function(...args) {
      const animation = animate.apply(this,args)
      if (animation.effect.getComputedTiming().activeDuration > 0)
        for (const name of this.classList) window.animatedControls.add(name)
      if (this === window.probe?.target && animation.effect.getComputedTiming().activeDuration > 0) {
        const frames = animation.effect.getKeyframes()
        if (["opacity","scale","transform"].some(key=>new Set(frames.map(frame=>frame[key])).size > 1))
          window.probe.started = true
      }
      return animation
    }
  })
  const click = async (control, expected=true) => {
    await control.hover()
    await control.evaluate(target=>{ window.probe = {target,started:false} })
    await control.click()
    if (expected) {
      // A controlled selection can wait for the next settings snapshot.
      await page.waitForFunction(()=>window.probe.started).catch(cause=>{
        throw new Error("Missing direct animation on " + control,{cause})
      })
      return
    }
    // Allow the next render and Motion's scheduled frame to run.
    const started = await page.evaluate(()=>new Promise(resolve=>
      requestAnimationFrame(()=>requestAnimationFrame(()=>resolve(window.probe.started)))))
    assert.equal(started, false, "Unexpected direct animation on " + control)
  }
  const nav = name => page.locator(".sidebar nav").getByRole("button",{name,exact:true})
  const mode = value => page.locator('html[data-motion="'+value+'"]').waitFor()
  const set = patch => page.evaluate(patch=>{ Object.assign(window.preferences,patch); window.fire("changed") },patch)
  const capture = async (name, element) => {
    if (!process.env.RENDERER_SCREENSHOTS) return
    await element.screenshot({path:resolve(outDir,"motion-"+name+".png"), animations:"disabled"})
  }
  await mode("full")
  await capture("overview",page.locator(".shell"))
  const author = nav("关于作者")
  const hint = page.getByRole("tooltip").filter({hasText:"关于作者"})
  await author.hover()
  await page.waitForTimeout(750) // Beyond the 550 ms menu hint delay.
  assert.equal(await hint.count(), 0, "A visible menu label must not be repeated")
  const expanded = page.viewportSize()
  await page.mouse.move(0,0)
  await page.setViewportSize({...expanded,width:980})
  await author.hover()
  await hint.waitFor()
  await page.setViewportSize(expanded)
  await hint.waitFor({state:"detached"})
  await click(page.locator(".states button").nth(1))
  assert.ok(await page.evaluate(()=>window.animatedControls.has("motion-ink") ||
    window.animatedControls.has("motion-wave")), "Button ink is animated")
  await page.locator('.states button[aria-pressed=true]').filter({hasText:"已连接"}).waitFor()
  const device = page.locator('[data-device-key=k1].tile-inner')
  await page.mouse.move(0,0)
  await page.waitForFunction(()=>getComputedStyle(document.querySelector("[data-device-key=k1] .open-detail")).translate==="none")
  const geometry = await device.evaluate(el => {
    const icon = el.querySelector(".device-symbol svg").getBoundingClientRect()
    const end = el.querySelector(".open-detail").getBoundingClientRect()
    return [icon.width, end.width, Math.round(el.getBoundingClientRect().right - end.right)]
  })
  assert.deepEqual(geometry, [26, 16, 22], "Motion controls preserve artwork and trailing chevron")
  await device.hover()
  await device.locator(".motion-light").waitFor()
  await page.waitForFunction(()=>getComputedStyle(document.querySelector("[data-device-key=k1] .open-detail")).translate==="3px")
  await click(device)
  await page.locator(".device-dialog").waitFor()
  await capture("dialog",page.locator(".device-dialog"))
  assert.ok(await page.evaluate(()=>window.animatedControls.has("device-dialog")), "Motion on the opening dialog")
  await page.keyboard.press("Escape")
  await page.locator(".device-dialog").waitFor({state:"detached"})
  await page.evaluate(()=>window.animatedControls.clear())
  await click(nav("灵动岛"))
  const sleep = page.locator(".island-alert-events .game-inline").filter({hasText:"休眠或唤醒"})
  await sleep.waitFor()
  assert.equal(await page.evaluate(()=>window.animatedControls.has("personal-panel")),true,"The page's actual panels move into place")
  assert.equal(await page.locator(".page-body").evaluate(el=>getComputedStyle(el).maskImage),"none")
  assert.equal(await page.locator("canvas[data-particles=route]").count(),0)
  await click(sleep.locator(".switch__control"))
  await page.waitForFunction(()=>window.preferences.island?.on_sleep===false)
  assert.equal(await sleep.getByRole("switch").isChecked(),false)
  await capture("switches",page.locator(".island-alert-events"))
  await sleep.getByRole("switch").press("Space")
  await page.waitForFunction(()=>window.preferences.island?.on_sleep===true)
  await click(nav("设置"))
  const theme = page.getByRole("tab",{name:"主题",exact:true})
  await click(theme)
  assert.equal(await theme.getAttribute("aria-selected"),"true")
  const choice = name => page.getByRole("group",{name:"界面动效",exact:true}).getByRole("button",{name,exact:true})
  await click(choice("完整"))
  await page.getByRole("button",{name:"完整",exact:true,pressed:true}).waitFor()
  await capture("theme",page.locator(".workspace"))
  await click(page.getByRole("button",{name:"模拟电量变化",exact:true}))
  await page.waitForFunction(()=>document.querySelector(".motion-example output")?.textContent==="43%")
  await page.emulateMedia({reducedMotion:"reduce"})
  await click(page.locator('.theme-swatches [data-palette-id="pearl"] .radio__content'))
  await page.locator('html[data-motion="full"][data-palette="pearl"]').waitFor()
  assert.equal(await page.getByRole("radio",{name:"珍珠",exact:true}).isChecked(),true)
  await choice("不开启").click()
  await mode("off")
  assert.equal(await page.locator(".theme-swatches .radio__content").evaluateAll(nodes =>
    nodes.some(el=>el.style.scale || el.style.translate || el.style.opacity)),false)
  await click(nav("设备总览"),false)
  await page.locator(".tile-inner").first().waitFor()
  await set({motion:"auto"})
  await mode("reduced")
  await click(nav("设置"),false)
  await theme.waitFor()
  await set({motion:"full"})
  await mode("full")
  await page.evaluate(()=>window.hide(true))
  await page.locator("html[data-motion=off][data-hidden]").waitFor()
  // A parked window must not accept pointer clicks on transparent controls.
  // Exercise an already queued keyboard activation while motion is suspended.
  assert.equal(await theme.evaluate(el=>getComputedStyle(el).pointerEvents),"none")
  await theme.evaluate(target=>{ window.probe={target,started:false} })
  await theme.press("Enter")
  assert.equal(await theme.getAttribute("aria-selected"),"true")
  assert.equal(await page.evaluate(()=>window.probe.started),false)
  await page.evaluate(()=>window.hide(false))
  await page.locator("html[data-motion=full]:not([data-hidden])").waitFor()
  await click(nav("设备总览"))
  await set({game_mode:"on"})
  await page.locator("html[data-motion=reduced][data-gaming]").waitFor()
  await click(nav("设置"),false)
  await theme.waitFor()
  await page.evaluate(d=>window.setDeviceState(1,d),currentGauge)
  await set({game_mode:"off"})
  await page.locator("html[data-motion=full]:not([data-gaming])").waitFor()
  await click(nav("设备总览"))
  await page.locator('.shell[data-page="overview"] .tile-inner').first().waitFor()
  assert.equal(await nav("设备总览").getAttribute("aria-current"),"page")
  await device.locator('.runtime-reading strong[aria-label="74%"]').waitFor()
  const normal = await device.locator(".state").innerText()
  // A change to the title confirms the deferred snapshot has rendered even
  // though the state, gauge and reading should all have stayed the same.
  await page.evaluate(d=>{
    window.animatedControls.clear()
    window.setDeviceState(1,{...d,title:"Skipped 1"})
  },skippedGauge)
  await device.getByText("Skipped 1",{exact:true}).waitFor()
  assert.equal(await device.locator(".state").innerText(),normal)
  assert.doesNotMatch(await device.innerText(),/上次电量|休眠|分钟前/)
  assert.equal(await device.locator(".runtime-reading strong").textContent(),"74%")
  assert.equal(await device.locator(".charge-track > span").evaluate(el=>el.style.width),"74%")
  assert.equal(await device.locator(".charge-delta").textContent(),"")
  const restarted = await page.evaluate(async ()=>{
    await new Promise(resolve=>requestAnimationFrame(()=>requestAnimationFrame(resolve)))
    return [...window.animatedControls].filter(name=>
      name==="state" || name==="device-symbol" || name.startsWith("charge-"))
  })
  assert.deepEqual(restarted,[])
  await page.evaluate(d=>window.setDeviceState(1,{...d,title:"Test 1",percent:24,charging:true}),currentGauge)
  await page.waitForFunction(()=>document.querySelector("[data-device-key=k1] .charge-delta")?.textContent)
  await page.waitForFunction(()=>["charge-point","charge-aura","charge-sweep","charge-flow"].every(name=>window.animatedControls.has(name)))
  await page.evaluate(()=>window.hide(true))
  await mode("off")
  assert.equal(await device.locator(".charge-delta").textContent(),"")
  assert.equal(await device.locator(".charge-flow").evaluate(el=>el.getAnimations().length),0)
  assert.equal(await page.locator(".motion-ink, .motion-light").count(),0)
  assert.equal(await device.locator(".charge-track > span").evaluate(el=>el.style.width),"24%")
  await page.evaluate(()=>window.setDeviceState(1,{percent:19,charging:false}))
  await page.evaluate(()=>window.hide(false))
  await mode("full")
  await page.waitForFunction(()=>document.querySelector("[data-device-key=k1] .charge-track > span")?.style.width === "19%")
  assert.equal(await device.locator(".charge-delta").textContent(),"")
  const backgroundChanges = await page.evaluate(async () => {
    const bar = document.querySelector("[data-device-key=k17] .charge-track > span")
    if (bar.getBoundingClientRect().top < innerHeight) throw new Error("Expected an off-screen device")
    const widths = new Set()
    const mutations = new MutationObserver(() => widths.add(bar.style.width))
    mutations.observe(bar, {attributes:true, attributeFilter:["style"]})
    window.setDeviceState(17,{percent:42})
    await new Promise(resolve => setTimeout(resolve,750))
    mutations.disconnect()
    return [...widths]
  })
  assert.deepEqual(backgroundChanges, ["42%"], "Off-screen readings update without tweening")
  await page.evaluate(() => {
    const api = window.__TAURI_INTERNALS__
    const invoke = api.invoke
    api.invoke = async function (cmd, args, ...rest) {
      if (cmd === "profiles" && args?.action === "ruleIndex") return [{
        id:"controls", product:"controls", engine:"Windows", name:"Controllers",
        hardwareModels:["2DC8:2072 8BitDo Ultimate 3 Controller for Xbox"],
      }]
      return invoke.call(this, cmd, args, ...rest)
    }
  })
  await click(nav("设备库"))
  await page.locator(".library-row").first().waitFor()
  assert.ok(await page.evaluate(()=>window.animatedControls.has("library-row")), "Motion on library entries")
  assert.deepEqual(errors,[])
  await page.close()
}

async function measure(folder, alert, check, previewScale=0) {
  const {page, errors, loaded} = await rendererPage(folder, previewScale
    ? {viewport:{width:344,height:422},deviceScaleFactor:previewScale}
    : {viewport:{width:1120,height:758}, reducedMotion:"reduce"})
  if (previewScale) {
    await page.goto("http://127.0.0.1/index.html#quick")
    await page.waitForFunction(()=>window.quickQueried)
    assert.equal(await page.evaluate(()=>window.snapshots.length),0)
    await page.evaluate(()=>{
      window.hide(true)
      window.hoverKey="k2"
      window.quickBox={ticket:1,width:1400,height:1500}
      window.fire("quick-change")
    })
    await page.waitForFunction(()=>window.readyQuick?.ticket===1)
    assert.equal(await page.locator(".quick-panel[inert] .peek").count(),18)
    assert.equal(await page.locator("footer, header button, [data-tauri-drag-region]").count(),0)
    assert.match(await page.locator(".peek").first().innerText(),/上次电量/)
    assert.deepEqual(await page.evaluate(()=>window.readyQuick),{ticket:1,width:344,height:1170})
    await page.evaluate(()=>{
      window.hide(false)
      window.preferences.quick_view={scale:125,show_offline:false}
      window.preferences.card_layouts=JSON.stringify({version:1,byDevice:{k1:{tray:{height:86,items:[
        {kind:"text",x:10,y:10,w:100,h:20,text:"Quick custom"}
      ]}}}})
      window.setDeviceState(2,{live:false,connected:false})
    })
    await page.locator('.quick-panel .studio-tile[data-device-key="k1"]').getByText("Quick custom").waitFor()
    assert.equal(await page.locator(".quick-panel .peek").count(),16)
    await page.waitForFunction(()=>window.readyQuick?.width===430)
    await page.evaluate(()=>{window.quickBox=null;window.fire("quick-change")})
    await page.locator(".quick-panel").waitFor({state:"detached"})
    assert(await page.evaluate(()=>window.actions.length===0 && window.snapshots.every(s=>s.page==="quick")))
    await page.goto("about:blank")
    loaded.clear()
    const hoverViewport = (width,height) => page.setViewportSize({width:width+16,height:height+16})
    await hoverViewport(344,422)
    await page.goto("http://127.0.0.1/index.html#hover")
    const preview=page.locator(".panel")
    await preview.waitFor()
    assert.equal(await page.locator(".shell").count(),0)
    assert.equal(await page.locator(".peek").count(),18)
    const pending=page.locator(".peek").first()
    assert.match(await pending.innerText(), /上次电量/)
    assert.match(await pending.innerText(), /设备未响应.*8\s*分钟前/)
    assert.equal(await pending.locator(".gauge").count(),0)
    await page.evaluate(d=>window.setDeviceState(0,d),currentGauge)
    const ring = pending.locator('.gauge[aria-label="74%"] .gauge-fill')
    await ring.waitFor()
    const label = await pending.locator(".runtime-line").innerText()
    await page.evaluate(d=>window.setDeviceState(0,{...d,title:"Skipped 0"}),skippedGauge)
    await pending.getByText("Skipped 0",{exact:true}).waitFor()
    assert.equal(await pending.locator(".runtime-line").innerText(),label)
    assert.equal(await ring.getAttribute("stroke-dasharray"),"74 100")
    assert.doesNotMatch(await pending.innerText(),/上次电量|休眠|分钟前/)
    await page.evaluate(()=>window.setDeviceState(0,{
      retainedDisplay:undefined,title:"Test 0",percent:83,charging:true,hardwareLow:true,lastReadingAt:undefined,
    }))
    await pending.getByText(/已连接.*8\s*分钟前/).waitFor()
    assert.match(await pending.innerText(), /上次电量/)
    assert.doesNotMatch(await pending.innerText(), /推迟查询|休眠|充电中/)
    assert.equal(await pending.locator(".gauge").count(),0)
    await page.evaluate(()=>window.setDeviceState(0,{asleep:true}))
    await pending.getByText(/休眠/).waitFor()
    // A responsive receiver can report radio silence while the monitor
    // still has a dated gauge. Only a confirmed sleep gets the moon.
    await page.evaluate(()=>window.setDeviceState(0,{
      readingReason:"radioSilent",connected:true,asleep:false,holding:true,
      charging:false,hardwareLow:false,pendingReading:false,percent:20,
    }))
    await pending.getByText(/休眠/).waitFor({state:"hidden"})
    assert.doesNotMatch(await pending.innerText(), /等待设备连接/)
    await page.evaluate(()=>window.setDeviceState(0,{asleep:true}))
    await pending.getByText(/休眠/).waitFor()
    assert.doesNotMatch(await pending.innerText(), /等待设备连接/)
    await page.evaluate(()=>window.setDeviceState(0,{holding:false}))
    await pending.getByText("上次电量",{exact:true}).waitFor()
    await pending.getByText(/休眠.*8\s*分钟前/).waitFor()
    assert.match(await pending.innerText(), /20%/)
    assert.doesNotMatch(await pending.innerText(), /等待设备连接/)
    await page.evaluate(()=>window.setDeviceState(0,{connected:false,asleep:false}))
    await pending.getByText(/等待设备连接/).waitFor()
    assert.match(await pending.innerText(), /等待设备连接.*8\s*分钟前/)
    assert.doesNotMatch(await pending.innerText(), /设备未响应|休眠/)
    assert.equal(await pending.locator(".gauge").count(),0)
    await page.evaluate(()=>window.setDeviceState(0,{percent:-1,readingState:"unknown",cachedAt:null,readingAgeSeconds:null}))
    await pending.getByText(/上次电量/).waitFor({state:"hidden"})
    assert.match(await pending.innerText(), /等待设备连接/)
    assert.doesNotMatch(await pending.innerText(), /未连接|休眠|分钟前|%/)
    assert.equal(await pending.locator(".gauge").count(),0)
    await page.evaluate(()=>window.setDeviceState(0,{readingReason:"disconnected",readingState:"disconnected"}))
    await pending.getByText(/未连接/).waitFor()
    await page.evaluate(()=>window.setDeviceState(0,{readingReason:"noResponse",connected:true,pendingReading:true,
      readingState:"lastKnown",cachedAt:1700000000,readingAgeSeconds:480,percent:83}))
    await pending.getByText(/设备未响应/).waitFor()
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
    await page.keyboard.press("Control+F5")
    await page.keyboard.press("Shift+F5")
    await page.keyboard.down("F5")
    await page.keyboard.down("F5")
    await page.keyboard.down("F5")
    await page.keyboard.up("F5")
    assert.deepEqual(await page.evaluate(()=>window.actions.slice(5).map(a=>a.name)),["refresh"])
    await page.evaluate(() => {
      window.preferences.card_layouts = JSON.stringify({version:1, byDevice:{k1:{tray:{height:86,items:[
        {kind:"text",x:10,y:10,w:100,h:20,text:"Only 1"}
      ]}}}})
      window.fire("changed")
    })
    const customized = page.locator('.studio-tile[data-device-key="k1"]')
    await customized.getByText("Only 1").waitFor()
    const caption = page.locator(".panel > header > strong")
    await caption.waitFor()
    for (const locked of [true,false]) {
      await page.evaluate(v=>{window.preferences.hover_locked=v;window.fire("changed")},locked)
      await page.waitForFunction(v=>document.querySelector(".panel > header > strong")?.hasAttribute("data-tauri-drag-region")===!v,locked)
      assert.equal(await caption.evaluate(el=>getComputedStyle(el).getPropertyValue("app-region")==="drag"),!locked)
    }
    assert.equal((await customized.boundingBox()).height,86)
    assert.equal(await page.locator(".peek").count(),17)
    assert.equal(await page.locator(".studio-tile").count(),1)
    await page.evaluate(() => {
      window.devicePrefs.k1.display_location = "taskbar"
      window.fire("hover-target",window.hoverKey = "k1")
    })
    await page.locator('[data-hover-key="k1"]').waitFor()
    assert.equal((await customized.boundingBox()).height,86+168+112)
    assert.equal(await customized.locator(".studio-detail").count(),2)
    await customized.getByText("Only 1").waitFor()
    assert.equal(await page.locator(".peek").count(),0)
    assert.equal(await customized.count(),1)
    await page.getByRole("button",{name:"查看设备详情"}).click()
    assert.deepEqual(await page.evaluate(()=>window.actions.at(-1)),{name:"inspect",data:{key:"k1"}})
    await page.evaluate(() => {
      window.blockNext=true
      window.fire("changed")
    })
    await page.waitForFunction(() => !!window.resume)
    await page.evaluate(() => {
      window.fire("hover-target",window.hoverKey = "k0")
      window.fire("hover-target",window.hoverKey = "k2")
      window.resume()
    })
    const focused=page.locator('[data-hover-key="k2"]')
    await focused.waitFor()
    assert.equal(await page.locator(".peek").count(),0)
    assert.equal(await customized.count(),0)
    await hoverViewport(344,348)
    assert.equal((await focused.boundingBox()).height,348)
    assert.equal(await focused.locator(".studio-detail").count(),2)
    assert.equal(await focused.locator('[data-kind="lowAlert"]').count(),0)
    await focused.getByText("电量走势").waitFor()
    await page.evaluate(()=>{window.sampleTime=1798704400; window.setDeviceState(2,{historyAt:1798704400})})
    const labels = focused.locator(".studio-times time")
    await labels.first().waitFor()
    assert.equal(await labels.count(),3)
    assert.equal(await labels.evaluateAll(t=>Date.parse(t[2].dateTime)-Date.parse(t[0].dateTime)),86400000)
    assert(await labels.evaluateAll(t=>t.every(el=>el.scrollWidth<=el.clientWidth)))
    assert.equal(await page.locator(".panel.studio-popup").count(),1)
    assert.match(await preview.evaluate(p=>getComputedStyle(p).filter), /drop-shadow/)
    if(process.env.RENDERER_SCREENSHOTS)
      await page.screenshot({path:resolve(outDir,"detail-shadow-"+previewScale+".png"),omitBackground:true,animations:"disabled"})
    await page.evaluate(() => {
      Object.assign(window.preferences,{dark:true,theme_dark:"new-year-2027"})
      window.setDeviceState(2, {forecast:{reason:"samples", cycles:1, guidance:{
        state:"cycles", cycleState:"cycles", cyclesRequired:3,
      }}})
    })
    const progress = focused.locator(".studio-estimate-hint")
    await progress.waitFor()
    assert.match(await progress.innerText(), /有效周期 1 \/ 3/)
    assert(await progress.evaluate(el=>el.scrollWidth<=el.clientWidth))
    const captionArt = await focused.locator(".studio-control").evaluateAll(nodes =>
      nodes.filter(el=>el.querySelector(".year-art") &&
        getComputedStyle(el.querySelector(".year-art"),"::after").backgroundImage!=="none")
        .map(el=>el.dataset.kind))
    assert.deepEqual(captionArt,["hoverTitle"])
    await page.mouse.move(4,4)
    await progress.hover()
    await page.getByRole("tooltip").getByText(/无需刻意耗尽电量/).waitFor()
    await page.mouse.move(4,4)
    await page.evaluate(() => window.setDeviceState(2,{forecast:{
      reason:"samples", charging:true, cycles:0, guidance:{state:"charging",cycleState:"cycles",
        cyclesRequired:null,charge:{points:2,minPoints:3,minutes:8,minMinutes:10,rise:2,minRise:3}},
    }}))
    await progress.getByText(/充电读数 2 \/ 3/).waitFor()
    // A changed gauge scale starts a new segment, not an indefinitely
    // changing workload. Multiple identical reports are still one day.
    await page.evaluate(()=>window.setDeviceState(2,{forecast:{
      reason:"samples",charging:false,cycles:0,guidance:{state:"cycles",cycleState:"cycles",cyclesRequired:null},
      recent:{days:1,minDays:5,drop:0,minDrop:4,estimate:null},
    }}))
    await progress.getByText(/有记录的天数 1 \/ 5/).waitFor()
    assert.doesNotMatch(await progress.innerText(),/重新评估中|预计降至/)
    await page.evaluate(()=>window.setDeviceState(2,{forecast:{
      reason:"samples",charging:false,cycles:0,guidance:{state:"cycles",cycleState:"cycles",cyclesRequired:null},
      recent:{days:7,minDays:5,drop:6,minDrop:4,estimate:{target:70,lowHours:68,highHours:149}},
    }}))
    const milestone = focused.locator('[data-kind="runtime"]')
    await milestone.getByText("预计降至 70%").waitFor()
    assert.match(await milestone.innerText(), /3天–6天/)
    assert.doesNotMatch(await milestone.innerText(), /预计剩余|样本不足/)
    assert(await milestone.locator(".studio-detail-value").evaluate(el=>el.scrollWidth<=el.clientWidth))
    await page.evaluate(() => {
      delete window.preferences.theme_dark
      window.setDeviceState(2,{forecast:undefined})
    })
    await progress.waitFor({state:"detached"})
    const sprite = focused.locator('[data-kind="icon"] [data-pixel-device]')
    assert.equal(await sprite.count(), 0)
    await page.evaluate(()=>{
      Object.assign(window.preferences,{dark:false,theme_light:"mint-sprout"})
      window.fire("changed")
    })
    await sprite.waitFor()
    assert.equal((await focused.boundingBox()).height,348)
    await page.evaluate(()=>{
      delete window.preferences.dark
      delete window.preferences.theme_light
      window.fire("changed")
    })
    await sprite.waitFor({state:"detached"})
    const clock=focused.locator('[data-kind="updated"]')
    assert.equal(await clock.count(),0)
    assert.equal(await focused.locator('[data-kind="history"]').evaluate(el=>el.offsetHeight),78)
    // The history indicator belongs above the percentage, never through the
    // centre. A live zero still needs a real zero mark, not a stale clock.
    const dial=focused.locator('[data-meter="ring"]')
    const digit=focused.locator('[data-kind="reading"] > span')
    await page.evaluate(d=>window.setDeviceState(2,d),currentGauge)
    await focused.locator('[data-kind="reading"] > span[title="74%"]').waitFor()
    await page.evaluate(d=>window.setDeviceState(2,{...d,title:"Skipped 2"}),skippedGauge)
    await page.locator('.studio-popup[aria-label="Skipped 2"]').waitFor()
    assert.equal(await digit.innerText(),"74%")
    assert.equal(await dial.locator(".lucide-history").count(),0)
    assert.doesNotMatch(await focused.innerText(),/上次电量|休眠|分钟前/)
    await page.evaluate(()=>window.setDeviceState(2,{
      retainedDisplay:undefined,title:"Test 2",readingState:undefined,readingReason:undefined,
      lastReadingAt:undefined,readingAgeSeconds:undefined,
    }))
    for (const n of [8,84,100]) {
      await page.evaluate(n=>window.setDeviceState(2,{live:false,connected:false,cachedAt:1700000000,percent:n}),n)
      await focused.getByLabel("上次电量 "+n+"%",{exact:true}).waitFor()
      assert.equal(await digit.innerText(),n+"%")
      assert.equal(await dial.locator(":scope > path").count(),1)
      const clockBox=await dial.locator(".lucide-history").boundingBox()
      const valueBox=await digit.boundingBox()
      assert(clockBox && clockBox.y+clockBox.height<=valueBox.y)
      assert(await digit.evaluate(el=>el.scrollWidth<=el.clientWidth))
    }
    await page.evaluate(()=>window.setDeviceState(2,{live:true,connected:true,cachedAt:undefined,percent:0}))
    await focused.locator('[data-kind="reading"] > span[title="0%"]').waitFor()
    assert.equal(await dial.locator(".lucide-history").count(),0)
    await dial.locator(":scope > circle").waitFor()
    await page.evaluate(()=>window.setDeviceState(2,{percent:81,lastReadingAt:1777777777}))
    await focused.locator('[data-kind="reading"] > span[title="81%"]').waitFor()
    // A different device can update the snapshot without refreshing this sample.
    const measuredValue=await digit.innerText()
    const priorSnapshots=await page.evaluate(()=>window.snapshots.length)
    await page.evaluate(()=>{
      window.sampleTime+=3600
      window.devicePrefs.k2.levels=[19,10,5]
      window.setDeviceState(2,{lastReadingAt:1777777777})
    })
    await page.waitForFunction(n=>window.snapshots.length>n,priorSnapshots)
    assert.equal(await digit.innerText(),measuredValue)
    await page.evaluate(()=>{
      const data=JSON.parse(window.preferences.card_layouts)
      data.hover={height:123,items:[{kind:"text",text:"Shared detail"}]}
      data.byDevice.k2={hover:{height:64,items:[
        {kind:"lowAlert",x:88,y:6,w:224,h:20,align:"right",color:"#abcdff",font:"Consolas",size:15,bold:true},
        {kind:"connection",x:4,y:36,w:96,h:20,showLabel:false},
      ]}}
      window.devicePrefs.k2.levels=[15,9,3]
      window.preferences.card_layouts=JSON.stringify(data)
      window.fire("changed")
    })
    await hoverViewport(344,176)
    await focused.getByText("15% / 9% / 3%").waitFor()
    assert.equal((await focused.boundingBox()).height,72)
    assert.equal(await focused.locator(".studio-content").count(),2)
    assert.equal(await focused.locator(".studio-detail-label").count(),1)
    assert.equal(await focused.locator('[data-kind="connection"]').innerText(),"HID")
    assert.equal(await clock.count(),0)
    assert.equal(await page.locator(".hover-details").count(),0)
    const style=await focused.locator('[data-kind="lowAlert"]').evaluate(el=>{
      const css=getComputedStyle(el)
      return [el.offsetLeft,el.offsetTop,css.fontFamily,css.fontSize,css.fontWeight,css.color]
    })
    assert.deepEqual(style,[88,6,"Consolas","15px","600","rgb(171, 205, 255)"])
    await page.evaluate(()=>{window.preferences.low_alerts=false;window.fire("changed")})
    await focused.getByText("已关闭").waitFor()
    await hoverViewport(512,132)
    await page.evaluate(()=>{
      const data=JSON.parse(window.preferences.card_layouts)
      data.byDevice.k2.hover={width:512,height:132,radius:0,items:[
        {kind:"text",x:403,y:106,w:109,h:26,text:"Edge",size:16},
        {kind:"hoverTitle",x:8,y:8,w:180,h:32,text:"Custom title"},
        ...["refresh","pin","settings","inspect","open"].map((kind,i)=>({
          kind,x:8+100*i,y:56,w:88,h:34,text:"Go "+i,showLabel:i!==1,showIcon:i!==2,
        })),
      ]}
      window.preferences.card_layouts=JSON.stringify(data)
      window.fire("changed")
    })
    const full = page.locator(".studio-popup")
    const edge = full.locator('[data-kind=text]')
    await edge.waitFor()
    assert.deepEqual(await focused.boundingBox(),{x:8,y:8,width:512,height:132})
    assert.equal(await page.locator(".panel header,.panel footer").count(),0)
    assert.equal(await full.locator('[data-kind=hoverTitle][data-tauri-drag-region]').count(),1)
    for (const locked of [true,false]) {
      await page.evaluate(v=>{window.preferences.hover_locked=v;window.fire("changed")},locked)
      await page.waitForFunction(v=>document.querySelector("[data-kind=hoverTitle]")?.hasAttribute("data-tauri-drag-region")===!v,locked)
      assert.equal(await full.locator("button[data-kind]").count(),5)
    }
    assert.deepEqual(await edge.boundingBox(),{x:411,y:114,width:109,height:26})
    assert.equal(await full.locator("[data-kind=settings] svg").count(),0)
    assert.equal(await full.locator("[data-kind=pin]").innerText(),"")
    const actions = await page.evaluate(()=>window.actions.length)
    for(const k of ["refresh","pin","settings","inspect","open"]) {
      await full.locator('button[data-kind="'+k+'"]').click()
    }
    assert.deepEqual(await page.evaluate(n=>window.actions.slice(n).map(a=>a.name),actions),
      ["refresh","pin","settings","inspect","open"])
    assert.deepEqual(await page.evaluate(()=>window.actions.at(-2).data),{key:"k2"})
    await hoverViewport(256,66)
    assert.deepEqual(await focused.boundingBox(),{x:8,y:8,width:256,height:66})
    assert.equal(await edge.evaluate(el=>getComputedStyle(el).fontSize),"8px")
    await page.evaluate(()=>{
      const data=JSON.parse(window.preferences.card_layouts)
      data.byDevice.k2.hover={width:192,height:52,items:[{kind:"name",x:0,y:0,w:192,h:52}]}
      window.preferences.card_layouts=JSON.stringify(data)
      window.fire("changed")
    })
    await hoverViewport(192,52)
    await full.getByText("Test 2",{exact:true}).waitFor()
    assert.equal(await full.locator("header,footer,.studio-control").count(),0)
    assert.deepEqual(await full.locator(".studio-face").boundingBox(),{x:8,y:8,width:192,height:52})
    await full.click()
    assert.deepEqual(await page.evaluate(()=>window.actions.at(-1)),{name:"inspect",data:{key:"k2"}})
    await hoverViewport(344,235)
    await page.evaluate(()=>window.fire("hover-target",window.hoverKey="k1"))
    await page.locator('[data-hover-key="k1"]').getByText("Shared detail").waitFor()
    assert.equal((await customized.boundingBox()).height,123)
    assert.equal(await page.locator(".studio-detail").count(),0)
    await hoverViewport(344,422)
    await page.evaluate(() => {window.preferences.pinned=true;window.fire("changed")})
    await page.locator("[data-hover-key]").waitFor({state:"detached"})
    assert.equal(await page.getByText("Shared detail").count(),0)
    assert.equal(await page.locator(".peek").count(),17)
    await page.evaluate(()=>{
      window.preferences.show_sleeping_icons=false
      window.preferences.show_offline_icons=false
      window.setDeviceState(2,{asleep:true,live:false})
      window.setDeviceState(3,{connected:false,asleep:true})
      window.setDeviceState(4,{asleep:true,holding:true,live:false})
    })
    await page.getByText("Test 2",{exact:true}).waitFor({state:"detached"})
    assert.equal(await page.locator(".peek").count(),15)
    assert.equal(await page.getByText("Test 4",{exact:true}).count(),1)
    await page.evaluate(()=>{
      window.devicePrefs.k3.show_offline_icons=true
      window.setDeviceState(2,{asleep:false,live:true})
    })
    await page.getByText("Test 3",{exact:true}).waitFor()
    assert.equal(await page.locator(".peek").count(),17)
    await checkHoverUpdates(page)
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
    if (check) {
      for (const width of [376, 268]) {
        await page.locator(".ba-desktop").evaluate((el, w) => { el.style.width = w + "px" },width)
        const gauge = page.locator(".ba-gauge")
        assert.deepEqual(await gauge.locator("svg").boundingBox(),await gauge.boundingBox(),
          "Alert ring should surround the reading at any width")
      }
    }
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
      await page.evaluate(()=>window.setDeviceState(1,{forecast:{
        reason:"samples", cycles:0, guidance:{state:"cycles",cycleState:"cycles",cyclesRequired:null},
        recent:{days:3,minDays:5,drop:2,minDrop:4,estimate:null},
        learning:{charges:2,requiredCharges:4,tests:1,requiredTests:2,chargeDrop:42,requiredDrop:90},
        trend:{dischargeDays:5,minDays:4,intervals:11,minIntervals:10,span:21,minSpan:10,
          tick:[12,1],minChecks:3,eligibleChecks:1},
      }}))
      const why = page.locator(".device-dialog .runtime-guidance")
      await why.getByRole("button").click()
      await why.getByText(/无需刻意耗尽电量/).waitFor()
      assert.match(await why.locator("[data-recent-guidance]").innerText(),/3 \/ 5/)
      assert.match(await why.locator("[data-recent-guidance]").innerText(),/2 \/ 4/)
      assert.match(await why.innerText(),/2 \/ 4/)
      assert.match(await why.innerText(),/1 \/ 2/)
      assert.match(await why.innerText(),/42 \/ 90/)
      assert.match(await why.innerText(),/1 \/ 3/)
      await page.evaluate(()=>window.setDeviceState(1,{forecast:{
        reason:"samples",cycles:0,guidance:{state:"cycles",cycleState:"cycles",cyclesRequired:null},
        learning:{charges:6,requiredCharges:6,tests:4,requiredTests:3,chargeDrop:120,requiredDrop:90,
          currentSteps:2,minCurrentSteps:3,currentDrop:8,minCurrentDrop:12},
      }}))
      await why.getByText("本次放电",{exact:true}).waitFor()
      assert.match(await why.innerText(),/8 \/ 12/)
      await page.evaluate(()=>window.setDeviceState(1,{forecast:{
        reason:"samples",cycles:0,guidance:{state:"cycles",cycleState:"cycles",cyclesRequired:null},
        learning:{charges:7,requiredCharges:6,tests:3,requiredTests:3,chargeDrop:120,requiredDrop:90,
          recentTests:1,requiredRecentTests:2,currentSteps:2,minCurrentSteps:3,currentDrop:8,minCurrentDrop:12},
      }}))
      await why.getByText("近期放电周期 · 滚动回测",{exact:true}).waitFor()
      assert.doesNotMatch(await why.innerText(),/本次放电|回测误差仍过大/)
      await page.evaluate(()=>window.setDeviceState(1,{forecast:{
        reason:"samples",cycles:0,guidance:{state:"cycles",cycleState:"cycles",cyclesRequired:null},
        learning:{partOnly:true},
      }}))
      await why.getByText("预计下次充电",{exact:true}).waitFor({state:"detached"})
      assert.match(await why.innerText(),/有效放电周期/)
      await page.evaluate(()=>window.setDeviceState(1,{kind:"headset",forecast:{
        part:"Right",reason:"samples",charging:true,cycles:2,
        guidance:{state:"fullSignal",cycleState:"ready",cyclesRequired:2},
      }}))
      await why.getByText("右耳",{exact:true}).waitFor()
      await why.getByText(/正在等待充满确认/).waitFor()
      assert.doesNotMatch(await why.innerText(),/有效放电周期|预计下次充电/)
      await page.evaluate(()=>window.setDeviceState(1,{forecast:undefined}))
      await why.waitFor({state:"detached"})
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
      assert.equal(await page.getByText("外观模式",{exact:true}).count(),0)
      assert.equal(await page.getByText("全屏电量浮层",{exact:true}).count(),0)
      const startup=page.locator(".setting-row").filter({has:page.getByText("开机自启",{exact:true})})
      await startup.waitFor()
      await page.evaluate(()=>{window.startupStatus="other";window.startupPath="C:/old/BatteryHub.exe";window.fire("changed")})
      await startup.getByRole("button",{name:"仅启动当前版本"}).waitFor()
      assert.equal(await startup.locator(".text-muted").count(),0)
      assert(!(await startup.innerText()).includes("BatteryHub.exe"))
      assert.equal(await page.evaluate(()=>window.patches.length),0)
      await page.evaluate(()=>{window.startupStatus="off";window.startupPath=undefined;window.fire("changed")})
      await startup.getByRole("button",{name:"仅启动当前版本"}).waitFor({state:"detached"})
      if(process.env.RENDERER_SCREENSHOTS) {
        for(const dark of [false,true]) {
          await page.setViewportSize({width:dark?760:1120,height:758})
          await page.evaluate(v=>{window.darkView=v;window.fire("changed")},dark)
          await page.waitForFunction(theme=>document.documentElement.dataset.theme===theme,dark?"dark":"light")
          await startup.scrollIntoViewIfNeeded()
          await page.screenshot({path:resolve(outDir,"settings-"+(dark?"dark":"light")+".png")})
        }
        await page.setViewportSize({width:1120,height:758})
      }
      await page.evaluate(()=>{
        const now=Math.floor(Date.now()/1000)
        const points=[23,22,21,21-1/60,2,1].map((hours,i)=>({
          time:now-Math.round(hours*3600),percent:82-i,gap:i===2||i===4,bridge:i===2,charging:false,
        }))
        window.historySummary={points,count:6,min:77,max:82,change:-5,capacity:[],sessions:[],
          forecast:{part:"",reason:"samples"}}
      })
      for (const [target, selector] of [
        ["library",".bh-panel"], ["profiles",".bh-stack"], ["help",".bh-help"],
        ["author",".bh-author"], ["history",".history-page"], ["overview",".tile-inner"],
      ]) {
        await page.evaluate(id=>window.fire("route",id),target)
        await page.locator('.shell[data-page="'+target+'"] '+selector).first().waitFor()
        if (target==="history") {
          const chart=page.locator(".history-chart")
          await chart.waitFor()
          assert.equal(await chart.locator('path[stroke-dasharray="2 2"]').count(),1)
          assert.equal(await chart.locator("path[fill-opacity]").count(),2)
          await chart.press("Home")
          await chart.press("ArrowRight")
          assert.match(await chart.getAttribute("aria-valuetext"),/81%/)
          await chart.press("ArrowRight")
          assert.match(await chart.getAttribute("aria-valuetext"),/80%/)
          await chart.hover()
          await page.waitForFunction(()=>document.querySelector(".history-chart").getAttribute("aria-valuetext")==="最新记录")
          await page.evaluate(()=>{ delete window.historySummary })
        }
      }
      await page.evaluate(() => {
        const held = {time:1700000000, raw:75, candidate:75, display:74, mv:3917,
          calibrated:false, charging:false, reason:"confirmRise", phase:"idle"}
        window.analysisReport = {batteries:[{
          part:"", scale:"Percent", samples:7345, held:8, averageDrainRate:0.041, drainSeconds:null,
          recent:[held, {...held,time:1700000060,raw:76,candidate:76,display:75,reason:"reacquired"}],
          nonCharging:{rawRises:15,candidateRises:15,displayedRises:1},
        }]}
      })
      await page.locator('[data-device-key="k0"]').click({button:"right"})
      await page.getByRole("menuitem",{name:"电量分析"}).click()
      await page.waitForFunction(()=>window.analysis===1)
      await page.evaluate(()=>window.hide(true))
      await page.waitForTimeout(3100)
      assert.equal(await page.evaluate(()=>window.analysis),1)
      await page.evaluate(()=>window.hide(false))
      await page.waitForFunction(()=>window.analysis===2)
      await page.locator(".an-pace").getByText("近期平均放电速度",{exact:true}).waitFor()
      assert.match(await page.locator(".an-pace").innerText(), /0\.041/)
      assert.doesNotMatch(await page.locator(".an-reason").innerText(), /暂时保留上次读数/)
      await page.getByRole("tab",{name:"采样记录"}).click()
      const rise = page.locator("button.an-sample").filter({hasText:"读数回升，确认前保留原值"})
      await rise.waitFor()
      assert.match(await rise.innerText(),/75%[\s\S]*未使用[\s\S]*74%/)
      await rise.click()
      await page.locator(".an-reason").getByText("读数回升，确认前保留原值",{exact:true}).waitFor()
      await page.evaluate(()=>{delete window.analysisReport})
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
      await checkDirectCards(page)
      await checkCellLayers(page)
      await checkAggregateFull(page)
      await checkRePair(page)
      await checkHostBattery(page)
      await checkFirstRun(page)
      await checkEditorEntry(page,"profiles")
      await checkEditorEntry(page,"library")
      await checkStandaloneImport(page)
      await checkTrialReadout(page)
      await checkStudioHelp(page)
      await checkDecorations(page)
      await checkPageRecovery(page)
      await checkIslandSettings(page)
      assert.equal(bytes(".js"),initialScripts,"Navigation and editors must not wait for additional JS chunks")
    }
  }
  assert.deepEqual(errors,[])
  await page.close()
  console.log(check?"current":"baseline",JSON.stringify(result))
  return result
}
try {
  await checkFullAlert()
  await checkIslandHost()
  await checkAlertMotion()
  await checkWindowReveal()
  await checkControlMotion()
  for(const scale of [1,1.25,1.5,1.75,2]) await measure(outDir,false,true,scale)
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
