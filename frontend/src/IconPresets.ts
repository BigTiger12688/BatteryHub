import type { IconKind, IconLayer, IconLayout, PreviewReading } from "./IconLayout"
import type { Condition } from "./batteryRules"
import type { Device, Settings } from "./model"
import { baseChart, baseGauge, baseShape, type GaugeStyle } from "./StudioLayers.ts"
import { defaultIconFont } from "./StudioFonts.ts"

export type Frame = Pick<IconLayout, "width" | "height">
export const defaultDeviceTrayStyle = "halo"
export const meterFaces = [["classic", "经典"], ["battery", "彩色电池"], ["ring", "圆环"], ["number", "数字"]] as const
export const inlineFace = ["inline","读数下方电量条"] as const
export const symbolFaces = [["device", "图标＋电量条"], ["halo", "图标＋电量环"], ["glyph", "仅彩色图标"]] as const
export const maxItems = 24
export const clamp = (n: number, min: number, max: number) => Math.min(max, Math.max(min, Math.round(n)))
export const words = (k: IconKind) => k === "name" || k === "reading" || k === "text"
// Keep in sync with Badge::build. Size, icon and text can be overridden
// individually without detaching the device from the shared face.
export function dockRingWidth(s: Settings) {
  const weight = s.dock_ring_weight ?? 100
  return s.dock_ring_width ?? (weight === 100 ? 4 : 7 * weight / 100)
}

export function dockAppearance(s: Settings, p?: Device["pref"]) {
  const shared = !p?.dock_style && !p?.dock_image && !p?.dock_layout
  const style = shared ? s.dock_default_style ?? (s.dock_halo ? "halo" : "inline") : p?.dock_style ?? "glyph"
  const color = p?.dock_color ?? (shared ? s.dock_default_color : null) ?? "#58a6ff"
  const label = p?.dock_label ?? (shared ? s.dock_default_label : null) ??
    (shared && (style === "halo" || style === "number") ? "icon" : "value")
  const themed = shared && !p?.dock_symbol_color && !s.dock_default_symbol_color && !p?.dock_digit_color && !s.dock_default_digit_color && !p?.dock_color && !s.dock_default_style && !s.dock_default_color && !s.dock_halo
  const symbolColor = p?.dock_symbol_color ?? (shared ? s.dock_default_symbol_color : null)
  const digitColor = p?.dock_digit_color ?? (shared ? s.dock_default_digit_color : null)
  return { style, color, label, themed, symbolColor, digitColor }
}

export function iconColor(d: Device, settings: Settings, dock: boolean) {
  return dock ? dockAppearance(settings, d.pref).color : d.pref.tray_color ?? settings.device_tray_color ?? "#58a6ff"
}

// A design carries no device ID or data. Dynamic icon, name, charge and
// history layers will be evaluated against the destination device.
export function readIconDesign(d: Device, settings: Settings, dock: boolean, pixel = false) {
  const image = (dock ? d.pref.dock_image : d.pref.tray_image) ?? null
  const saved = dock ? d.pref.dock_layout : d.pref.tray_layout
  if (saved) return { layout:saved, image }
  const layout = starter(d,settings,dock,iconColor(d,settings,dock),image)
  if (pixel && dock && dockAppearance(settings, d.pref).themed) {
    layout.items = layout.items.map(l=>l.kind === "icon" ? {...l,pixel:true} : l)
  }
  return { layout, image }
}

export function iconExample(c?: Condition, reading:PreviewReading = "sample", percent?:number) {
  const state = c?.kind
  const band = c?.kind === "range" ? c : undefined
  const level = !state ? reading : state === "range" ? "sample" : state
  const pct = state === "full" ? 100 : band ?
    clamp(percent ?? (band.min+band.max)/2,band.min,band.max) : percent ?? 76
  return {state,band,level,pct} as const
}

