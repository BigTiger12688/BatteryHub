// Run from frontend with Node, Playwright and its Chromium browser available:
// node tests/communication.mjs
// PLAYWRIGHT_MODULE may point to an external Playwright module. No native IPC,
// system clipboard access or real hardware is needed.
import assert from "node:assert/strict"
import { readFileSync } from "node:fs"
import { createRequire } from "node:module"
import { fileURLToPath } from "node:url"
import { createServer } from "vite"

const { chromium } = createRequire(import.meta.url)(process.env.PLAYWRIGHT_MODULE || "playwright")
const root = fileURLToPath(new URL("../", import.meta.url))
const labels = readFileSync(new URL("../../src/lang/labels.tsv", import.meta.url), "utf8")
  .trim().split(/\r?\n/).map(row => row.split("\t"))
const locales = ["zh-CN", "en", ...labels[0].slice(1).map(value => value.split("=")[0])]
const entry = `
import {createRoot} from "react-dom/client"
import {Toast} from "@heroui/react"
import {Details} from "./Details"
import {Identification} from "./Settings"
import {RuleDialog} from "./RuleDialog"
import {ProfileEditor} from "./ProfileEditor"
import {DeviceRequest} from "./DeviceRequest"
import {agrees} from "./DeviceTrial"
import {MotionContext} from "./useMotion"
import {prepare, t} from "./i18n"
import {cellName, cellReading, cellSummary, formatReading, stateLabel, trialChargeLabel} from "./reading"
import {stages} from "./thresholds"
import "./styles.css"

const p = new URLSearchParams(location.search)
const view = p.get("view"), mode = p.get("mode") || "normal", rule = p.get("rule") || "normal"
const win = p.get("win")
const policy = {mode:"adaptive", idleIntervalSec:37, ...(p.has("watch") ? {idleWatch:p.get("watch")} : {}),
  ...(p.has("charge") ? {chargeWatch:p.get("charge")} : {})}
const profile = {name:"Test", kind:"mouse", intervalSec:22, powerPolicy:policy,
  source:{vid:123, pid:456, usagePage:1, usage:3, reportId:2}}
const measurement = {
  stage:"measurement", firstAttempts:12, firstTimeouts:3, firstResponses:10,
  lastFirstResponseMs:0, lastDurationMs:389, lateReplies:1, retries:2, suppressedRetries:1,
  firstReplyExtraMs:70, gapMs:30, trial:true, rollbacks:1, activeAttempts:7, activeTimeouts:1, idleAttempts:3, idleTimeouts:2,
  path:"PRIVATE",
}
const transport = {
  path:"PRIVATE", bluetooth:p.has("bt"), paused:mode==="passive" || rule==="passive",
  interaction:rule, lastDurationMs:p.has("pending") ? null : 344, sends:120, retries:23, deferred:6,
  conflicts:7, slow:2, failures:7, backoffMs:1300,
  ...p.has("oldStats") ? {} : {
    timeouts:16, pending:12, lastSuccessMs:67,
    idleStats:{timerReads:28,watchdogReads:3,wakeReads:5,priorityReads:6,
      idleHolds:9,coveredPolls:4,passiveReports:22,eventWait:!p.has("active"),path:"PRIVATE"},
    lateReplies:4, retriedReads:13, recoveredReads:9, suppressedRetries:6, longReads:0,
    stages:p.has("stages") ? [
      {...measurement,stage:"directory",lastFirstResponseMs:undefined,activeAttempts:0,activeTimeouts:0,trial:false},
      measurement, {...measurement,stage:"other"}, {...measurement,stage:"PRIVATE"},
    ] : undefined,
    recent:["success","status","pending","timeout","backoff","busy","pause","defer","passive","failed","PRIVATE"].map((kind,i)=>({
      at:1761234567+i, kind, durationMs:i===0?67:undefined, secret:"PRIVATE",
    })),
  },
}
const energy = {
  hidAccess: p.has("bt") ? undefined : {enumerations:1,opens:4,openFailures:2,slowOpens:1,reads:2,writes:0,path:"PRIVATE"},
  screen:{quietQueries:3,inputMatches:1,pausedCycles:7,deferred:0,firstLiveMs:null,lastReason:"locked"},
  active:43, passive:11, cached:52, failed:0, skipped:10, wakeRisk:0, intervalSec:30,
  conserving:true, lastQuery:1761234567, rule:"PRIVATE",
  comparison:{normalHours:20, idleHours:15, normalRate:0.9, idleRate:0.5},
  transport:p.has("legacy") ? null : transport,
}
const device = {
  name:"Example", title:"Example", key:"PRIVATE", kind:"mouse", via:"HID",
  connected:true, live:!p.has("empty"), percent:p.has("empty") ? -1 : 51,
  ...(p.has("paired") ? {
    kind:"headset", level:"Full", percent:100, charging:false, reportedFull:false,
    batteries:["Left","Right"].map((name,i)=>({
      name, online:true, percent:100, level:"Full", charging:false, full:i===0,
    })),
  } : {}),
  hidAccess:p.has("accessOnly") ? energy.hidAccess : undefined,
  pref:{query_mode:mode, order:0, alias:"PRIVATE", charge_limit:0, levels:p.has("muted")?[0,0,0]:null},
  energy:p.has("empty") ? null : energy,
}
const snap = {settings:{levels:[30,20,10], low_alerts:!p.has("silent"), record:true}}
const done = () => {}
const unit="1234:ABCD@0123456789abcdef"
const second="1234:ABCD@0123456789aaaaaa"
const ids = {settings:{experimental:true, ignored:[],probe_exclusions:p.has("anonymous")?[]:[unit]}}
let diagnosticsCalls=0
let requestScans=0
window.__TAURI_INTERNALS__ = {invoke:async (cmd,data) => {
  if(cmd==="action" && data.name==="requestDevices"){
    if(requestScans++) throw Error("rescan failed")
    return ["FF01","FF02"].map((page,index)=>({
      ids:"3151:3020",model:"Same receiver",connection:"USB HID",suggested:true,
      info:"VID:PID 3151:3020\\nHID release: 010"+index+"\\nif2 "+page+":0001 32/32/0"
    }))
  }
  if(cmd==="action" && data.name==="ids") return [{vid:0x1234,pid:0xabcd,name:"Receiver"}]
  if(cmd==="action" && data.name==="probeDiagnostics"){
    diagnosticsCalls++
    if(p.has("delay") && diagnosticsCalls===1)await new Promise(resolve=>{window.ready=resolve})
    if(p.has("reject") && diagnosticsCalls===1)throw Error("unavailable")
    if(p.has("rebuild") && diagnosticsCalls===1)return {scope:"pending",devices:{},probes:[]}
    if(p.has("products"))return {scope:"products",devices:{},probes:[{unit,rule:"old",endpoint:"IF 1",last:1,backoffMs:0}]}
    if(p.has("anonymous"))return {scope:"receivers",devices:{"1234:ABCD":"Receiver",[second]:"Receiver"},probes:[]}
    return {scope:"receivers",devices:{[unit]:"Receiver", [second]:"Receiver"},
      probes:[{unit:p.has("older")?"1234:ABCD":unit,rule:"auto:example",endpoint:"IF 1 · FF00:0001",attempts:9,successes:3,deferred:2,last:1761234567,durationMs:1678,backoffMs:27000}]}
  }
  if (cmd==="phrases") return data.labels.map(([,en])=>window.translations[en]??en)
  if (cmd==="profiles" && data.action==="ruleFile") {
    const flow = {name:"Test", steps:[], fields:[], usages:[]}
    const flows = win ? [{...flow, system:{transport:win}}] : p.has("flow") ? [{...flow,
      steps:[{op:"output", request:[1,2], min:2, timeout:400, delay:0, attempts:1, accept:[]}]
    }] : undefined
    const config = {reports:[], transactions:[], flows}
    if(p.has("stream"))config.wireless={routes:[{
      stream:p.get("stream")==="none" ? undefined : {size:17,requireLink:p.get("stream")!=="noLink"},
      link:{frame:{length:17,percent:6,mask:1,charging:p.has("predicate")?[[7,1,1,1]]:[],
        ...(p.has("sum")?{sum:0}:p.has("trailing")?{trailingSum:true}:{})}},
    }]}
    return {revision:1, json:JSON.stringify({name:"Test", config, powerPolicy:policy, templates:{}})}
  }
  window.sent = {cmd,data}
}}
Object.defineProperty(navigator,"clipboard",{value:{writeText:async text=>{window.copied=text}}})
document.documentElement.className = document.documentElement.dataset.theme = p.has("dark")?"dark":"light"
await prepare(p.get("lang")||"zh-CN")
if (p.has("paired")) {
  const bad = {online:true,percent:97,full:true,charging:true}
  const top = {online:true,percent:100,level:"Full",full:false}
  window.trialMatches = [
    agrees(top,t("满格")), agrees(top,t("已充满")), agrees({...top,full:true},t("已充满")),
    agrees({...bad,status:"error"},"97%"), agrees({...bad,status:"sleeping",online:false},t("休眠")),
  ]
  window.readoutLabels = [
    ...stages.map(t),
    ...["Empty","Critical","Low","Normal","Medium","High","Good","Full","Charging"].map(stateLabel),
    formatReading({percent:100,level:"Full",reportedFull:true}),
    formatReading({percent:100,level:"Full",full:true,reportedFull:false}),
    cellSummary({online:true,percent:100,level:"Full",full:true}),
    cellSummary({online:true,percent:20,level:"Charging",charging:true}),
    trialChargeLabel({online:true,percent:100,status:"normal",charging:false},
      {status:{states:[{label:"normal"},{label:"charging"}]}}),
    ...["sleeping","offline","error","unknown"].map(status=>cellReading({...bad,status})),
    cellReading({online:true,percent:-1}), cellReading({online:true,percent:0}),
    ...["可能已充满","等待读数","上次电量","暂无电量记录","满格或已充满","区分 0% 和“暂无读数”"].map(t),
    t("该时段暂无记录"), cellName("Left","headset"), cellName("Right","headset"),
    cellName("Case","headset"), cellName("Left","microphone"),
  ]
}
createRoot(document.getElementById("root")).render(<MotionContext.Provider value="full">
  <Toast.Provider />
  {view==="probe" ? <div className="settings-page devices"><Identification snap={ids} change={patch=>{window.sent=patch}}/></div>
    : view==="request" ? <DeviceRequest version="test" preferred="3151:3020" close={done}/>
    : view==="personal" ? <ProfileEditor profile={profile} disabled={false} onSave={async data=>{window.sent=data}} />
   : view==="library" ? <RuleDialog rule={{id:win?"test":"1234:ABCD",name:"Test",engine:win?"Windows":"test",product:"PRIVATE"}}
       close={done} done={done} />
   : <Details d={device} snap={snap} close={done} history={done} />}
</MotionContext.Provider>)
`

