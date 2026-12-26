import { readLayouts, isMedia, layoutByteLimit, type CardMedia, type Design, type Target } from "./CardStudioLayout.ts"
import { sameDesignData } from "./StudioLayers.ts"
import { iconArtwork, iconDraftFile } from "./iconFile.ts"
import { deviceSymbol } from "./deviceSymbols.ts"
import { palettes } from "./palettes.ts"
import type { GameOverlay, Preference, Settings, SoundEvent, SoundProfile, SoundTones } from "./model"

// A portable style is a single editor document or a whitelisted set of display
// properties. Never give a file control of arbitrary settings or device IDs.
type Fields = Record<string, unknown>
function expect(ok:unknown): asserts ok {
  if (!ok) throw new Error("design_invalid")
}
function object(v:unknown): asserts v is Fields {
  expect(v && typeof v === "object" && !Array.isArray(v))
}
function flag(v:unknown) {
  expect(typeof v==="boolean")
  return v
}
function choice<const T extends string>(v:unknown, options:readonly T[]): T {
  expect(typeof v==="string" && options.includes(v as T))
  return v as T
}
function number(v:unknown, low:number, high:number) {
  expect(typeof v==="number" && Number.isInteger(v) && v>=low && v<=high)
  return v
}
function color(v:unknown) {
  expect(typeof v==="string" && /^#[a-f0-9]{6}$/i.test(v))
  return v
}
function symbol(v:unknown) {
  if(v==null) return null
  const icon=deviceSymbol(v)
  expect(icon)
  return icon
}
export function themeFile(v:unknown) {
  object(v)
  const theme=(dark:boolean,id:unknown) => {
    expect(typeof id==="string" && palettes.some(p=>p.dark===dark && p.id===id))
    return id
  }
  return {dark:v.dark===null ? null : flag(v.dark), theme_light:theme(false,v.theme_light),
    theme_dark:theme(true,v.theme_dark), motion:choice(v.motion,["auto","full","reduced","off"])}
}

const faces=["classic","battery","ring","number","device","glyph"] as const
const sizes=["compact","normal","large"] as const
function artwork(layout:unknown, image:unknown, dock=false) {
  if (layout==null) return {layout:null,image:iconArtwork(image)}
  const draft=iconDraftFile({layout,image})
  expect((draft.layout.height!==64)===dock)
  return draft
}
export function trayFile(v:unknown,single:boolean):Partial<Settings> {
  object(v)
  if(single) {
    const {layout,image}=artwork(v.single_tray_layout,v.single_tray_image)
    return {tray_style:choice(v.tray_style,faces),tray_color:color(v.tray_color),
      single_tray_layout:layout,single_tray_image:image}
  }
  const {layout,image}=artwork(v.device_tray_layout,v.device_tray_image)
  return {device_tray_style:choice(v.device_tray_style,faces),device_tray_color:color(v.device_tray_color),
    device_tray_layout:layout,device_tray_image:image,tray_auto_show:flag(v.tray_auto_show)}
}

export function dockFile(v:unknown) {
  object(v)
  return {dock_enabled:flag(v.dock_enabled),dock_size:choice(v.dock_size,sizes)}
}
export function visibilityFile(v:unknown) {
  object(v)
  return {show_offline_icons:flag(v.show_offline_icons),show_sleeping_icons:flag(v.show_sleeping_icons),
    hover:flag(v.hover),hover_percent:flag(v.hover_percent),pinned:flag(v.pinned)}
}

export function deviceFile(v:unknown,panel:"tray"|"taskbar"|"position"|"visibility"):Partial<Preference> {
  object(v)
  if (panel==="visibility") return {
    show_offline_icons:v.show_offline_icons==null?null:flag(v.show_offline_icons),
    show_sleeping_icons:v.show_sleeping_icons==null?null:flag(v.show_sleeping_icons)}
  if (panel==="position") {
    const point=v.dock_position
    if(point!=null) object(point)
    // Keep the portable coordinates but bind them to the recipient's own display.
    return {dock_position:point==null ? null : {monitor:"",x:number(point.x,0,10000),y:number(point.y,0,10000)},
      dock_floating:flag(v.dock_floating ?? false),
      dock_label:v.dock_label==null?null:choice(v.dock_label,["icon","value","name"]),
      dock_size:v.dock_size==null?null:choice(v.dock_size,sizes)}
  }
  if (panel==="tray") {
    const {layout,image}=artwork(v.tray_layout,v.tray_image)
    return {tray_style:v.tray_style==null?null:choice(v.tray_style,faces), tray_icon:symbol(v.tray_icon),
      tray_color:v.tray_color==null?null:color(v.tray_color),tray_layout:layout,tray_image:image}
  }
  const {layout,image}=artwork(v.dock_layout,v.dock_image,true)
  return {dock_style:v.dock_style==null?null:choice(v.dock_style,faces), dock_icon:symbol(v.dock_icon),
    dock_color:v.dock_color==null?null:color(v.dock_color),dock_layout:layout,dock_image:image}
}

export function gameFile(v:unknown) {
  object(v)
  const colors=v.edge_colors
  expect(Array.isArray(colors) && colors.length===3)
  // Display IDs, enrolled devices, keyboard shortcuts and activation are
  // local choices. Restore relative position, colours and size independently.
  return {
    style:choice(v.style,["compact","name","dock","ring","bar","segments","minimal"]),
    vertical:flag(v.vertical),appearance:choice(v.appearance,["theme","light","dark","custom"]),
    background:color(v.background),foreground:color(v.foreground),
    opacity:number(v.opacity,20,100),scale:number(v.scale,60,200),
    x:number(v.x,0,10000), y:number(v.y,0,10000),
    edge_length:number(v.edge_length,24,240),edge_thickness:number(v.edge_thickness,2,12),
    edge_side:choice(v.edge_side,["top","bottom","left","right"]),
    edge_offset:number(v.edge_offset,0,10000),edge_colors:colors.map(color) as GameOverlay["edge_colors"],
  }
}

export function levelFile(v:unknown) {
  object(v)
  expect(Array.isArray(v.levels) && v.levels.length===3)
  const [first,second,last]=v.levels.map(n=>number(n,1,100))
  expect(first>second && second>last)
  return {levels:[first,second,last] as Settings["levels"]}
}

export const lowSoundEvents = ["low","critical","emergency"] as const
export const soundEvents = [...lowSoundEvents,"today","full","likely_full","charge_limit"] as const satisfies readonly SoundEvent[]

function soundId(tone:unknown) {
  expect(typeof tone==="string" && (["drop","glass","wood","pulse","air","click"].includes(tone) || /^local-[a-f0-9]{64}$/.test(tone)))
  return tone
}

function sound(v:unknown, game:boolean): SoundProfile {
  object(v)
  const event_tones:SoundTones={}
  if (v.event_tones !== undefined) {
    object(v.event_tones)
    for (const [key,value] of Object.entries(v.event_tones)) {
      const event=choice<SoundEvent>(key, game ? lowSoundEvents : soundEvents)
      event_tones[event]=value==="mute" ? value : soundId(value)
    }
  }
  return {tone:soundId(v.tone),...(v.event_tones===undefined?{}:{event_tones}),
    enabled:flag(v.enabled),charge:flag(v.charge),volume:number(v.volume,0,100),
    loop_enabled:flag(v.loop_enabled),play_count:number(v.play_count,2,99),interval_ms:number(v.interval_ms,0,7900)}
}
export function soundFile(v:unknown) {
  object(v)
  return {normal_sound:sound(v.normal_sound,false),game_sound:sound(v.game_sound,true)}
}

export function cardFile(target:Target, data:unknown): Design {
  object(data)
  const text=JSON.stringify({version:1,[target]:data})
  expect(text.length<=layoutByteLimit)
  const design=readLayouts(text)[target]
  expect(design)
  for(const face of [design,...(design.rules??[]).map(r=>r.design)]) {
    for(const layer of face.items) if(isMedia(layer.kind)) expect(layer.media)
  }
  return design
}

export function references(kind:string,data:unknown) {
  const media=new Map<string,CardMedia>(), sounds=new Set<string>()
  if(kind.startsWith("card-")){
    const design=data as Design
    for(const face of [design,...(design.rules??[]).map(r=>r.design)]) {
      for(const item of face.items) if(item.media) media.set(item.media.id,item.media)
    }
  }
  if(kind==="sounds"){
    for(const profile of Object.values(soundFile(data))) {
      for (const id of [profile.tone,...Object.values(profile.event_tones ?? {})])
        if (id.startsWith("local-")) sounds.add(id)
    }
  }
  return {media:[...media.values()],sounds:[...sounds]}
}

const format="BatteryHub.Design"
export function encodeStyle<T>(kind:string,data:unknown,parse:(v:unknown)=>T) {
  const normalized=parse(data)
  return {kind,json:JSON.stringify({format,version:1,kind,data:normalized}),...references(kind,normalized)}
}
export function decodeStyle<T>(kind:string,json:string,parse:(v:unknown)=>T) {
  const file:unknown=JSON.parse(json)
  object(file)
  expect(file.format===format && file.version===1 && file.kind===kind)
  const data=parse(file.data)
  // Icon canvases may be intentionally resized when moving between tray
  // and taskbar. Their parser independently checks every layer and field.
  if(kind!=="icon") expect(sameDesignData(file.data,data))
  return {data,assets:{json,...references(kind,data)}}
}