export function fit(frame: Frame, item: IconLayer): IconLayer {
  const w = clamp(item.w, 1, frame.width), h = clamp(item.h, 1, frame.height)
  return { ...item, w, h, x: clamp(item.x, 0, frame.width - w), y: clamp(item.y, 0, frame.height - h) }
}
export function fitToCanvas({ width, height }: Frame, item: IconLayer): IconLayer {
  if (item.kind === "bar") return item.gauge?.vertical
    ? { ...item, y: 0, h: height } : { ...item, x: 0, w: width }
  const full = { ...item, x: 0, y: 0, w: width, h: height }
  if (words(item.kind)) return { ...full, fitText: true, size: Math.min(128, height) }
  if (item.kind === "history" || (item.kind === "icon" && item.iconFit === "stretch")) return full
  const ratio = item.kind === "shape" ? item.w / item.h : item.kind === "icon" && item.iconFit === "wide" ? 4/3 : 1
  const w = Math.max(1, Math.round(Math.min(width, height * ratio)))
  const h = Math.max(1, Math.round(Math.min(height, width / ratio)))
  return { ...item, w, h, x: Math.floor((width - w) / 2), y: Math.floor((height - h) / 2) }
}

// At 100% Windows scaling, a 64-unit design is displayed in a 16px slot.
// Give feedback for gaps below a pixel while keeping all custom values valid.
export function denseGauge(item: IconLayer) {
  const g = item.gauge
  if (!g || g.segments < 2 || !g.gap) return false
  const ring = item.kind === "ring"
  const diameter = Math.min(item.w, item.h)
  const length = ring ? Math.PI * (diameter - Math.min(item.size, diameter / 2)) * g.span / 360
    : g.vertical ? item.h : item.w
  const space = g.gap / 100
  const pitch = length / 4 / (g.segments - (ring && g.span === 360 ? 0 : space))
  return pitch * Math.min(space, 1 - space) < .65
}
export function nextId(items: IconLayer[]) {
  const ids = new Set(items.map(i => i.id))
  let n = 1
  while (ids.has("l" + n)) n++
  return "l" + n
}

export function fresh(layout: IconLayout, kind: IconKind, dock: boolean, color: string, patch: Partial<IconLayer> = {}) {
  const side = Math.min(layout.width, layout.height)
  const reading = kind === "reading" && !dock
  const main = !dock && !layout.items.length && (kind === "icon" || kind === "ring" || kind === "image")
  const mark = main ? side : side * .78
  const w = reading ? layout.width * .88 : kind === "bar" || words(kind) ? layout.width * .7 : mark
  const h = kind === "bar" ? side * .13 : reading ? side * .8 : words(kind) ? side * .54 : mark
  return fit(layout, {
    kind, id: nextId(layout.items), w, h, x: (layout.width - w) / 2, y: (layout.height - h) / 2,
    size: kind === "ring" ? (dock ? 4 : main ? 12 : 9) : Math.round(side * (reading ? .94 : .42)), bold: true,
    ...(words(kind) && { fitText: true }),
    ...((kind === "ring" || kind === "bar") && { gauge: baseGauge }),
    percent: dock, align: "center", color, track: "#485366", font: defaultIconFont,
    text: "BT", opacity: 100, radius: 4, icon: null,
    ...(kind === "history" && { chart: { ...baseChart, width: dock ? 2 : 4 },
      w: layout.width * .88, h: layout.height * .68 }),
    warning: kind === "bar" || kind === "reading" || kind === "ring", ...patch,
  })
}

// Round shared edges in the same 64-unit design grid, including on the taskbar.
function faceBox(side: number, inset: number) {
  const edge = (n: number) => Math.round(side * n / 64)
  return (x: number, y: number, w: number, h: number) => ({
    x: inset + edge(x), y: inset + edge(y),
    w: edge(x + w) - edge(x), h: edge(y + h) - edge(y),
  })
}

function devicePair(box: ReturnType<typeof faceBox>, vertical: boolean) {
  return vertical
    ? { icon: { ...box(0,8,48,48), iconFit: undefined }, bar: box(56,4,8,56) }
    : { icon: { ...box(0,0,64,48), iconFit: "wide" as const }, bar: box(4,56,56,8) }
}