const server = await createServer({
  root, logLevel: "error", server: {host:"127.0.0.1", port:0, hmr:false},
  plugins: [{name:"isolated-communication-test", enforce:"pre",
    load(id) { if (id.endsWith("/src/main.tsx")) return entry },
  }],
})
let browser
try {
  await server.listen()
  browser = await chromium.launch()
  const page = await browser.newPage({viewport:{width:820,height:640}, reducedMotion:"reduce"})
  const errors = []
  page.on("pageerror", err => errors.push(err.message))
  page.setDefaultTimeout(7000)
  await page.addInitScript(rows => {
    const lang = new URLSearchParams(location.search).get("lang")
    const column = rows[0].findIndex(v => v.startsWith(lang+"="))
    window.translations = column < 0 ? {} : Object.fromEntries(rows.slice(1).map(row => [row[0],row[column]]))
  }, labels)
  const open = params => page.goto(server.resolvedUrls.local[0]+"?"+params)
  const button = name => page.getByRole("button",{name})
  const select = async name => {
    await button("通信策略").click()
    await page.getByRole("option",{name,exact:true}).click()
  }
  const enter = async (name,n) => {
    const input = page.getByRole("textbox",{name})
    await input.fill(String(n))
    await input.press("Tab")
  }
  const save = async () => {
    await button("保存").click()
    await page.waitForFunction(() => window.sent)
    return page.evaluate(() => window.sent)
  }
  const details = async params => {
    await open(params)
    await page.locator('[data-slot="disclosure-trigger"]').first().click()
  }

  for (const theme of ["", "&dark"]) {
    await open("view=request"+theme)
    const model = page.locator("#request-model")
    const pick = button("选择设备")
    await pick.click()
    assert.equal(await model.isDisabled(),true)
    assert.equal(await page.locator("pre").count(),0)
    await page.getByRole("option",{name:/#2 .*3151:3020.*REV_0101/}).click()
    await model.fill("Edited model")
    await button("复制信息").click()
    await page.waitForFunction(()=>window.copied?.includes("FF02:0001"))
    const copied = await page.evaluate(()=>window.copied)
    assert.doesNotMatch(copied,/FF01|#2|REV_0101/)
    await button("打开 GitHub 草稿").click()
    await page.waitForFunction(()=>window.sent?.data.name==="requestDraft")
    const draft = await page.evaluate(()=>window.sent.data.data)
    assert.equal(draft.model,"Edited model")
    assert.equal([draft.model,draft.connection,draft.info].join("\n"),copied)
    await button("重新扫描").click()
    await page.getByRole("alert").waitFor()
    assert.equal(await model.inputValue(),"Edited model")
    assert.doesNotMatch(await page.locator("pre").innerText(),/3151|FF02|FF01/)
  }
  await details("dark&active")
  assert.equal(await page.locator("[data-idle-stats] dd").last().textContent(),"否")
  await select("低干扰")
  await page.getByText("持续输入时短暂推迟查询。").waitFor()
  await select("暂停主动查询")
  await page.getByText("保存后生效").waitFor()
  await button("复制脱敏诊断").click()
  const text = await page.evaluate(() => window.copied)
  assert.doesNotMatch(text,/PRIVATE|1761234567/)
  assert.equal(JSON.parse(text).session.deviceMode,"normal")
  assert.equal(JSON.parse(text).screen.inputMatches,1)
  assert.equal(JSON.parse(text).session.sends,120)
  assert.deepEqual(JSON.parse(text).hidAccess,{enumerations:1,opens:4,openFailures:2,slowOpens:1,reads:2,writes:0})
  assert.equal(JSON.parse(text).session.timeouts,16)
  for (const [key,label,count] of [
    ["lateReplies","重发前收到的迟到回复",4],["retriedReads","触发重试的读取",13],
    ["recoveredReads","重试后读到电量",9],["suppressedRetries","省去的重试",6],
    ["longReads","读取轮次 (≥1000 ms)",0],
  ]) {
    assert.equal(JSON.parse(text).session[key],count)
    assert.equal(await page.getByText(label,{exact:true}).evaluate(dt=>dt.nextElementSibling.textContent),String(count))
  }
  assert.equal(JSON.parse(text).session.pending,12)
  assert.equal(JSON.parse(text).session.lastSuccessMs,67)
  assert.equal(JSON.parse(text).session.recent.length,10)
  assert.equal(JSON.parse(text).session.recent[1].kind,"status")
  assert.deepEqual(JSON.parse(text).session.recent[0],{kind:"success",durationMs:67})
  await page.getByText("近期通信").click()
  assert.equal(await page.locator("details li time").count(),10)
  await page.getByText("失败退避").waitFor()
  assert.equal((await save()).data.patch.query_mode,"passive")
  for (const suffix of ["","&legacy","&empty"]) {
    await details("mode=passive"+suffix)
    await button("恢复读取").click()
    await page.getByText("保存后生效").waitFor()
    assert.equal((await save()).data.patch.query_mode,"normal")
  }
  await details("empty")
  await page.getByText("样本不足").waitFor()
  assert.equal(await button("通信策略").count(),0)
  assert.equal(await button("复制脱敏诊断").count(),0)
  await details("legacy")
  await button("复制脱敏诊断").click()
  assert.equal(await page.evaluate(() => "session" in JSON.parse(window.copied)),false)
  await details("pending")
  for (const metric of ["上次耗时","恢复后首次读数用时"]) {
    await page.locator("dt").filter({hasText:metric}).waitFor()
    assert.equal(await page.locator("dt").filter({hasText:metric}).evaluate(dt=>dt.nextElementSibling.textContent),"—")
  }
  await button("复制脱敏诊断").click()
  assert.equal(await page.evaluate(() => JSON.parse(window.copied).session.lastDurationMs),null)
  await details("oldStats")
  assert.equal(await page.locator("[data-hid-stages]").count(),0)
  assert.equal(await page.getByText("近期通信").count(),0)
  assert.equal(await page.getByText("触发重试的读取").count(),0)
  await button("复制脱敏诊断").click()
  assert.equal(await page.evaluate(() => "recent" in JSON.parse(window.copied).session),false)
  assert.equal(await page.evaluate(() => "retriedReads" in JSON.parse(window.copied).session),false)
  assert.equal(await page.evaluate(() => "stages" in JSON.parse(window.copied).session),false)
  const idleStats = page.locator("[data-idle-stats]")
  assert.equal(await idleStats.count(),0)
  assert.equal(await page.evaluate(() => "idleStats" in JSON.parse(window.copied).session),false)
  await details("stages")
  assert.deepEqual(await idleStats.locator("dd").allTextContents(),["28","3","5","6","9","4","22","是"])
  const stages = page.locator("[data-hid-stages]")
  const cells = label => stages.getByRole("row").filter({hasText:label}).locator("td").allTextContents()
  assert.deepEqual(await cells("首发超时"),["首发超时 / 首发次数","3 / 12","3 / 12","3 / 12"])
  assert.deepEqual(await cells("活动时超时"),["活动时超时 / 首发次数","—","1 / 7","1 / 7"])
  assert.deepEqual(await cells("空闲时超时"),["空闲时超时 / 首发次数","2 / 3","2 / 3","2 / 3"])
  assert.deepEqual(await cells("首发回复用时"),["上次首发回复用时","—","0 ms","0 ms"])
  assert.deepEqual(await cells("上次试用新时序"),["上次试用新时序","否","是","是"])
  await button("复制脱敏诊断").click()
  const report = await page.evaluate(() => window.copied)
  assert.doesNotMatch(report,/PRIVATE/)
  const exported = JSON.parse(report).session.stages
  assert.deepEqual(JSON.parse(report).session.idleStats,{
    timerReads:28,watchdogReads:3,wakeReads:5,priorityReads:6,idleHolds:9,coveredPolls:4,passiveReports:22,eventWait:true,
  })
  assert.deepEqual(exported.map(s=>s.stage),["directory","measurement","other"])
  assert.equal(exported[0].lastFirstResponseMs,undefined)
  assert.equal(exported[1].lastFirstResponseMs,0)
  assert.equal(exported[1].rollbacks,1)
  assert.equal(exported[1].firstReplyExtraMs,70)
  await details("legacy&mode=gentle")
  await select("跟随规则")
  assert.equal((await save()).data.patch.query_mode,"normal")
  await details("rule=passive&mode=gentle")
  await page.getByText(/规则已暂停主动查询/).waitFor()
  assert.equal(await button("恢复读取").count(),0)
  await details("bt&stages")
  assert.equal(await stages.count(),0)
  assert.equal(await idleStats.count(),0)
  await button("通信策略").click()
  assert.equal(await page.getByRole("option").count(),2)
  await page.keyboard.press("Escape")

  const idleWatch = page.locator("[data-idle-watch]")
  const charge = page.getByRole("switch",{name:"监听充电变化"})
  const watch = async value => {
    await idleWatch.getByRole("button").click()
    await page.getByRole("option",{name:value,exact:true}).click()
  }
  await open("view=personal&watch=timed")
  await page.locator("[data-rule-action=edit]").click()
  await idleWatch.getByText("定期复查",{exact:true}).first().waitFor()
  await watch("等待设备事件")
  await idleWatch.getByText(/充电变化/).waitFor()
  assert(await charge.isChecked())
  await charge.press("Space")
  const prefer = page.getByRole("switch",{name:"优先在设备活动时查询"})
  await prefer.press("Space")
  assert.equal(await idleWatch.count(),0)
  await prefer.press("Space")
  await idleWatch.getByText(/充电变化/).waitFor()
  assert.equal(await charge.isChecked(),false)
  const personalWatch = (await save()).powerPolicy
  assert.equal(personalWatch.idleWatch,"events")
  assert.equal(personalWatch.chargeWatch,"scheduled")
  await open("view=library&watch=events&charge=scheduled")
  await idleWatch.getByText(/充电变化/).waitFor()
  assert.equal(await charge.isChecked(),false)
  await page.getByText("监听充电变化",{exact:true}).click()
  assert(await charge.isChecked())
  await watch("定期复查")
  await idleWatch.getByText(/可能唤醒设备/).waitFor()
  const libraryWatch = (await save()).data.data.file.powerPolicy
  assert.equal(libraryWatch.idleWatch,"timed")
  assert.equal(Object.hasOwn(libraryWatch,"chargeWatch"),false)

  await open("view=personal")
  await page.locator("[data-rule-action=edit]").click()
  const timing = page.locator("[data-retry-timing]")
  const adaptive = timing.getByRole("switch",{name:"自适应重试"})
  const extra = timing.getByRole("textbox",{name:"首次回复额外等待"})
  assert.equal(await extra.count(),0)
  assert(await prefer.isChecked())
  await watch("等待设备事件")
  await watch("自动")
  await prefer.press("Space")
  assert.equal(await prefer.isChecked(),false)
  assert.equal(await idleWatch.count(),0)
  assert(await adaptive.isChecked())
  assert.equal(await timing.getByRole("textbox",{name:"重发前等待上限"}).inputValue(),"125")
  assert.equal(await timing.getByRole("textbox",{name:"命令间隔"}).inputValue(),"0")
  await adaptive.press("Space")
  assert.equal(await adaptive.isChecked(),false)
  assert.equal(await prefer.isChecked(),false)
  await enter("重发前等待上限",0)
  await enter("命令间隔",35)
  await select("低干扰")
  assert(await button("保存").isEnabled())
  await enter("最长推迟时间",2890)
  await enter("退避上限",0)
  await select("暂停主动查询")
  assert.equal(await page.getByRole("textbox",{name:"退避上限"}).count(),0)
  assert.equal(await charge.count(),0)
  assert.equal(await timing.count(),0)
  assert.equal(await prefer.count(),0)
  await select("低干扰")
  assert.deepEqual((await save()).powerPolicy,{
    mode:"adaptive", idleIntervalSec:37, interaction:"gentle", maxDeferralMs:2890, backoffSec:0,
    retryMode:"configured", lateReplyMs:0, commandGapMs:35, preferActivity:false,
  })
  await open("view=library&dark")
  await page.getByText("优先在设备活动时查询").click()
  assert.equal(await prefer.isChecked(),false)
  await charge.press("Space")
  await button("空闲时的主动查询").click()
  await page.getByRole("option",{name:"固定间隔",exact:true}).click()
  assert.equal(await prefer.count(),0)
  assert.equal(await charge.count(),0)
  await button("空闲时的主动查询").click()
  await page.getByRole("option",{name:"自适应",exact:true}).click()
  assert.equal(await prefer.isChecked(),false)
  assert.equal(await charge.isChecked(),false)
  assert.equal(await extra.inputValue(),"0")
  await enter("首次回复额外等待",1001)
  await select("低干扰")
  await timing.getByText("自适应重试").click()
  await timing.getByText("自适应重试").click()
  await enter("重发前等待上限",510)
  await enter("命令间隔",251)
  await enter("最长推迟时间",99)
  await enter("退避上限",121)
  assert.deepEqual((await save()).data.data.file.powerPolicy,{
    mode:"adaptive", idleIntervalSec:37, interaction:"gentle", maxDeferralMs:100, backoffSec:120,
    retryMode:"adaptive", lateReplyMs:500, commandGapMs:250, firstReplyExtraMs:1000, preferActivity:false, chargeWatch:"scheduled",
  })
  await open("view=library&win=gatt")
  await button("通信策略").click()
  assert.equal(await charge.count(),0)
  assert.equal(await idleWatch.count(),0)
  assert.equal(await timing.count(),0)
  assert.equal(await page.getByRole("option").count(),2)
  await page.keyboard.press("Escape")
  await select("暂停主动查询")
  assert.equal((await save()).data.data.file.powerPolicy.interaction,"passive")
  await open("view=library&win=hidUsage")
  await select("低干扰")
  assert.equal(await timing.count(),0)
  assert.equal((await save()).data.data.file.powerPolicy.interaction,"gentle")
  await open("view=library&win=batteryClass")
  await button("空闲时的主动查询").waitFor()
  assert.equal(await timing.count(),0)
  assert.equal(await button("通信策略").count(),0)
  await button("高级设置").click()
  await page.getByText(/batteryClass/).first().waitFor()

  const signal = page.locator("[data-link-charge]")
  const openSignal = async options => {
    await open("view=library&stream"+options)
    await button("高级设置").click()
    const panel = page.locator("[data-rule-panel=protocol]")
    for (const name of ["wireless","routes","#0","link","frame"]) {
      await panel.locator("summary").filter({hasText:name}).first().click()
    }
  }
  await openSignal("=noLink")
  assert.equal(await signal.count(),0)
  await openSignal("=none")
  assert.equal(await signal.count(),0)
  await openSignal("")
  const bytes = signal.getByRole("spinbutton")
  await signal.getByRole("button",{name:"+ 充电中"}).click()
  assert.equal(await bytes.nth(0).inputValue(),"")
  const valid = () => signal.evaluate(el=>!el.querySelector("input:invalid"))
  assert.equal(await valid(),false)
  await bytes.nth(0).fill("17")
  assert.equal(await valid(),false)
  await bytes.nth(0).fill("16")
  assert.equal(await valid(),true)
  await bytes.nth(0).fill("6")
  assert.equal(await valid(),false)
  await bytes.nth(2).fill("2")
  await bytes.nth(1).fill("2")
  await bytes.nth(3).fill("2")
  assert.equal(await valid(),true)
  await bytes.nth(1).fill("1")
  await bytes.nth(2).fill("1")
  await bytes.nth(3).fill("1")
  assert.equal(await valid(),false)
  await button("保存").click()
  assert.equal(await page.evaluate(() => !!window.sent),false)
  await bytes.nth(0).fill("7")
  assert.equal(await valid(),true)
  await bytes.nth(3).fill("0")
  assert.equal(await valid(),false)
  await button("常规").click()
  await button("保存").click()
  await bytes.nth(3).waitFor()
  assert.equal(await page.evaluate(() => !!window.sent),false)
  await bytes.nth(3).fill("1")
  await bytes.nth(1).fill("2")
  assert.equal(await valid(),false)
  await bytes.nth(1).fill("1")
  assert.equal(await valid(),true)
  const savedLink = async () => (await save()).data.data.file.config.wireless.routes[0].link.frame
  assert.deepEqual(await savedLink(),{length:17,percent:6,mask:1,charging:[[7,1,1,1]]})
  await openSignal("&predicate")
  await signal.getByRole("button",{name:"删除"}).click()
  assert.equal(await bytes.count(),0)
  assert.deepEqual(await savedLink(),{length:17,percent:6,mask:1,charging:[]})
  for(const guard of ["sum","trailing"]) {
    await openSignal("&predicate&"+guard)
    assert.equal(await bytes.nth(0).getAttribute("max"),"15")
    await bytes.nth(0).fill("16")
    assert.equal(await valid(),false)
    await bytes.nth(0).fill("15")
    assert.equal(await valid(),true)
    assert.deepEqual((await savedLink()).charging,[[15,1,1,1]])
  }

  // A flow without report templates must be editable without converting it to a personal rule.
  await open("view=library&flow&dark")
  await button("高级设置").click()
  const request = page.getByRole("textbox",{name:/HEX/})
  assert.equal(await request.inputValue(),"01 02")
  await request.fill("01")
  await button("常规").click()
  await button("保存").click()
  await request.waitFor()
  assert.equal(await page.evaluate(() => !!window.sent),false)
  await request.fill("01 03")
  await button("常规").click()
  await select("低干扰")
  await button("高级设置").click()
  assert.equal(await request.inputValue(),"01 03")
  const edited = (await save()).data
  assert.equal(edited.action,"ruleEdit")
  assert.equal(edited.data.file.powerPolicy.interaction,"gentle")
  assert.deepEqual(edited.data.file.config.flows[0].steps[0].request,[1,3])

  await details("empty&accessOnly")
  await page.locator("[data-hid-access]").waitFor()
  assert.equal(await page.getByText("主动查询",{exact:true}).count(),0)
  await open("view=probe")
  await button("移除排除项").click()
  assert.deepEqual(await page.evaluate(()=>window.sent),{probe_exclusions:[]})
  const area = page.locator("[data-probe-settings]")
  const scopes = area.getByRole("button",{name:/排除实验性探测/})
  const add = area.getByRole("button",{name:"添加",exact:true})
  for(const phase of ["delay","reject","rebuild"]){
    await open("view=probe&older&"+phase)
    if(phase==="delay"){
      await page.waitForFunction(()=>!!window.ready)
      assert.equal(await area.getAttribute("aria-busy"),"true")
    } else {
      await area.getByText("未能读取设备列表，请重试。").first().waitFor()
    }
    assert.ok(await scopes.isDisabled())
    assert.ok(await add.isDisabled())
    assert.ok(await area.getByRole("button",{name:"移除排除项"}).isEnabled())
    if(phase==="delay")await page.evaluate(()=>window.ready())
    else await area.getByRole("button",{name:"刷新"}).click()
    await area.getByText("auto:example").waitFor()
    await scopes.click()
    assert.equal(await page.getByRole("option").count(),1)
    await page.getByRole("option",{name:/AAAAAA/}).click()
    await add.click()
    assert.deepEqual(await page.evaluate(()=>window.sent),{probe_exclusions:["1234:ABCD@0123456789abcdef","1234:ABCD@0123456789aaaaaa"]})
  }
  for(const scope of ["anonymous","anonymous&products"]){
    await open("view=probe&"+scope)
    await scopes.click()
    assert.equal(await page.getByRole("option").count(),1)
    await page.getByRole("option",{name:/相同 VID:PID 的全部设备/}).click()
    await add.click()
    assert.deepEqual(await page.evaluate(()=>window.sent),{probe_exclusions:["1234:ABCD"]})
  }
  await page.getByRole("textbox",{name:"VID:PID",exact:true}).fill("1234:abcd")
  await page.getByRole("button",{name:"添加",exact:true}).and(page.locator("form button")).click()
  assert.deepEqual(await page.evaluate(()=>window.sent),{ignored:[[0x1234,0xabcd]]})
  await open("view=probe")
  await area.getByRole("button",{name:/排除实验性探测/}).click()
  await page.getByRole("option",{name:/AAAAAA/}).click()
  await area.getByRole("button",{name:"添加"}).click()
  assert.deepEqual(await page.evaluate(()=>window.sent),{probe_exclusions:["1234:ABCD@0123456789abcdef","1234:ABCD@0123456789aaaaaa"]})
  for (const dark of [true, false]) for (const [i, lang] of locales.entries()) {
    await open("view=probe&lang="+lang+(dark?"&dark":""))
    await area.getByText("auto:example").waitFor()
    const local = (cn,en) => i===0 ? cn : labels.find(row => row[0]===en)[i-1]
    for(const [cn,en] of [
      ["仅在手柄发送精简报告时尝试切换，可能影响游戏兼容性。重新连接手柄可恢复。","Only request full reports after a reduced packet. This may affect game compatibility. Reconnect the controller to reset it."],
      ["为部分未知设备尝试读取电量。可能唤醒设备或暂时影响音频，遇到异常请关闭。","Try additional battery queries for unknown devices. This may wake devices or briefly interrupt audio. Turn it off if you encounter problems."],
      ["跳过所有具有相同厂商 ID 和产品 ID 的设备。也可手动填写。","Skip all devices with the same vendor and product IDs. You may also enter IDs manually."],
    ]) assert.equal(await page.getByText(local(cn,en),{exact:true}).count(),1,lang+" "+en)
    assert.equal(await page.getByRole("status").filter({hasText:"1234:ABCD"}).count(),1,lang)
    assert.deepEqual(await area.locator("*").evaluateAll(items=>items
      .filter(el=>el.clientWidth && el.scrollWidth>el.clientWidth+2 && !el.closest('[aria-hidden=true]') && el.tagName!=="SELECT")
      .map(el=>el.innerText)),[],lang+" probe overflow")
    await open("view=library&flow&lang="+lang+(dark ? "&watch=events&dark" : "&watch=timed"))
    await timing.getByText(local("自适应重试","Adaptive retries"),{exact:true}).waitFor()
    await idleWatch.getByRole("button",{name:local("空闲监测","Idle monitoring")}).waitFor()
    const choice = dark ? local("等待设备事件","Wait for device events") : local("定期复查","Periodic checks")
    assert.equal(await idleWatch.locator(".select__value").innerText(),choice,lang+" idle watch")
    assert.deepEqual(await idleWatch.locator("*").evaluateAll(nodes => nodes.filter(node =>
      node.clientWidth>1 && node.scrollWidth>node.clientWidth+2 && !node.closest("[aria-hidden=true]"))
      .map(node=>node.innerText)),[],lang+" idle watch layout")
    await page.getByText(local("优先在设备活动时查询","Prefer queries while the device is active"),{exact:true}).waitFor()
    const chargeSwitch = page.getByRole("switch",{name:local("监听充电变化","Watch for charging changes")})
    assert.ok(await chargeSwitch.isChecked(),lang+" charging signal default")
    const chargeRow = page.locator(".switch").filter({has:chargeSwitch})
    await chargeRow.getByText(local("有可靠信号时提前确认充电状态，不额外轮询。没有信号时按原计划查询。",
      "Use reliable signals to confirm charging status sooner without extra polling. Otherwise, check on schedule."),{exact:true}).waitFor()
    assert.deepEqual(await chargeRow.locator("*").evaluateAll(nodes => nodes.filter(node =>
      node.clientWidth > 1 && node.scrollWidth > node.clientWidth+2 && !node.closest("[aria-hidden=true]"))
      .map(node=>node.innerText)),[],lang+" charging signal layout")
    await timing.getByRole("textbox",{name:local("首次回复额外等待","Extra wait for the first reply")}).waitFor()
    await timing.getByText(local("自动调整查询节奏，暂时跳过连续无效的重试。不增加次数或延长时限。",
      "Adjusts query timing and briefly skips retries after repeated failures. No extra attempts or longer time limits."),{exact:true}).waitFor()
    assert.deepEqual(await timing.locator("*").evaluateAll(nodes => nodes.filter(node =>
      node.clientWidth > 1 && node.scrollWidth > node.clientWidth+2 && !node.closest("[aria-hidden=true]"))
      .map(node=>node.innerText)),[],lang+" retry controls")
    const modes = page.locator('[role="dialog"] .mode-buttons button')
    await modes.nth(1).click()
    assert.equal(await modes.nth(1).getAttribute("aria-pressed"),"true")
    await page.locator('[data-rule-panel="protocol"] details[open] input').first().waitFor()
    assert.ok(await modes.evaluateAll(items => items.length === 2 && items.every(el =>
      el.innerText.trim() && el.scrollWidth <= el.clientWidth + 2 && el.getBoundingClientRect().right <= innerWidth
    )),lang+" rule mode switch")
    await details("mode=passive&paired&stages&lang="+lang+(dark ? "&dark&muted" : "&silent"))
    await stages.getByText(local("自动回退次数","Automatic rollbacks"),{exact:true}).waitFor()
    const bars = local("满格","Full bars"), charged = local("已充满","Fully charged")
    assert.ok(bars && charged && bars !== charged,lang+" distinct charge states")
    const expected = [
      ["电量偏低","Low battery"],["电量不足","Battery critical"],["即将耗尽","Almost empty"],
      ["电量耗尽","Empty"],["电量极低","Critical"],["电量低","Low"],["正常","Normal"],
      ["电量适中","Medium"],["电量较高","High"],["电量充足","Good"],["满格","Full bars"],["充电中","Charging"],
      ["已充满","Fully charged"],["满格","Full bars"],["已充满","Fully charged"],["充电中","Charging"],
      ["未充电","Not charging"],
      ["休眠","Asleep"],["离线","Offline"],["设备异常","Device error"],["未知","Unknown"],
      ["暂无读数","No readings"],["0%","0%"],["可能已充满","Likely fully charged"],
      ["等待读数","Waiting for a battery reading"],["上次电量","Last known"],["暂无电量记录","No battery history"],
      ["满格或已充满","Full bars or fully charged"],["区分 0% 和“暂无读数”","Distinguish 0% from no reading"],
      ["该时段暂无记录","No readings in range"],["左耳","Left ear"],["右耳","Right ear"],["充电盒","Case"],
    ].map(([cn,en])=>cn==="0%" ? cn : local(cn,en))
    expected.push("Left")
    assert.ok(expected.every(label=>label?.trim()),lang+" incomplete battery translations")
    assert.deepEqual(await page.evaluate(()=>window.readoutLabels),expected,lang+" battery states")
    assert.deepEqual(await page.evaluate(()=>window.trialMatches),[true,false,true,false,true],lang+" trial references")
    const dialog = page.locator(".device-dialog")
    await dialog.getByText("HID · "+local("已连接","Connected")+" "+bars,{exact:true}).waitFor()
    assert.equal(await dialog.getByText(charged,{exact:true}).count(),1,lang+" one confirmed cell")
    const alertHint = dark
      ? local(...["仅关闭此设备的低电通知，图标仍显示全局档位。","Only this device’s low battery alerts are off. Its icon uses global thresholds."])
      : local(...["全局低电通知已关闭，图标仍会更新。","Low battery notifications are off for all devices. Icons will still update."])
    assert.equal(await page.getByText(alertHint,{exact:true}).count(),1,lang+" muted alerts")
    await page.locator("[data-hid-access]").waitFor()
    await idleStats.getByText(local("其中空闲复查","Of which idle rechecks"),{exact:true}).waitFor()
    const label = i===0 ? "复制脱敏诊断" : labels.find(row => row[0]==="Copy redacted diagnostics")[i-1]
    await button(label).waitFor()
    await page.locator("details summary").first().click()
    assert.equal(await page.locator("details li time").count(),10)
    const status = i===0 ? "仅收到状态" : labels.find(row => row[0]==="Status only")[i-1]
    assert.equal(await page.locator("details li span").nth(1).innerText(),status,lang)
    const clipped = await page.locator('[data-slot="disclosure-body"] *').evaluateAll(items =>
      items.filter(el => el.clientWidth && el.scrollWidth > el.clientWidth+2 && !el.closest('[aria-hidden=true]'))
        .map(el => el.innerText))
    assert.deepEqual(clipped,[],lang+" overflow")
  }
  assert.deepEqual(errors,[])
  console.log("Communication controls, policy round trips, redaction and "+locales.length+" locales passed in light and dark themes.")
} finally {
  await browser?.close()
  await server.close()
}
