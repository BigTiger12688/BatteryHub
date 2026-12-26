import { test } from "node:test"
import assert from "node:assert/strict"
import { layer, template, hoverTemplate } from "../src/CardStudioLayout.ts"
import { starter } from "../src/IconPresets.ts"
import { cardFile, decodeStyle, deviceFile, dockFile, encodeStyle, gameFile, levelFile,
  soundFile, themeFile, trayFile, visibilityFile } from "../src/styleDocument.ts"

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

test("a file only carries the panel's settings, never identity, assignments or behaviour from another tab",()=>{
  const local={alias:"private-value",monitor:"private-value",devices:["private-value"],edge_monitors:["private-value"],interval:5}
  roundTrip("theme",{...local,dark:false,theme_light:"snow",theme_dark:"onyx",motion:"auto"},themeFile)
  roundTrip("taskbar",{...local,dock_size:"normal",dock_enabled:true},dockFile)
  roundTrip("levels",{...local,levels:[21,11,5]},levelFile)
  roundTrip("visibility",{...local,pinned:true,hover:true,hover_percent:true,show_offline_icons:false,show_sleeping_icons:true},visibilityFile)
  for(const levels of [[1,2,3],[21,21,7],[20,10,0],[100,24.5,2],[20,10]])
    assert.throws(()=>levelFile({levels}))
  for(const style of ["compact","name","dock","bar","ring","minimal","segments"]) {
    const game={...local,style,edge_side:"bottom",edge_offset:10,edge_length:45,edge_thickness:6,vertical:true,
      appearance:"custom",scale:112,opacity:80,background:"#121212",foreground:"#ffffff",x:1200,y:8800,
      edge_colors:["#cc3333","#aa2222","#991111"]}
    roundTrip("game",game,gameFile)
    assert.throws(()=>gameFile({...game,edge_side:"invalid"}))
  }
})

test("export and import preserve tray presets, custom icons and taskbar designs without exposing device keys",()=>{
  const data={tray_mode:"device",tray_auto_show:true,tray_color:"#010203",device_tray_color:"#ABCDEF",
    tray_style:"ring",device_tray_style:"device",tray_focus:"private-value",device_tray_image:"125473ff".repeat(4096)}
  for (const single of [true,false]) roundTrip(single?"tray-single":"tray-device",data,v=>trayFile(v,single))
  const pref={display_location:"both",tray_color:"#214141",tray_style:"number",alias:"private-value",
    dock_label:"value",dock_size:"compact",display_icon:"mouse",tray_layout:starter({pref:{}},{},false,"#0988ff",null,"classic"),
    dock_position:{monitor:"private-value",x:10,y:100}}
  for (const panel of ["tray","taskbar","position","visibility"]) {
    const file=roundTrip("device-"+panel,pref,v=>deviceFile(v,panel))
    const value=JSON.parse(file.json).data
    assert.equal("tray_layout" in value,panel==="tray")
    assert.equal("dock_layout" in value,panel==="taskbar")
    assert.equal("dock_position" in value,panel==="position")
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

test("both sound modes share the same embedded sound and preserve playback settings",()=>{
  const tone="local-"+"a".repeat(64)
  const profile={tone,loop_enabled:true,play_count:6,interval_ms:1500,enabled:true,charge:true,volume:15}
  const file=roundTrip("sounds",{normal_sound:profile,game_sound:{...profile,enabled:false,charge:false}},soundFile)
  assert.deepEqual(file.sounds,[tone])
  const other="local-"+"b".repeat(64)
  const split=roundTrip("sounds",{normal_sound:{...profile,event_tones:{full:other,low:tone,critical:"mute",charge_limit:"air"}},
    game_sound:{...profile,event_tones:{emergency:other}}},soundFile)
  assert.deepEqual(split.sounds,[tone,other])
  for (const event_tones of [{emergency:"file:///x"},{low:"inherit"},{other:"mute"},{low:1},null,["click"]])
    assert.throws(()=>soundFile({normal_sound:{...profile,event_tones},game_sound:profile}))
  assert.throws(()=>soundFile({normal_sound:profile,game_sound:{...profile,event_tones:{full:"air"}}}))
  assert.throws(()=>soundFile({normal_sound:profile,game_sound:{...profile,tone:"file:///sound"}}))
})