// Older presets omitted the 25% track. Reflect the native default in
// the inspector without rewriting a saved or imported layout.
export function trackOpacity(layout: IconLayout, layer: IconLayer) {
  if (layer.trackOpacity !== undefined) return layer.trackOpacity
  const g = layer.gauge ?? baseGauge
  if (!layer.trackAuto || layer.tone !== "adaptive" || !layer.warning ||
      !g.markers || g.segments !== 1 || g.reverse) return 100
  if (layer.kind === "bar") {
    return !g.vertical && layer.w >= layer.h * 4 && layer.radius * 2 >= layer.h ? 25 : 100
  }
  if (layer.kind !== "ring" || layer.w !== layer.h || g.start !== 0 || g.span !== 360 ||
      layer.size < Math.max(1, Math.round(layer.w * 3 / 64)) ||
      layer.size > Math.max(1, Math.round(layer.w * 11 / 64))) return 100
  const box = faceBox(layer.w, 0)
  return layout.items.some(mark => {
    if (mark.kind !== "icon" || !mark.opacity) return false
    if (mark.w !== mark.h) return layer.x === 0 && layer.y === 0 && layer.w === 64 &&
      mark.x === 10 && mark.y === 10 && mark.roundedIcon === true && !mark.pixel &&
      !mark.iconFit && mark.tone === "foreground" && Math.abs(mark.w-44) + Math.abs(mark.h-44) === 1
    return [32, ...[75,80,85,90,95,100,105,110].map(n=>44*n/100)].some(symbol => {
      const margin = (64 - symbol) / 2
      const rect = box(margin, margin, symbol, symbol)
      return mark.x === layer.x + rect.x && mark.y === layer.y + rect.y && mark.w === rect.w
    })
  }) ? 25 : 100
}

// Only rearrange the original preset pair. A manually positioned layer, a second
// icon or a different canvas must keep its independent geometry.
export function rotatePresetBar(layout: IconLayout, bar: IconLayer, gauge: GaugeStyle, dock: boolean) {
  if (bar.kind !== "bar" || gauge.vertical === !!bar.gauge?.vertical) return
  const { height, width, items } = layout
  const side = dock ? ({26:20, 34:26, 42:31} as Record<number, number>)[height]
    : width === 64 && height === 64 ? 64 : 0
  if (!side || width < height) return
  const icons = items.filter(l => l.kind === "icon")
  if (icons.length !== 1 || items.filter(l => l.kind === "bar").length !== 1) return
  const icon = icons[0]
  const box = faceBox(side, Math.floor((height - side) / 2))
  const offsets = dock && width > height ? [0, 2 - Math.floor((height - side) / 2)] : [0]
  const pairAt = (vertical: boolean, dx: number) => {
    const pair = devicePair(box,vertical)
    return { icon:{...pair.icon,x:pair.icon.x+dx}, bar:{...pair.bar,x:pair.bar.x+dx} }
  }
  const matches = (l: IconLayer, r: ReturnType<typeof box>) =>
    l.x === r.x && l.y === r.y && l.w === r.w && l.h === r.h
  const dx = offsets.find(offset => {
    const current = pairAt(!gauge.vertical,offset)
    return matches(bar,current.bar) && matches(icon,current.icon) && icon.iconFit === current.icon.iconFit
  })
  if (dx === undefined) return
  const next = pairAt(gauge.vertical,dx)
  return { ...layout, items: items.map(l => l === icon ? { ...l, ...next.icon }
    : l === bar ? { ...l, ...next.bar, gauge } : l) }
}

