// Only checked-in rules may provide command bytes, field offsets and replay data.
// Phase 3 can consume researchInput offline. Its output must go through code review
// before it can become a template. No links, captures or free text go to a service.
import {readFileSync} from "node:fs"
import {execFileSync} from "node:child_process"

export function researchInput({key,release,type,layouts}) {
  return {schema:1,key,release,type,layouts}
}

const fixture = name => JSON.parse(readFileSync("tests/fixtures/device-trials/"+name,"utf8"))
const hex = bytes => bytes.map(b=>b.toString(16).padStart(2,"0")).join(" ").toUpperCase()
const modes = {
  usb:/^USB(?: HID)?$/i,
  "2.4g":/^2\.4\s*g(?:hz)?(?: receiver| 接收器)?$/i
}
const normalize = text => text.trim().toLowerCase().replace(/\s+/g," ")
const signature = ({iface,page,usage,sizes}) => [iface,page,usage,...sizes].join("/")
const exact = {
  // EVision mouse, not the keyboard probe with the same collection. See #7.
  "17EF:627F": {
    revision:0x110, names:["Lenovo Legion M220 Wireless RGB Gaming Mouse","Lenovo Legion M220","联想拯救者 M220"],
    file:"BatteryHub-7-b1c23d6acfab92d0.json", mode:"usb",
    layout:[[0,1,2,8,0,65],[1,1,128,2,0,0],[1,12,1,3,0,0],[1,0xff1c,146,64,64,0],
      [1,0xffef,0,64,64,0],[1,0xfffe,145,64,64,0]],
    frames:[[4,1,0,26,0,0,0,0,72,0],[4,1,1,26,0,0,0,0,49,1],[4,1,2,26,0,0,0,0,101,0],
      [4,1,3,26,0,0,0,0,54,3]], expected:[72,49,-1,-1]
  },
  // VK HUB CommonRyDongle F7. Mouse-only slot, no charging inference. See #10.
  "374A:A337": {
    revision:0x800, names:["VK M5 Super","Valkyrie VK M5 Super"],
    file:"BatteryHub-10-550fd1c30d09c105.json", mode:"2.4g",
    layout:[[0,1,2,8,0,0],[1,1,6,8,0,0],[1,1,128,2,0,0],[1,12,1,3,0,0],
      [1,65535,1,4,0,0],[2,65535,2,0,0,65]],
    frames:[[0,0,0,72,1,0,1,2],[0,0,0,48,1,0,1,2],[0,0,0,61,1,1,1,2],
      [0,0,0,255,1,0,1,2]], expected:[72,48,-1,-1]
  }
}

export function selectTemplate(data, result) {
  const {key,release,layouts,model,connection,type}=data
  if (data.ambiguous || data.incomplete || data.bluetooth || !model || !release || release>=65535 ||
      !layouts.length || !data.singleForm) return
  const rule=exact[key]
  if (rule && type==="mouse" && release===rule.revision && modes[rule.mode].test(connection) &&
      rule.names.some(n=>normalize(n)===normalize(model)) &&
      rule.layout.map(x=>x.join("/")).sort().join(";")===layouts.map(signature).sort().join(";") &&
      (["needs-capture","vendor","auto-detect"].includes(result.status) ||
       (key==="17EF:627F" && result.typeConflict && result.status==="model-review"))) {
    return {...rule,profile:fixture(rule.file),automatic:true}
  }
  // A new PID needs an explicit maintainer decision on this exact issue body.
  // Never generalize the two mouse protocols or simplify multi-step BY flows.
  if (result.status!=="pid-add" || result.drivers.join()!=="SONiX" || type!=="keyboard" ||
      !modes["2.4g"].test(connection) || /F99\s*MAX/i.test(model+" "+data.product) ||
      layouts.filter(c=>c.page===0xff60 && c.usage===97).length!==1) return
  const template=JSON.parse(readFileSync("device-library/rules/342D-E479.json","utf8")).templates.Sonix
  const [vid,pid]=key.split(":")
  return {automatic:false, frames:[[0,32,1,0,72],[0,32,1,0,48],[0,32,1,0,101]],expected:[72,48,-1],
    profile:{name:"SONiX keyboard "+key,kind:"keyboard",intervalSec:600,source:{
      type:"input",vid,pid,usagePage:"FF60",usage:"0061",reportId:"00",length:33,
      prefix:"20 01 00",connection:"2.4g",query:{type:"output",bytes:hex(template.request),timeoutMs:1000},
      batteries:[{name:"Keyboard",offset:4,mask:"FF",min:0,max:100}]
    }}}
}

// Only a known timeout variant may be suggested. Never infer new bytes from comments.
export function checkTrial(template, number, retry=false, report) {
  const profile=structuredClone(template.profile)
  // Preserve the fingerprints of the two existing owner-supplied trials.
  if (template.file && !template.file.startsWith("BatteryHub-"+number+"-"))
    profile.name=profile.name.replace(/ \(Issue \d+ trial\)$/,"")
  if (retry) {
    if (profile.source.query.timeoutMs!==500 || profile.source.vid!=="374A") throw Error("No retry template")
    profile.source.query.timeoutMs=1000
  }
  const packets=template.frames.map(row=>hex(row.concat(Array(profile.source.length-row.length).fill(0))))
  const input=JSON.stringify({profile,packets,expected:template.expected,report})
  const checked=JSON.parse(execFileSync("target/debug/examples/device_trial.exe",["bot",String(number)],{
    input,encoding:"utf8",timeout:30000,stdio:["pipe","pipe","pipe"]
  }))
  if (!/^[a-f0-9]{64}$/.test(checked.fingerprint) || Buffer.byteLength(checked.json)>32000)
    throw Error("Invalid trial output")
  return {...checked,filename:"BatteryHub-"+number+"-"+checked.fingerprint.slice(0,16)+".json"}
}
