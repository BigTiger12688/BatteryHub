import { readLayouts, isMedia, layoutByteLimit, type CardMedia, type Design, type Target } from "./CardStudioLayout.ts"
import { sameDesignData } from "./StudioLayers.ts"
import { iconArtwork, iconDraftFile } from "./iconFile.ts"
import { deviceSymbol } from "./deviceSymbols.ts"
import type { Preference, Settings } from "./model"

// A portable style is a single editor document or a whitelisted set of display
// properties. Never give a file control of arbitrary settings or device IDs.
type Fields = Record<string, unknown>
function expect(ok:unknown): asserts ok {
  if (!ok) throw new Error("design_invalid")
}
function object(v:unknown): asserts v is Fields {
  expect(v && typeof v === "object" && !Array.isArray(v))
}
function choice<const T extends string>(v:unknown, options:readonly T[]): T {
  expect(typeof v==="string" && options.includes(v as T))
  return v as T
}
function color(v:unknown) {
  expect(typeof v==="string" && /^#[a-f0-9]{6}$/i.test(v))
  return v
}
function optionalInk(v:unknown) {
  return v == null ? null : color(v)
}
function symbol(v:unknown) {
  if(v==null) return null
  const icon=deviceSymbol(v)
  expect(icon)
  return icon
}

const faces=["classic","battery","ring","number","device","halo","glyph"] as const
const sizes=["compact","normal","large"] as const
function artwork(layout:unknown, image:unknown, dock=false) {
  if (layout==null) return {layout:null,image:iconArtwork(image)}
  const draft=iconDraftFile({layout,image})
  expect((draft.layout.height!==64)===dock)
  return draft
}
export function trayFile(v:unknown,single:boolean):Partial<Settings> {
  object(v)
  const strokes: Partial<Settings> = {}
  if(v.tray_rounded_icons!==undefined){
    expect(typeof v.tray_rounded_icons==="boolean")
    strokes.tray_rounded_icons=v.tray_rounded_icons
  }
  for (const [key,min,max] of [["tray_ring_width",3,10],["tray_symbol_weight",70,150]] as const) {
    const n=v[key]
    if(n===undefined) continue
    expect(typeof n==="number" && Number.isInteger(n) && n>=min && n<=max)
    strokes[key]=n
  }
  if(single) {
    const {layout,image}=artwork(v.single_tray_layout,v.single_tray_image)
    return {...strokes,tray_style:choice(v.tray_style,faces),tray_symbol_color:optionalInk(v.tray_symbol_color), tray_digit_color:optionalInk(v.tray_digit_color),
      tray_color:color(v.tray_color),
      single_tray_layout:layout,single_tray_image:image}
  }
  const {layout,image}=artwork(v.device_tray_layout,v.device_tray_image)
  return {...strokes,device_tray_style:choice(v.device_tray_style,faces),device_tray_symbol_color:optionalInk(v.device_tray_symbol_color), device_tray_digit_color:optionalInk(v.device_tray_digit_color),
      device_tray_color:color(v.device_tray_color),
    device_tray_layout:layout,device_tray_image:image}
}

export function deviceFile(v:unknown,panel:"tray"|"taskbar"):Partial<Preference> {
  object(v)
  if (panel==="tray") {
    const {layout,image}=artwork(v.tray_layout,v.tray_image)
    return {tray_style:v.tray_style==null?null:choice(v.tray_style,faces), tray_icon:symbol(v.tray_icon),
      tray_symbol_color:optionalInk(v.tray_symbol_color), tray_digit_color:optionalInk(v.tray_digit_color),
      tray_color:v.tray_color==null?null:color(v.tray_color),tray_layout:layout,tray_image:image}
  }
  expect(panel==="taskbar")
  const {layout,image}=artwork(v.dock_layout,v.dock_image,true)
  return {dock_style:v.dock_style==null?null:choice(v.dock_style,[...faces,"inline"] as const), dock_icon:symbol(v.dock_icon),
    dock_symbol_color:optionalInk(v.dock_symbol_color), dock_digit_color:optionalInk(v.dock_digit_color),
      dock_color:v.dock_color==null?null:color(v.dock_color),dock_layout:layout,dock_image:image,
    dock_label:v.dock_label==null?null:choice(v.dock_label,["icon","value","name"]),
    dock_size:v.dock_size==null?null:choice(v.dock_size,sizes)}
}

export function cardFile(target:Target, data:unknown): Design {
  object(data)
  const text=JSON.stringify({version:1,[target]:data})
  expect(text.length<=layoutByteLimit)
  const design=readLayouts(text)[target]
  expect(design)
  // The local reader can skip broken rules. A shared document must never
  // silently lose a whole alternate design or its artwork during export.
  if(data.rules!==undefined) expect(Array.isArray(data.rules) && data.rules.length===(design.rules?.length ?? 0))
  for(const face of [design,...(design.rules??[]).map(r=>r.design)]) {
    for(const layer of face.items) if(isMedia(layer.kind)) expect(layer.media)
  }
  return design
}

const kinds = ["tray-single","tray-device","device-tray","device-taskbar",
  "icon","card-overview","card-tray","card-hover"]

export function references(kind:string,data:unknown) {
  expect(kinds.includes(kind))
  const media=new Map<string,CardMedia>()
  if(kind.startsWith("card-")){
    const design=data as Design
    const add=(asset:CardMedia) => {
      const previous=media.get(asset.id)
      expect(!previous || previous.mime===asset.mime)
      media.set(asset.id,asset)
    }
    for(const face of [design,...(design.rules??[]).map(r=>r.design)]) {
      if(face.mask) add(face.mask.media)
      if(face.backgroundImage) add(face.backgroundImage)
      for(const item of face.items) if(item.media) add(item.media)
    }
  }
  return {media:[...media.values()]}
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