// Translate a built-in face to ordinary, independently selectable layers.
// Layer edits are saved to a new canvas. The underlying preset stays intact
// so removing the override restores its original appearance and colour.
export function starter(d: Device, settings: Settings, dock: boolean, color: string,
  image: string | null, preset?: Settings["tray_style"] | "inline"): IconLayout {
  const p = d.pref
  const appearance = dockAppearance(settings, p)
  const label = preset === "inline" && appearance.label === "icon" ? "value" : appearance.label
  const style = preset ?? (dock ? appearance.style : p.tray_style ?? settings.device_tray_style ?? defaultDeviceTrayStyle)
  const scale = p.dock_size ?? settings.dock_size ?? "normal"
  const custom = dock && !p.dock_size && settings.dock_icon_size
  const [height, normalMark] = custom ? [Math.max(24, custom + 6), custom]
    : scale === "compact" ? [26,20] : scale === "large" ? [42,31] : [34,26]
  // Keep the editable starter aligned with Badge::layout in the Windows taskbar.
  const inline = dock && style === "inline" && label !== "icon"
  const mark = inline && !custom ? (height === 26 ? 17 : height === 42 ? 25 : 21) : normalMark
  const font = inline ? clamp(Math.floor(mark / 4) + 9, 12, 17) : clamp(Math.floor(mark / 3) + 7, 12, 18)
  const gap = inline ? 3 : 2
  const pad = inline ? 3 : 2
  const nameWidth = label === "name" ? font * 7 + 5 : 0
  const valueWidth = label === "icon" ? 0 : Math.ceil(font * (inline ? 2.6 : 2.7)) + gap
  const layout: IconLayout = { version: 1,
    width: dock ? (valueWidth ? 2 * pad + mark : height) + nameWidth + valueWidth : 64,
    height: dock ? height : 64, items: [] }
  const side = dock ? mark : 64
  const inset = dock ? Math.floor((height - side) / 2) : 0
  const deviceIcon = (dock ? p.dock_icon : p.tray_icon) ?? null
  function put(kind: IconKind, patch: Partial<IconLayer>) {
    layout.items.push(fresh(layout, kind, dock, color, patch))
  }
  const box = faceBox(side, inset)
  const size = (n: number) => Math.max(1, Math.round(side * n / 64))
  const full = box(0,0,64,64)
  const weight = (dock ? settings.dock_symbol_weight : settings.tray_symbol_weight) ?? 100
  const roundedIcon = (dock ? settings.dock_rounded_icons : settings.tray_rounded_icons) ?? true
  const symbolColor = dock ? appearance.symbolColor : p.tray_symbol_color ?? settings.device_tray_symbol_color
  const digitColor = dock ? appearance.digitColor : p.tray_digit_color ?? settings.device_tray_digit_color
  const symbolTone = symbolColor ? { color: symbolColor, tone: "adaptive" as const } : { tone: "foreground" as const }
  const stroke = { roundedIcon, ...(weight === 100 ? {} : { iconWeight: weight }) }
  if (image && !preset) put("image", full)
  else switch (style) {
    case "inline":
      put("icon", { ...full, ...stroke, icon: deviceIcon, warning: true, ...symbolTone })
      break
    case "glyph":
      put("icon", { ...full, ...stroke, icon: deviceIcon, warning: true, tone: "adaptive" })
      break
    case "device": {
      const pair = devicePair(box, false)
      put("icon", { ...pair.icon, ...stroke, icon: deviceIcon, warning: true, ...symbolTone })
      put("bar", { ...pair.bar, radius: size(4), tone: "adaptive", trackAuto: true, trackOpacity: 25 })
      break
    }
    case "halo": {
      const symbol = 44 * (dock ? settings.dock_ring_symbol ?? 100 : 100) / 100
      const margin = (64 - symbol) / 2
      const track = dock ? settings.dock_ring_track ?? 25 : 25
      put("ring", { ...full, size: size(dock ? dockRingWidth(settings) : settings.tray_ring_width ?? 4),
        tone: "adaptive", trackAuto: true, trackOpacity: track })
      put("icon", { ...box(margin,margin,symbol,symbol), ...stroke, icon: deviceIcon, warning: true, ...symbolTone })
      break
    }
    case "ring":
      put("ring", { ...full, size: size(12), tone: "adaptive", trackAuto: true })
      break
    case "number":
      put("shape", { ...box(0,2,64,60), radius: size(14), warning: true })
      put("reading", { ...box(4,5,56,54), size: size(62), percent: false, warning: !!digitColor, ...(digitColor ? { color:digitColor } : {tone:"contrast" as const}) })
      break
    case "classic":
    case "battery": {
      const mono = style === "classic"
      put("shape", { ...box(0,8,56,48), radius: size(6), tone: "foreground",
        geometry: { ...baseShape, width: size(5), hollow: true } })
      put("shape", { ...box(58,22,6,20), radius: size(3), tone: "foreground" })
      put("bar", { ...box(8,16,40,32), radius: size(2), warning: !mono,
        tone: mono ? "foreground" : "adaptive", trackAuto: true, trackOpacity: mono ? 0 : 12 })
      break
    }
  }
  if (dock && label !== "icon") {
    for (const item of layout.items) item.x += pad-inset
    const left = pad + mark + gap
    if (nameWidth) put("name", { x: left, y: 0, w: nameWidth-5, h: height,
      align: "left", size: font, bold: false, tone: "foreground" })
    const rail = style === "inline"
    put("reading", { x: left+nameWidth, y: 0, w: valueWidth-gap, h: rail ? height - 2 * Math.floor(font / 5) : height,
      percent: true, size: font, bold:false, ...(digitColor ? {color:digitColor} : {tone:"foreground" as const}) })
    if (rail) put("bar", {x:left+nameWidth, y:Math.floor((height+font)/2)+1, w:valueWidth-gap,
      h:Math.floor((font+3)/7), radius:0, trackAuto:true, trackOpacity:22,
      tone:d.pref.dock_color || settings.dock_default_color ? "adaptive" : "foreground"})
  }
  return layout
}
