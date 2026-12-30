import {document as deviceLibrary} from "./library.mjs"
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
  "shared-id": [
    "**可能共用硬件编号，待人工核对。** 不同型号可以共用同一接收器。维护者会核对产品名、配对设备和电量回包的识别条件。",
    "**Possible shared ID.** Several models may use the same receiver. A maintainer will check the product name, paired device and battery report format."
  ],
  "id-only": [
    "**仅编号吻合，支持情况待确认。** 请说明是设备完全不出现、某个部件缺失，还是读数异常。保留当前连接方式和完整接口信息，便于维护者核对协议。",
    "**ID match only.** Support is unconfirmed. Tell us whether the device is missing, a component is absent or the reading is incorrect. Include the connection mode and full interface list."
  ],
  "layout-mismatch": [
    "**编号相同，接口或硬件版本不符。** 请核对选中的接收器和连接方式，保留 HID release、接口号、Usage Page、Usage 和三种报告长度。可能需要适配另一种硬件版本。",
    "**Same ID, different interface or revision.** Check the receiver and connection mode. Include HID release, interface numbers, usage pages, usages and all three report lengths. This may be a hardware variant."
  ],
  "layout-match": [
    "**接口吻合，仍待实测。** 请说明设备总览是否出现该型号。若有读数，请用同一连接方式对照厂商读数和充电状态。接口吻合无法确认协议或电量解析正确。",
    "**Interface match, awaiting verification.** Does the model appear on the dashboard? If it does, compare readings and charging state in the same connection mode. Matching descriptors do not verify the protocol or battery decoding."
  ],
  "model-review": [
    "**型号或设备类型待核对。** 请分别注明设备上的型号、Windows 显示的接收器产品名及实际设备类型。相同的编号和接口也可能对应不同产品。",
    "**Model or device type needs review.** Include the model printed on the device, the Windows receiver product name and the device type. Different products can have identical IDs and interfaces."
  ],
  "pid-add": [
    "接口与现有键盘驱动相符，可评估新增接收器 ID。请核实准确型号、接收器版本及无线模式。候选补丁需要设备持有人试读，对照两次不同读数与充电状态后再确认。",
    "A keyboard driver is a possible match. Confirm the exact model, receiver revision and wireless mode. A candidate patch needs an owner to compare two different readings and charging states on real hardware."
  ],
  "info-received": [
    "已收到申请人在回复中补充的接口信息，等待维护者核对。无需重复提交。若希望重新自动分析，请在原申请中更新设备信息。",
    "We received the interface details in your reply for manual review. No need to resubmit. To rerun automatic matching, update the device information in the original issue."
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
advice.vendor = [
  "接口与同厂商的一条规则相符。还需核对产品名和实际回包，暂时无法确认型号支持情况。请注明接收器产品名，以及 Windows 或厂商软件能否显示电量。",
  "The interface matches a rule from the same vendor. The model and battery reports still need verification. Include the receiver name and whether Windows or the vendor app shows a battery level."
]

function section(text, heading) {
  return text.split(/^### /m).slice(1).find(s => heading.test(s.split("\n")[0]))?.split("\n").slice(1).join("\n").trim() || ""
}
export function parse(body) {
  const text = body.replaceAll("\r", "")
  const info = section(text, /^(?:BatteryHub device info|Device info|设备信息)/i) || (text.includes("### ") ? "" : text)
  const connection = section(text, /^(?:Connection|连接方式)/i) || (!text.includes("### ") && info.split("\n")[1]?.trim()) || ""
  const model = section(text, /^(?:Brand and exact model|品牌和完整型号)/i)
  const types = [...info.matchAll(/^(?:Device type|Type):[ \t]*([a-z]+)[ \t]*$/gim)]
  const type = types[0]?.[1].toLowerCase()
  const revisions = info.match(/^HID release:[^\n]*/gim) || []
  const products = [...info.matchAll(/^(?:HID|USB) product:[ \t]*(.*)$/gim)].map(m=>m[1].trim()).filter(Boolean)
  const ambiguous = types.length > 1 || products.length > 1 || revisions.length > 1 || revisions.some(line => !/^HID release: [a-f0-9]{4}$/i.test(line))
  const ids = info.match(/^[ \t]*(?:VID:PID|IDs)\b[^\n]*/gim) || []
  const key = ids.length===1 ? ids[0].trim().match(/^(?:VID:PID|IDs)\s+([a-f0-9]{4}:[a-f0-9]{4})$/i)?.[1].toUpperCase() || "" : ""
  const [vid,pid] = key.split(":").map(x => parseInt(x,16))
  const layouts = []
  let incomplete = /\+ \d+ more|\bif\S+\s+\w+:\w+\s+\?|^HID scope:\s*incomplete\b/im.test(info)
  for (const [,index,p,u,a,b,c,col] of info.matchAll(/\bif(-1|\?|\d{1,3})\s+([a-f0-9]{4}):([a-f0-9]{4})\s+(\d{1,5})\/(\d{1,5})\/(\d{1,5})\b(?:[ \t]+col([a-f0-9]{2})\b)?/gi)) {
    const sizes = [Number(a),Number(b),Number(c)]
    if (sizes.some(n => n>65535)) { incomplete=true; continue }
    if (index==="?" || Number(index)<0 || Number(index)>255) incomplete=true
    layouts.push({iface:index==="?"?-1:Number(index),page:parseInt(p,16),usage:parseInt(u,16),sizes,...(col && {col:col.toLowerCase()})})
  }
  if ((info.match(/\bif(?:-?\d+|\?)(?=\s)/gi)||[]).length!==layouts.length) incomplete=true
  const release = revisions.length === 1 && !ambiguous ? parseInt(revisions[0].slice(-4),16) : undefined
  const productProvided = /(?:HID product|USB product|product string|产品串|产品名称|接收器产品名)[ \t]*(?:[：:]|是|为|is)[ \t]*\S/i.test(text)
  const product = products[0] || ""
  const singleForm = [/^(Brand and exact model|品牌和完整型号)/i,/^(Connection|连接方式)/i,
    /^(BatteryHub device info|Device info|设备信息)/i,/^Can you test on the device\?/i,
    /^Where can you see the battery level\?/i].every(pattern=>
    text.split(/^### /m).slice(1).filter(s=>pattern.test(s.split("\n")[0])).length===1)
  return {key,vid,pid,layouts,release,type,model,productProvided,product,connection,singleForm,ambiguous,bluetooth:/^(?:Bluetooth|BLE\b|蓝牙|藍牙)/i.test(connection),incomplete}
}

// Use only the fixed choices in the issue form. Free text never enters the reply.
function preferences(body) {
  const text = body.replaceAll("\r", "")
  const ref = section(text, /^Where can you see the battery level\?/i)
  const testing = section(text, /^Can you test on the device\?/i)
  return {
    willing: testing==="Yes, I can try a profile and compare readings / 可以试用配置并对照读数",
    reference: !!ref && !ref.includes("No reading found") && ref.split(", ").every(value=>
      ["Windows","Vendor app or website / 厂商软件或网页","Device screen or LEDs / 设备屏幕或指示灯","Another tool / 其他工具"].includes(value)),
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
  if (matches.length > 1 || rules.some(r=>!r.profile && (r.product ?? r.id)===data.key)) return "shared-id"
  if (data.incomplete || data.release===undefined) return "needs-info"
  const {profile,release}=matches[0]
  if (data.release!==release) return "layout-mismatch"
  const s=profile.source
  const layouts=data.layouts.filter(c => c.page === hex(s.usagePage) && c.usage === hex(s.usage) &&
    c.sizes[s.type === "input" ? 0 : 2] === s.length &&
    (s.query?.type!=="output" || c.sizes[1]===s.query.bytes?.length))
  if (layouts.length>1) return "needs-review"
  if (!layouts.length) return "layout-mismatch"
  return modelConflict(data,profile.kind) ? "model-review" : "layout-match"
}

// Use the declared physical type, never guess it from composite HID usages.
// Model text can only downgrade a suggestion. It never enters a reply or patch.
function modelConflict(data,kind,name) {
  if (kind && kind!=="other" && data.type && data.type!=="other" && data.type!==kind) return true
  if (!name || !data.model) return false
  // Translate a connection suffix only. Keep the actual model (including
  // Max/Pro/+, generation and revision) as well as wired vs wireless.
  const clean=s=>s.normalize("NFKC").toLowerCase()
    .replace(/(?:无线|無線)版(?=$|[^\p{L}\p{N}+])/gu," wireless")
    .replace(/(?:有线|有線)版(?=$|[^\p{L}\p{N}+])/gu," wired")
    .replace(/[^\p{L}\p{N}+]+/gu," ").trim()
  const expected=clean(name)
  return !(" "+clean(data.model)+" ").includes(" "+expected+" ")
}

// A channel with a Windows collection selector needs the public "colNN"
// hint as well as the interface and usage. Never infer a collection from
// its position in the report or treat a match as a verified battery level.
function channelLayout({layouts}, binding) {
  const cfg=binding?.config, radio=cfg?.radio
  if (radio?.mode!=="channels" || radio.channels.length!==1 ||
      cfg.flows?.length || cfg.endpoints?.length || cfg.wireless) return "id-only"
  const [ch]=radio.channels
  const col=/^&col([a-f0-9]{2})#$/i.exec(ch.collectionPath)?.[1].toLowerCase()
  const usage=binding.templates?.[ch.template]?.collection
  if (!col || !/^[a-f0-9]{4}:[a-f0-9]{4}$/i.test(usage)) return "id-only"
  const [page,use]=usage.split(":").map(n=>parseInt(n,16))
  const candidates=layouts.filter(row=>(ch.interface<0 || row.iface===ch.interface) &&
    row.page>=radio.minPage && row.sizes[0]>=radio.minInput && row.sizes[1]>=radio.minOutput)
  if (candidates.some(c=>!c.col)) return "id-only"
  const matches=candidates.filter(c=>c.col===col)
  if (matches.length>1) return "needs-review"
  if (!matches.length) return "layout-mismatch"
  return matches[0].page===page && matches[0].usage===use ? "layout-match" : "needs-review"
}

function nativeConflict(data,binding,kind) {
  if (!binding) return modelConflict(data,kind)
  const driver=binding.driver?.type
  // Many adapter titles only describe a protocol family and its VID:PID.
  const generic=["Sonix","Logitech","RazerMouse","RazerKeyboard"].includes(driver)
    || !driver && (!/\d/.test(binding.name) || binding.name.toUpperCase().includes(data.key))
  return modelConflict(data,kind,generic ? null : binding.name)
}

// The library can be newer than the cached descriptor classifier. Never
// promote a receiver layout to a model match if identity comes from a reply.
function replyIdentifiesProduct(binding) {
  return binding?.config?.flows?.some(f=>f.modelAt || f.modelWord || f.identify ||
    f.identityFrom!=null || f.identityNames?.length || f.bus || f.slotTable)
}

const templates = {SONiX:"342D:E479", BY:"41E4:2001"}
// Only a complete product name can rule out a receiver. Never echo it,
// use it to opt in to a query, or let it enter a generated patch.
function excludedProduct(binding, product) {
  const cfg=binding?.config
  if (!product || !cfg?.endpoints?.length || cfg.flows?.length || cfg.wireless || cfg.radio) return false
  return cfg.endpoints.every(e=>e.exclude?.some(value=>value.toLowerCase()===product.toLowerCase()))
}

let cachedRules
function protocol(body) {
  const data = parse(body)
  const {key, vid, pid, layouts, bluetooth, incomplete} = data
  if (bluetooth) return {key:"",status:"bluetooth",drivers:[]}
  if (!key || !layouts.length) return {key,status:"needs-info",drivers:[]}
  if (data.ambiguous) return {key,status:"needs-review",drivers:[]}
  const rules = cachedRules ??= JSON.parse(deviceLibrary()).rules
  const binding=rules.find(r=>!r.profile && (r.product ?? r.id)===key)
  const paired=replyIdentifiesProduct(binding)
  const profileStatus = libraryStatus(data,rules)
  const {kind,...result} = JSON.parse(execFileSync("target/debug/examples/device_request.exe",[],{
    input:JSON.stringify({vid,pid,layouts,release:data.release}),encoding:"utf8",timeout:10000
  }))
  if (result.status==="shared-id" || paired || profileStatus==="shared-id" ||
      (profileStatus && ["layout-match","layout-mismatch","id-only"].includes(result.status))) {
    const missing=[]
    if (!data.model) missing.push(["设备完整型号","exact model"])
    if (!data.productProvided && (!paired || binding.config.flows.some(f=>f.requireName || f.excludeName || f.aliases?.length || f.prefer)))
      missing.push(["Windows 接收器产品名（HID product）","Windows receiver name (HID product)"])
    if (data.release===undefined) missing.push(["HID release","HID release"])
    if (incomplete) missing.push(["完整接口表","complete interface list"])
    return {key,status:"shared-id",drivers:[],missing,paired}
  }
  if (profileStatus && result.status!=="needs-review") return {key,status:profileStatus,drivers:[]}
  if (incomplete && ["layout-match","layout-mismatch","id-only"].includes(result.status)) result.status="needs-info"
  if (result.status==="id-only") result.status=channelLayout(data,binding)
  // A vendor collection may belong to a completely unrelated peripheral.
  // Do not reject vendor-only pads or assume they all use a particular ID.
  if (result.status==="needs-capture" && data.type==="gamepad" && !incomplete &&
      layouts.every(c=>c.page>=0xff00)) result.checkReceiver=true
  if (["layout-match","id-only"].includes(result.status) && excludedProduct(binding,data.product))
    return {key,status:"model-review",drivers:[],excluded:true}
  if (["layout-match","id-only"].includes(result.status) && nativeConflict(data,binding,kind))
    result.status="model-review"
  if (result.status==="id-only" && binding?.config?.flows?.some(f=>f.descriptor))
    result.reportCheck=true
  if (incomplete && ["pid-add","auto-detect","vendor"].includes(result.status)) result.status="needs-review"
  if (result.status==="auto-detect") {
    // Similar vendor collections can use different commands on mice and keyboards.
    const rule=rules.find(r=>r.id==="auto:"+result.drivers[0])
    if (modelConflict(data,rule?.config?.wireless?.discovery?.kind))
      return {key,status:"model-review",drivers:[],typeConflict:true}
  }
  if (result.status==="pid-add") {
    const template=rules.find(r=>(r.product ?? r.id)===templates[result.drivers[0]])
    if (!template) return {key,status:"needs-review",drivers:[]}
    if (excludedProduct(template,data.product))
      return {key,status:"model-review",drivers:[],excluded:true}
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
  const driver=drivers[0]
  const {iface,page,sizes}=parse(body).layouts.find(c=>candidate(driver,c))
  const path="device-library/rules/"+key.replace(":","-")+".json"
  // Clone the reviewed transaction, never interpolate issue text into code.
  const base=templates[driver].replace(":","-")
  const rule=JSON.parse(readFileSync("device-library/rules/"+base+".json","utf8"))
  if(driver==="SONiX"){
    rule.product=key
    // A new VID:PID can share this protocol without sharing the donor model.
    rule.name="SONiX · "+key
    rule.driver.interface=iface
    for(const endpoint of rule.config.endpoints) endpoint.interface=iface
  }else{
    rule.id=key
    rule.name="Receiver · "+key
    const [flow]=rule.config.flows
    flow.key="hid:"+key
    flow.name="Wireless keyboard"
    flow.pages=[page]
    flow.interface=iface
    flow.sizes=sizes.map((n,i)=>[i,n,n])
  }
  const row=JSON.stringify(rule,null,2).split("\n")
  return ["--- /dev/null","+++ b/"+path,"@@ -0,0 +1,"+row.length+" @@",...row.map(line=>"+"+line),""].join("\n")
}
export function writeCandidate(body) {
  writeFileSync("candidate.patch",candidatePatch(body),{flag:"wx"})
}

export function response(result, related=[]) {
  const {key,status,drivers}=result
  const label=key && "device:"+key.replace(":","-").toLowerCase()
  const next = status!=="needs-capture" ? status :
    result.limited ? "awaiting-tester" : result.noReading ? "needs-reference" : status
  const labels=["device-request","status:"+next,label].filter(Boolean)
  const {noReading,limited,unavailable,vendor}=result
  let guidance=advice[status]
  if (result.excluded) guidance=[
    "这条规则已排除你填写的接收器产品名。维护者会单独核对这一硬件版本，暂不建议套用同接口的配置。无需重复提交。",
    "The receiver name you supplied is excluded by the rule. A maintainer will check this revision separately. Please leave the existing profile unchanged. No need to resubmit."
  ]
  if (status==="id-only" && result.reportCheck) guidance=[
    "已收到型号和接口信息。设备库中的候选规则还需核对收发报告编号，单凭接口表无法确认能否读取电量。维护者会先核对适用版本和试读方式，无需重复提交。",
    "We have the model and interface details. The candidate rule also checks input and output report IDs. The interface list alone cannot confirm a battery reading. A maintainer will check which build and test steps apply. No need to resubmit."
  ]
  if (result.typeConflict) guidance=[
    "接口布局与另一类设备的规则相似，暂不建议开启实验性探测。请确认使用的是接收器还是数据线。如有独立的电量或充电指示，请注明来源。没有对照读数也可以保留申请，等待人工核对。",
    "This layout matches a rule for a different device type. Leave experimental detection off for now. Please confirm whether you used a receiver or a cable and mention any independent battery or charging indicator. We can review the request even without a reference reading."
  ]
  if (status==="shared-id") {
    const {missing=[]}=result
    guidance=missing.length ? [
      guidance[0]+" 如能查到，请补充"+missing.map(x=>x[0]).join("、")+"。",
      guidance[1]+" If available, please add the "+missing.map(x=>x[1]).join(", ")+"."
    ] : result.paired ? [
      guidance[0]+" 型号和接口信息已收到。接收器编号和接口吻合仍需核对实际配对设备，无需重复提交。",
      guidance[1]+" We have the model and interface details. The receiver alone cannot confirm the paired model. No need to resubmit."
    ] : [
      guidance[0]+" 已有型号、产品名、硬件版本及接口信息，无需重复提交。",
      guidance[1]+" Model, product name, revision and interfaces are already included."
    ]
  }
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
      "请先在相同连接方式下对照厂商软件和 BatteryHub。请回复软件名、两个读数和充电状态。保留一次新读数复核。无需先安装抓包驱动。",
      "Compare the same connection in the vendor app and BatteryHub. Share the app name, both readings and charging state, and reserve a new reading for verification. No capture driver needed."
    ]
  }
  if (limited && !unavailable && ["auto-detect","vendor","pid-add"].includes(status)) guidance=[
    "如方便，只需补充电量来源和实际显示内容，无需试读或开启实验性探测。",
    "Observations are enough. Share the source and displayed value if available. No trial or experimental detection needed."
  ]
  if (result.checkReceiver && !limited) guidance=[
    "这里只看到厂商接口。请先拔下手柄接收器并重新扫描，确认选中的设备会随接收器消失。若没有变化，请插回后选择新出现的设备，并注明手柄连接模式和厂商软件名称。找不到新设备时也可直接说明，无需抓包。",
    "Only vendor interfaces appear here. Unplug the controller receiver and rescan to see which entry disappears. If this one stays, reconnect the receiver and select the entry that returns. Include the controller mode and vendor app name. If nothing appears, let us know. No capture needed."
  ]
  if (unavailable) guidance=[
    ...(["shared-id","layout-mismatch","model-review","id-only","needs-info"].includes(status) ? guidance : []),
    "已记录申请，等待同款设备持有人协助核实。暂时无需试读。",
    "Request recorded. Another owner can help verify this model. No testing is requested from you."
  ]
  if (status==="duplicate-review") guidance=[
    "同一账号已经提交过相同的申请 #"+result.duplicate+"。请在原帖补充进展。如果是另一台设备，请修改本帖注明区别，维护者会核对。",
    "This appears to repeat #"+result.duplicate+". Add updates there, or edit this request to explain what differs. A maintainer will review it."
  ]
  if (status==="awaiting-hardware-test") guidance=[
    "已进入实机验证阶段。请以维护者在本帖的说明为准。暂时无法协助的申请人无需操作。",
    "Awaiting hardware feedback. Follow the maintainer’s instructions in this thread. Participation is optional."
  ]
  if (status==="awaiting-merge") guidance=[
    "修复已提交，等待合并。合并后还需确认所用版本是否包含修复。",
    "A fix is awaiting merge. Check the version you use for availability."
  ]
  const heading=[key,...drivers].filter(Boolean).join(" · ")
  const links=related.filter(Number.isSafeInteger).slice(0,8).map(n=>"#"+n).join(", ")
  return {labels,body:[marker,"**BatteryHub · 设备申请初审 / Device request review** "+heading,
    ...guidance,
    result.trialComment && "[查看维护者的试读说明 / Maintainer’s trial instructions](#issuecomment-"+result.trialComment+")",
    links && "同编号申请，型号可能不同 / Same ID, possibly different models: "+links,
    "请勿上传完整抓包、日志、序列号或密钥。 / Keep raw captures, full logs, serial numbers and keys private.",
    !limited && !noReading && ["pid-add","needs-capture","auto-detect","vendor"].includes(status) && "收到维护者提供的试读 JSON 后，请在「申请设备支持 → 试用候选配置」中试读。 / When you receive a trial JSON, use Request device support → Try a proposed profile.",
    !unavailable && !limited && (["standard","layout-match","awaiting-hardware-test"].includes(status) ||
      !noReading && ["pid-add","needs-capture","auto-detect","vendor"].includes(status)) &&
      "**试完请回到本帖留言，成功或失败都很有帮助。** 能读到时请写下电量、对照读数和充电状态，读不到时说说停在哪一步即可。\n\n**After testing, please come back to this issue even if everything worked.** Share the battery level, reference value and charging state, or tell us where the test stopped.",
    "[说明 / Guide](https://github.com/BigTiger12688/BatteryHub/blob/main/.github/DEVICE_REQUESTS.md) · 修改原申请可重新分析 / Edit the issue to recheck."
  ].filter(Boolean).join("\n\n")}
}

const managed = new Set([...Object.keys(advice), "listed", "duplicate-review", "awaiting-tester", "needs-reference", "needs-more-tests", "trial-failed"])
const feedbackLabel = "feedback-received"
const lifecycle = ["awaiting-merge", "awaiting-hardware-test"]
const has = (issue, name) => issue.labels.some(l => l.name === name)
const hardwareLabel = key => "device:" + key.replace(":", "-").toLowerCase()

// Only link to older open requests. Sharing a VID:PID alone is never a duplicate.
export function duplicateOf(issue, previous) {
  const data=parse(issue.body || "")
  const clean = text => text?.replaceAll("\r","").trim()
  if (!issue.user?.id || !data.key || !data.model || data.bluetooth || data.incomplete ||
      data.ambiguous || !data.layouts.length || data.release === undefined) return
  return previous.filter(p => Number.isSafeInteger(p.number) && p.number < issue.number && !p.pull_request &&
    p.state === "open" && p.user?.id === issue.user.id && clean(p.title) === clean(issue.title) &&
    clean(p.body) === clean(issue.body)).sort((a,b) => a.number-b.number)[0]?.number
}

// A matching filename in the owner's reply identifies the trial to follow up.
// A receipt is a review flag only. It does not verify accuracy or enable a rule.
export function trialFeedback(issue, comments, owner) {
  const data = parse(issue.body || "")
  if (!data.key || data.release === undefined || data.ambiguous || data.bluetooth ||
      !has(issue,hardwareLabel(data.key))) return false
  const pattern = new RegExp("BatteryHub-"+issue.number+"-([a-f0-9]{16})\\.json\\b","i")
  const trial = comments.filter(c => c.user?.login === owner && pattern.test(c.body)).at(-1)
  if (!trial) return false
  const prefix = trial.body.match(pattern)[1].toLowerCase()
  return comments.some(c => {
    if (!c.user || c.user.type !== "User" || c.user.login === owner || c.id <= trial.id) return false
    const block = c.body?.match(/^```json[ \t]*\r?\n([\s\S]+?)\r?\n```[ \t]*\r?$/im)
    if (!block) return false
    let r
    try { r=JSON.parse(block[1]) } catch { return false }
    if (r?.trial !== 1 || r.issue !== issue.number || r.device !== data.key ||
        typeof r.fingerprint !== "string" || !/^[a-f0-9]{64}$/.test(r.fingerprint) ||
        !r.fingerprint.startsWith(prefix) || !Array.isArray(r.samples) ||
        !r.samples.length || r.samples.length > 32) return false
    return r.samples.every(s => s?.verdict === "failed" ? typeof s.failure === "string" && !!s.failure :
      ["match","mismatch","unknown"].includes(s?.verdict) && s.release === data.release &&
      Array.isArray(s.cells) && s.cells.length > 0 && s.cells.length <= 8 &&
      s.cells.every(cell => typeof cell?.online === "boolean" && typeof cell.charging === "boolean"))
  })
}

// Keep the exact trial list separate from issue data. Remove an entry once
// its query is bundled so subsequent requests use the regular library path.
const automaticTrials=Object.freeze({})
// The form is authoritative for protocol detection, approval and every trial.
// A reply can route an incomplete request to a maintainer. Extract only the
// reporter's unquoted hardware ID, never combine layouts across comments.
function supplementalInfo(issue, comments, original) {
  if (!Number.isSafeInteger(issue.user?.id)) return
  const keys=new Set()
  for (const comment of comments) {
    if (comment.user?.id!==issue.user.id || !comment.body) continue
    const text=comment.body.replaceAll("\r","").split(/^[ \t]*(?:>|-{2,} *Original Message)/im,1)[0]
    if (!/^HID: interface usagePage:usage input\/output\/feature[ \t]*$/im.test(text)) continue
    const d=parse(text)
    if (d.key && !d.ambiguous && !d.incomplete && !d.bluetooth && d.layouts.length) keys.add(d.key)
  }
  if (!keys.size) return
  if (original) keys.add(original)
  return {key:keys.size===1?[...keys][0]:"",status:"info-received",drivers:[]}
}

export async function triage({github,context,light=false,trials=false,store,templates=automaticTrials}) {
  const {owner,repo}=context.repo
  const issue_number=context.eventName==="workflow_dispatch" ? Number(context.payload.inputs.issue) : context.issue.number
  if (!Number.isSafeInteger(issue_number) || issue_number<1) throw Error("Invalid issue number")
  const args={owner,repo,issue_number}
  const api=github.rest.issues
  const {data:issue}=await api.get(args)
  if (!has(issue,"device-request") || issue.pull_request || issue.state!=="open" || has(issue,"duplicate")) return
  const source=issue.body||""
  const data=parse(source)
  const stage=lifecycle.find(x=>has(issue,"status:"+x))
  const feedback=context.eventName==="issue_comment"
  const automatic=has(issue,"trial:managed")
  if (has(issue,"trial:hold") || has(issue,"status:awaiting-release")) return
  const previousInfo=has(issue,"status:info-received")
  const missingLayout=!automatic && !data.bluetooth && !data.ambiguous && !data.layouts.length
  const canComplete=missingLayout && !stage && (has(issue,"status:needs-info") || previousInfo)
  if (feedback && !automatic && stage!=="awaiting-hardware-test" && !canComplete) return
  if (light && trials && (automatic || (feedback && !missingLayout && templates[data.key] && !data.bluetooth))) return {native:true}
  const listComments=()=>github.paginate(api.listComments,{...args,per_page:100})
  const replies=missingLayout ? await listComments() : undefined
  const supplement=replies && supplementalInfo(issue,replies,data.key)
  if (feedback && canComplete && !supplement && !previousInfo) return
  const key=data.bluetooth ? "" : data.key || supplement?.key || ""
  let result, links=[]
  if (stage || automatic) {
    // A maintainer has taken over. Never restore experimental or capture advice.
    result={key,status:stage,drivers:[],...preferences(source)}
  } else if (supplement) {
    result=supplement
  } else {
    if (key && issue.user?.id) {
      const previous=(await api.listForRepo({owner,repo,creator:issue.user.login,labels:"device-request",
        state:"open",per_page:50})).data
      const duplicate=duplicateOf(issue,previous)
      if (duplicate) result={key,status:"duplicate-review",drivers:[],duplicate}
    }
    if (!result && light && key && data.layouts.length && !data.ambiguous) return {native:true}
    result ??= classify(source)
    if (key && !result.duplicate) {
      links=(await api.listForRepo({owner,repo,labels:hardwareLabel(key),state:"all",per_page:25})).data
        .filter(item=>!item.pull_request && item.number!==issue_number && item.state_reason!=="duplicate")
        .map(item=>item.number)
    }
  }
  const comments=replies ?? await listComments()
  let offered
  if ((stage==="awaiting-hardware-test" || automatic) && key && has(issue,hardwareLabel(key))) {
    offered=comments.filter(c=>c.user?.login===owner &&
      new RegExp("BatteryHub-"+issue_number+"-[a-f0-9]{16}\\.json\\b","i").test(c.body)).at(-1)
    if (Number.isSafeInteger(offered?.id)) result.trialComment=offered.id
  }
  const old=comments.find(c=>c.user?.login==="github-actions[bot]" && c.body?.startsWith(marker))
  const sameIssue=current=>current.state==="open" && current.body===issue.body && current.title===issue.title &&
    JSON.stringify(current.labels.map(l=>l.name).sort())===JSON.stringify(issue.labels.map(l=>l.name).sort())
  const fresh=async()=>{
    if (!sameIssue((await api.get(args)).data)) return false
    const latest=await listComments()
    return comments.length===latest.length && comments.every((c,i)=>c.id===latest[i].id && c.body===latest[i].body)
  }
  let proposal
  if (trials && !light && !supplement && !result.duplicate && (!stage || automatic || offered)) {
    const approved=context.payload?.label?.name==="approve-trial" && has(issue,"approve-trial") &&
      context.payload.issue.body===source && context.payload.issue.updated_at===issue.updated_at &&
      ["admin","write","maintain"].includes((await github.rest.repos.getCollaboratorPermissionLevel({
        owner,repo,username:context.payload.sender.login})).data.permission)
    const {automate}=await import("./device-trials.mjs")
    proposal=await automate({github,context,issue,data,result:stage||automatic?classify(source):result,
      old,comments,offered,fresh,approved,store,templates})
  }
  if (automatic && !proposal) return
  const {labels,body}=proposal??response(result,links)
  if (!proposal && stage==="awaiting-hardware-test" && trialFeedback(issue,comments,owner)) labels.push(feedbackLabel)
  if (proposal || supplement || previousInfo ? !(await fresh()) : !sameIssue((await api.get(args)).data)) return
  // Write the bound receipt first so an interrupted label update can be retried.
  if (automatic && stage==="awaiting-merge" && proposal && !labels.includes("status:awaiting-merge")) {
    const {trialStore}=await import("./device-trial-git.mjs")
    await (store??trialStore(github,context.repo,context.sha)).flagStale(issue_number)
  }
  if (proposal && (!old || old.body!==body)) {
    if (!old) await api.createComment({...args,body})
    else await api.updateComment({owner,repo,comment_id:old.id,body})
  }
  const missing=labels.filter(name=>!has(issue,name))
  if (missing.length) {
    for (const name of missing) {
      try { await api.createLabel({owner,repo,name,color:name===feedbackLabel?"D4C5F9":"515151"}) }
      catch(e) { if(e.status!==422) throw e }
    }
    await api.addLabels({...args,labels:missing})
  }
  for (const {name} of issue.labels) {
    if ((name===feedbackLabel || (proposal && (name==="trial:managed" || name==="approve-trial" ||
        lifecycle.some(x=>name==="status:"+x))) || /^device:[a-f0-9]{4}-[a-f0-9]{4}$/i.test(name) ||
        name.startsWith("status:") && managed.has(name.slice(7))) && !labels.includes(name)) {
      await api.removeLabel({...args,name})
    }
  }
  // Re-running the original review repairs a missing post without generating
  // a second attachment or losing the issue receipt on a Discussions outage.
  if (proposal?.share && owner==="BigTiger12688" && repo==="BatteryHub" && context.ref==="refs/heads/main") {
    const {shareTrial}=await import("./device-sharing.mjs")
    const url=await shareTrial(github,context.repo,proposal.share)
    if (url) console.log("Profile discussion: "+url)
  }
  if ((feedback && !canComplete) || proposal) return result
  if (!old && !stage) await api.createComment({...args,body})
  else if (old && old.body!==body) await api.updateComment({owner,repo,comment_id:old.id,body})
  if (!supplement && result.key && ["[Device]","Device support request"].includes(issue.title.trim())) {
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
