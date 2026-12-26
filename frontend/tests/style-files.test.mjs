import { test } from "node:test"
import assert from "node:assert/strict"
import { layer, template, hoverTemplate } from "../src/CardStudioLayout.ts"
import { starter } from "../src/IconPresets.ts"
import { cardFile, decodeStyle, deviceFile, encodeStyle, trayFile } from "../src/styleDocument.ts"

function roundTrip(kind,data,parse) {
  const file=encodeStyle(kind,data,parse)
  const restored=decodeStyle(kind,file.json,parse)
  assert.deepEqual(restored.data,parse(data))
  assert.equal(file.json.includes("private-value"),false)
  assert.throws(()=>decodeStyle("foreign",file.json,parse))
  const raw=JSON.parse(file.json)
  for (const patch of [{version:2},{format:null},{data:{}},{data:{...raw.data,interval:2}}])
    assert.throws(()=>decodeStyle(kind,JSON.stringify({...raw,...patch}),parse))
  return file
}

test("taskbar settings are scoped to the taskbar and only supported design kinds can be transported",()=>{
  const data={dock_size:"normal",dock_enabled:true,alias:"private-value",devices:["private-value"],
    dock_position:{monitor:"private-value",x:30,y:40}}
  const dockFile=v=>deviceFile(v,"taskbar")
  const file=roundTrip("device-taskbar",{...data,dock_label:"name",dock_color:"#0088ff"},dockFile)
  const dto=JSON.parse(file.json).data
  assert.equal(dto.dock_label,"name")
  assert.equal(dto.dock_color,"#0088ff")
  assert.equal(dto.dock_size,"normal")
  assert.equal("dock_enabled" in dto,false)
  assert.deepEqual(Object.keys(file).sort(),["json","kind","media"])
  assert.deepEqual(Object.keys(decodeStyle("device-taskbar",file.json,dockFile).assets).sort(),["json","media"])
  assert.throws(()=>dockFile({...data,dock_size:"extra"}))
  for(const key of ["taskbar","sounds","device-sounds","theme","levels","game","visibility","device-position","device-visibility"])
    assert.throws(()=>encodeStyle(key,data,dockFile))
  const foreign=JSON.stringify({...JSON.parse(file.json),kind:"foreign"})
  assert.throws(()=>decodeStyle("foreign",foreign,dockFile))
  assert.throws(()=>encodeStyle("foreign",data,dockFile))
})

test("export and import preserve tray presets, custom icons and taskbar designs without exposing device keys",()=>{
  const data={tray_mode:"device",tray_auto_show:true,tray_color:"#010203",device_tray_color:"#ABCDEF",
    tray_style:"ring",device_tray_style:"device",tray_focus:"private-value",device_tray_image:"125473ff".repeat(4096)}
  for (const single of [true,false]) {
    const file=roundTrip(single?"tray-single":"tray-device",data,v=>trayFile(v,single))
    assert(!("tray_auto_show" in JSON.parse(file.json).data))
  }
  const pref={display_location:"both",tray_color:"#214141",tray_style:"number",alias:"private-value",
    dock_label:"value",dock_size:"compact",display_icon:"mouse",tray_layout:starter({pref:{}},{},false,"#0988ff",null,"classic"),
    dock_position:{monitor:"private-value",x:10,y:100}}
  for (const panel of ["tray","taskbar"]) {
    const file=roundTrip("device-"+panel,pref,v=>deviceFile(v,panel))
    const value=JSON.parse(file.json).data
    assert.equal("tray_layout" in value,panel==="tray")
    assert.equal("dock_layout" in value,panel==="taskbar")
    assert.equal("dock_position" in value,false)
  }
  assert.throws(()=>deviceFile({...pref,dock_layout:pref.tray_layout},"taskbar"))
  assert.throws(()=>deviceFile({...pref,tray_image:"../../secret"},"tray"))
})

test("card documents include all condition-specific media exactly once and reject broken, stale or unrelated layers",()=>{
  const media={id:"e".repeat(64),mime:"image/gif"}
  for(const target of ["overview","tray","hover"]) {
    const parse=v=>cardFile(target,v)
    const design=target==="hover" ? hoverTemplate() : template(target)
    const rule={condition:{kind:"range",min:1,max:15},design:{...design,items:[layer("gif",0,0,{media}),layer("gif",68,0,{media})]}}
    const file=roundTrip("card-"+target,{...design,rules:[rule]},parse)
    assert.deepEqual(file.media,[media])
    assert.throws(()=>parse({...design,items:[layer("gif",0,0)]}))
    const json=JSON.parse(file.json)
    json.data.items[0].kind="unknown"
    assert.throws(()=>decodeStyle("card-"+target,JSON.stringify(json),parse))
  }
})
