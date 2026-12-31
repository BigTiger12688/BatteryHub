import { test } from "node:test"
import assert from "node:assert/strict"
import { layer, template, hoverTemplate } from "../src/CardStudioLayout.ts"
import { starter } from "../src/IconPresets.ts"
import { cardFile, decodeStyle, deviceFile, encodeStyle, trayFile } from "../src/styleDocument.ts"

test("separate normal icon and digit colors survive export, editing and reset",()=>{
  const s={device_tray_style:"halo",device_tray_color:"#123456",device_tray_symbol_color:"#26804a",device_tray_digit_color:"#4012af"}
  const prefs=trayFile(s,false)
  const halo=starter({pref:{}},prefs,false,s.device_tray_color,null)
  assert.deepEqual(halo.items.map(i=>i.color),["#123456","#26804a"])
  const number=starter({pref:{}},prefs,false,s.device_tray_color,null,"number")
  assert.deepEqual(number.items.map(i=>i.color),["#123456","#4012af"])
  const personal=deviceFile({dock_style:"device",dock_symbol_color:"#604111",dock_digit_color:"#0c8234"},"taskbar")
  const dock=starter({pref:personal},prefs,true,"#224455",null)
  assert.deepEqual(dock.items.map(i=>i.color),["#604111","#224455","#0c8234"])
  assert.throws(()=>trayFile({...s,device_tray_digit_color:"#fff"},false))
  assert.throws(()=>deviceFile({dock_symbol_color:"pink"},"taskbar"))
  assert.equal(trayFile({...s,device_tray_symbol_color:undefined},false).device_tray_symbol_color,null)
})

test("tray stroke settings survive sharing without affecting older designs",()=>{
  const data={device_tray_style:"halo",device_tray_color:"#2156ab",tray_ring_width:4,tray_rounded_icons:false,tray_symbol_weight:115}
  const layout=starter({pref:{}},data,false,data.device_tray_color,null)
  assert.equal(layout.items[0].size,4)
  assert.equal(layout.items[1].iconWeight,115)
  assert.equal(layout.items[1].roundedIcon,false)
  assert.equal(starter({pref:{}},{...data,tray_rounded_icons:undefined},false,data.device_tray_color,null).items[1].roundedIcon,true)
  assert.throws(()=>trayFile({...data, device_tray_layout:{...layout,items:layout.items.map(i=>({...i,roundedIcon:true}))}}))
  const parse=v=>trayFile(v,false)
  roundTrip("tray-device",{...data,device_tray_layout:layout},parse)
  assert.throws(()=>parse({...data,tray_symbol_weight:69}))
  assert.throws(()=>parse({...data,tray_ring_width:11}))
  assert.throws(()=>parse({...data,tray_rounded_icons:"true"}))
  assert(!("tray_symbol_weight" in parse({...data,tray_symbol_weight:undefined})))
  layout.items[1].iconWeight=151
  assert.throws(()=>parse({...data,device_tray_layout:layout}))
})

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

test("image contour sources travel once per file, including masks used only in alternate designs",()=>{
  const shared={id:"e".repeat(64),mime:"image/png"}
  const alternate={id:"a".repeat(64),mime:"image/svg+xml"}
  const mask={media:shared,background:true,removeMatte:false}
  for(const target of ["overview","tray","hover"]) {
    const kind="card-"+target, parse=v=>cardFile(target,v)
    const base={...template(target),mask,items:[layer("image",0,0,{media:shared})]}
    const alt={...base,mask:{media:alternate,background:false,removeMatte:true}}
    const design={...base,rules:[{condition:{kind:"charging"},design:alt}]}
    const file=roundTrip(kind,design,parse)
    assert.deepEqual(file.media,[shared,alternate])
    const restored=decodeStyle(kind,file.json,parse)
    assert.deepEqual(restored.assets.media,file.media)
    assert.deepEqual(restored.data.mask,mask)
    assert.deepEqual(restored.data.rules[0].design.mask,alt.mask)
    for (const malformed of [{mask:{...mask,media:{...alternate,mime:"image/gif"}}},
      {mask:{...mask,media:{...shared,mime:"image/webp"}}},{mask:{...mask,removeMatte:undefined}},
      {mask:{...mask,path:"private-value"}},{outline:[[0,0],[50,100],[100,0]]}]) {
      const bad={...design,rules:[{condition:{kind:"charging"},design:{...alt,...malformed}}]}
      assert.throws(()=>encodeStyle(kind,bad,parse))
      assert.throws(()=>decodeStyle(kind,JSON.stringify({...JSON.parse(file.json),data:bad}),parse))
    }
  }
})

test("independent backgrounds are portable when visible, hidden by the mask, or reused across designs",()=>{
  const a={id:"1".repeat(64),mime:"image/jpeg"}, b={id:"2".repeat(64),mime:"image/webp"}
  for (const target of ["overview","tray","hover"]) {
    const kind="card-"+target, parse=v=>cardFile(target,v)
    const face={...template(target),backgroundImage:b}
    const plain=roundTrip(kind,face,parse)
    assert.deepEqual(plain.media,[b])
    const mask={media:a,background:true,removeMatte:false}
    const masked=roundTrip(kind,{...face,mask},parse)
    assert.deepEqual(masked.media,[a,b])
    const loaded=decodeStyle(kind,masked.json,parse).data
    assert.equal(loaded.mask.background,true)
    assert.deepEqual(loaded.backgroundImage,b)
    const inverse={...face,backgroundImage:a,mask:{...mask,media:b,background:false}}
    const variant={condition:{kind:"offline"},design:inverse}
    const file=roundTrip(kind,{...face,mask,rules:[variant],items:[layer("image",0,0,{media:a})]},parse)
    assert.deepEqual(file.media,[a,b])
    const same=roundTrip(kind,{...face,mask,backgroundImage:a},parse)
    assert.deepEqual(same.media,[a])
    const conditional=roundTrip(kind,{...template(target),rules:[{condition:{kind:"full"},design:face}]},parse)
    assert.deepEqual(conditional.media,[b])
    for (const invalid of [null,{...b,mime:"image/gif"},{...a,path:"private-value"},{...a,mime:"image/webp"}]) {
      const old=JSON.parse(masked.json)
      old.data.backgroundImage=invalid
      assert.throws(()=>encodeStyle(kind,old.data,parse))
      assert.throws(()=>decodeStyle(kind,JSON.stringify(old),parse))
    }
  }
})
