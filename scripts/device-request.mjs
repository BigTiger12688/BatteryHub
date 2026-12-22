// Read one public issue as data. Never run issue text or copy free text into comments.
import {execFileSync} from "node:child_process"
import {readFileSync, writeFileSync} from "node:fs"
import {pathToFileURL} from "node:url"

const marker = "<!-- batteryhub-request-v1 -->"
const advice = {
  "needs-info": [
    "需要设备信息。请连接接收器，在托盘「申请设备支持」中选择对应设备，复制信息到原申请。找不到时，请写明连接方式、设备类型和参考读数。一次只填一个型号。",
    "Connect the receiver and use Request device support → Copy info. Edit this issue with one device’s details. If it is missing, describe its connection, type and reference reading."
  ],
  standard: [
    "设备声明了标准电量或电源接口。请先核对 Windows 和 BatteryHub 的读数，说明缺失的部件、单位和连接方式。无需先发送厂商指令。",
    "A standard battery or power collection is present. Compare Windows and BatteryHub, including missing parts, units and connection mode. No vendor command is needed for this check."
  ],
  bluetooth: [
    "请确认是蓝牙直连，说明 Windows 和厂商软件能否显示电量、哪些部件缺失。蓝牙设备无需提供 USB 抓包。",
    "Confirm direct Bluetooth, report what Windows and the vendor app show, and identify missing parts. No USB trace is needed for Bluetooth."
  ],
  listed: [
    "现有驱动匹配该 ID，但不同设备可能共用 ID。请用最新版唤醒设备，说明当前连接模式、固件、实际显示和厂商读数。若仍异常，补充充电前后对照。",
    "A driver matches this ID. IDs can be shared. Wake the device on the latest version and compare connection mode, firmware and readings with the vendor app before and during charging."
  ],
  "pid-add": [
    "接口与现有键盘驱动相符，可评估新增接收器 ID。请核实准确型号、接收器版本及无线模式。候选补丁需要设备持有人试读，对照两次不同读数与充电状态后再确认。",
    "A keyboard driver is a possible match. Confirm the exact model, receiver revision and wireless mode. A candidate patch needs an owner to compare two different readings and charging states on real hardware."
  ],
  "needs-review": [
    "接口不明确、存在冲突或需特殊处理。请补充硬件版本、固件和厂商软件公开链接。先人工核对，不要重放未知指令。",
    "The interface is ambiguous or needs special handling. Add the hardware revision, firmware and a public vendor software link. Do not replay unknown commands."
  ],
  "auto-detect": [
    "接口符合自动识别规则，尚未实测。请先检查「设置 → 设备识别 → 实验性探测」，如愿意可试用并回复实际读数。出现异常请关闭。",
    "A detection rule matches the layout. If comfortable, try experimental detection in Settings, compare readings and turn it off if anything behaves unexpectedly."
  ],
  "needs-capture": [
    "暂未找到可复用的规则。请先说明厂商软件和电量来源。如能读到，请在本机使用「自定义设备」对比两次不同读数，另测插拔充电线。只分享已脱敏的字段变化、协议说明或经验证的配置。没有读数也请说明。",
    "No rule matched. Identify the vendor app and battery source. If available, compare two levels locally in Custom devices and test a charging change separately. Share only sanitized field changes, protocol documentation or a verified profile. Tell us if no reading is available."
  ]
}
advice.vendor = advice["auto-detect"]

function section(text, heading) {
  return text.split(/^### /m).slice(1).find(s => heading.test(s.split("\n")[0]))?.split("\n").slice(1).join("\n").trim() || ""
}
export function parse(body) {
  const text = body.replaceAll("\r", "")
  const info = section(text, /^(?:BatteryHub device info|Device info|设备信息)/i) || (text.includes("### ") ? "" : text)
  const connection = section(text, /^(?:Connection|连接方式)/i) || (!text.includes("### ") && info.split("\n")[1]?.trim()) || ""
  const type = info.match(/^(?:Device type|Type):\s*([a-z]+)\s*$/im)?.[1]?.toLowerCase()
  const revisions = info.match(/^HID release:[^\n]+/gim) || []
  const ambiguous = revisions.length > 1 || revisions.some(line => !/^HID release: [a-f0-9]{4}$/i.test(line))
  const ids = [...info.matchAll(/^\s*(?:VID:PID|IDs)\s+([a-f0-9]{4}):([a-f0-9]{4})\b/gim)]
  const key = ids.length === 1 ? ids[0][1].toUpperCase()+":"+ids[0][2].toUpperCase() : ""
  const [vid,pid] = key.split(":").map(x => parseInt(x,16))
  const layouts = []
  for (const [,index,p,u,a,b,c] of info.matchAll(/\bif(-1|\?|\d{1,3})\s+([a-f0-9]{4}):([a-f0-9]{4})\s+(\d{1,5})\/(\d{1,5})\/(\d{1,5})\b/gi)) {
    const sizes = [Number(a),Number(b),Number(c)]
    if (sizes.some(n => n>65535)) continue
    layouts.push({iface:index==="?"?-1:Number(index),page:parseInt(p,16),usage:parseInt(u,16),sizes})
  }
  const release = revisions.length === 1 && !ambiguous ? parseInt(revisions[0].slice(-4),16) : undefined
  return {key,vid,pid,layouts,release,type,ambiguous,bluetooth:/^(?:Bluetooth|BLE\b|蓝牙|藍牙)/i.test(connection), incomplete:/\+ \d+ more|^if\S+ \w+:\w+ \?/m.test(info)}
}

// Use only the fixed choices in the issue form. Free text never enters the reply.
function preferences(body) {
  const text = body.replaceAll("\r", "")
  const ref = section(text, /^Where can you see the battery level\?/i)
  const testing = section(text, /^Can you test on the device\?/i)
  return {
    noReading: /^No reading found \/ 暂未找到$/.test(ref),
    limited: /^(I can provide observations only|Not available) \//.test(testing),
    unavailable: /^Not available \//.test(testing),
    vendor: ref.includes("Vendor app or website / 厂商软件或网页")
  }
}

export function classify(body) {
  return {...protocol(body), ...preferences(body)}
}

// Match reviewed profiles by hardware revision and collection before proposing
// a native binding. A shared VID:PID by itself is not evidence of support.
export function libraryStatus(data, rules) {
  const hex = value => typeof value === "number" ? value : parseInt(value,16)
  const matches = rules.filter(({profile}) => profile &&
    hex(profile.source.vid) === data.vid && hex(profile.source.pid) === data.pid)
  if (!matches.length) return null
  return matches.some(({profile:{source:s},release}) => release === data.release &&
    data.layouts.some(c => c.page === hex(s.usagePage) && c.usage === hex(s.usage) &&
      c.sizes[s.type === "input" ? 0 : 2] === s.length)) ? "listed" : "needs-review"
}

function protocol(body) {
  const data = parse(body)
  const {key, vid, pid, layouts, bluetooth, incomplete} = data
  if (bluetooth) return {key:"",status:"bluetooth",drivers:[]}
  if (!key || !layouts.length) return {key,status:"needs-info",drivers:[]}
  if (data.ambiguous) return {key,status:"needs-review",drivers:[]}
  const status = libraryStatus(data, JSON.parse(readFileSync("device-library/library.json","utf8")).rules)
  if (status) return {key,status,drivers:[]}
  const result = JSON.parse(execFileSync("target/debug/examples/device_request.exe",[],{
    input:JSON.stringify({vid,pid,layouts}),encoding:"utf8",timeout:10000
  }))
  if (incomplete && ["pid-add","auto-detect","vendor"].includes(result.status)) result.status="needs-review"
  if (result.status==="pid-add") {
    const matches=layouts.filter(x=>candidate(result.drivers[0],x))
    if ((data.type && !["keyboard","other"].includes(data.type)) || matches.length!==1 || matches[0].iface<0 || matches[0].iface>255) result.status="needs-review"
  }
  return {key,...result}
}
function candidate(driver,c) {
  const [i,o,f]=c.sizes
  return driver==="SONiX" ? c.page===0xFF60 && c.usage===97 && i===33 && o===33 && !f :
    driver==="BY" && [0xFF02,0xFF04].includes(c.page) && c.usage===2 && i>=20 && i<=1024 && o>=20 && o<=1024
}

// Generate a reviewable diff only. No user text enters code, no files in the
// source tree are modified and the workflow never executes proposed changes.
export function candidatePatch(body) {
  const {status,key,drivers}=classify(body)
  if (status!=="pid-add") throw Error("No unique candidate for this request")
  const id=key.split(":").map(v=>"0x"+v).join(", ")
  const driver=drivers[0]
  const {iface,page,sizes}=parse(body).layouts.find(c=>candidate(driver,c))
  const file=driver==="SONiX" ? "device-library/library.json" : "src/hid/receivers.rs"
  const lines=readFileSync(file,"utf8").split(/\r?\n/)
  const diff=["--- a/"+file,"+++ b/"+file]
  let added=0
  function before(anchor,extra) {
    const at=lines.indexOf(anchor)
    if (at<3 || at!==lines.lastIndexOf(anchor)) throw Error("Driver changed: check insertion point")
    const start=at-2
    diff.push("@@ -"+start+",6 +"+(start+added)+","+(6+extra.length)+" @@",
      ...lines.slice(at-3,at).map(x=>" "+x),...extra.map(x=>"+"+x),...lines.slice(at,at+3).map(x=>" "+x))
    added+=extra.length
  }
  if (driver==="SONiX") {
    const row = {driver:{interface:iface,type:"Sonix"},name:"SONiX",product:key}
    const anchor = lines.find(line=>line.includes('"product":') && JSON.parse(line.trim().replace(/,$/,"")).product>key)
    if (!anchor) throw Error("Check library insertion point")
    before(anchor,["    "+JSON.stringify(row)+","])
  } else {
    before("            | (0x38A6, 1)",["            | ("+id+")"])
    before("        (0x3554 | 0x41E4, _, (0xFF02 | 0xFF04, 2))",[
      "        ("+id+", (0x"+page.toString(16).toUpperCase()+", 2))",
      "            if iface == "+iface+" && (i, o, f) == ("+sizes.join(", ")+") =>",
      "        {","            by_poll(api, info, key)","        }"
    ])
  }
  return diff.join("\n")+"\n"
}
export function writeCandidate(body) {
  writeFileSync("candidate.patch",candidatePatch(body),{flag:"wx"})
}

export function response(result, related=[]) {
  const {key,status,drivers}=result
  const label=key && "device:"+key.replace(":","-").toLowerCase()
  const labels=["device-request","status:"+status,label].filter(Boolean)
  const {noReading,limited,unavailable,vendor}=result
  let guidance=advice[status]
  if (status==="needs-capture") {
    if (noReading) guidance=[
      "当前没有独立电量对照。请提供公开的产品说明或固件资料，说明指示灯能否区分电量档位。没有对照时先保留申请，无需抓包或猜测百分比。",
      "There is no independent reading yet. Public product or firmware documentation and any battery LED patterns can help. Keep this request open without capturing traffic or guessing a percentage."
    ]
    else if (limited) guidance=[
      "已记录该型号。可在原帖补充各部件实际显示的单位、状态及读数来源，等待其他持有同款设备的用户试读。",
      "Model recorded. Observations about each part, its units and the source of the reading are welcome. Another owner can test a candidate."
    ]
    else if (vendor) guidance=[
      "请在同一连接方式下打开厂商电量页，在「自定义设备」授权 AI 观察对应接口。每轮只变一个部件或状态，保留一轮新读数复核。只回复单位、变化和脱敏后的结果。",
      "Open the vendor battery page in the same connection mode. In Custom devices, authorize AI observation of that interface. Vary one part or state per round and reserve a new reading for verification. Reply only with units, changes and sanitized results."
    ]
  }
  if (unavailable && status!=="needs-info") guidance=[
    "已记录申请，等待同款设备持有人协助核实。暂时无需试读。",
    "Request recorded. Another owner can help verify this model. No testing is requested from you."
  ]
  const heading=[key,...drivers].filter(Boolean).join(" · ")
  const links=related.filter(Number.isSafeInteger).slice(0,8).map(n=>"#"+n).join(", ")
  return {labels,body:[marker,"**BatteryHub · 设备申请初审 / Device request review** "+heading,
    ...guidance, links && "同 ID 申请 / Same ID: "+links,
    "请勿上传完整抓包、日志、序列号或密钥。 / Keep raw captures, full logs, serial numbers and keys private.",
    !limited && !noReading && !["bluetooth","standard","needs-info","listed"].includes(status) && "收到维护者提供的 JSON 后，在「申请设备支持 → 试用候选配置」中试读并在此回复。 / When you receive a JSON profile, use Request device support → Try a proposed profile and reply here with the test report.",
    "[说明 / Guide](https://github.com/BigTiger12688/BatteryHub/blob/main/.github/DEVICE_REQUESTS.md) · 修改原申请可重新分析 / Edit the issue to recheck."
  ].filter(Boolean).join("\n\n")}
}

export async function triage({github,context}) {
  const {owner,repo}=context.repo
  const issue_number=context.issue.number
  const args={owner,repo,issue_number}
  const api=github.rest.issues
  const {data:issue}=await api.get(args)
  if (!issue.labels.some(l=>l.name==="device-request") || issue.pull_request || issue.state!=="open") return
  const result=classify(issue.body||"")
  const {labels}=response(result)
  for (const name of labels) {
    if (issue.labels.some(l=>l.name===name)) continue
    try {await api.createLabel({owner,repo,name,color:"515151"})}
    catch(e) {if(e.status!==422) throw e}
  }
  await api.addLabels({...args,labels})
  for (const {name} of issue.labels) {
    if ((/^device:[a-f0-9]{4}-[a-f0-9]{4}$/i.test(name) || Object.hasOwn(advice,name.replace(/^status:/,"")) && name.startsWith("status:")) && !labels.includes(name)) {
      await api.removeLabel({...args,name})
    }
  }
  const related=result.key ? (await api.listForRepo({owner,repo,labels:labels.at(-1),state:"all",per_page:12})).data
    .filter(item=>!item.pull_request && item.number!==issue_number).map(item=>item.number) : []
  const {body}=response(result,related)
  const comments=await github.paginate(api.listComments,{...args,per_page:100})
  const old=comments.find(c=>c.user?.login==="github-actions[bot]" && c.body?.startsWith(marker))
  if (!old) await api.createComment({...args,body})
  else if (old.body!==body) await api.updateComment({owner,repo,comment_id:old.id,body})
  if (result.key && ["[Device]","Device support request"].includes(issue.title.trim())) {
    await api.update({...args,title:"[Device] "+result.key})
  }
  return result
}

if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const body=readFileSync(process.argv[2],"utf8")
  const result=classify(body)
  console.log(JSON.stringify(result))
  console.log(response(result).body)
}
