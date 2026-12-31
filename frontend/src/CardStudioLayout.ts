import { baseChart, baseGauge, chartMetrics, openSpot, parseChart, parseGauge, parseGeometry,
  type ChartMetric, type ChartStyle, type GaugeStyle, type Geometry, type Point } from "./StudioLayers.ts"
import { deviceSymbol } from "./deviceSymbols.ts"
import { fontName } from "./StudioFonts.ts"
import { accepts, activeRule, baseOnly, type Condition, type Rule } from "./batteryRules.ts"
import type { Device } from "./model"
export type { Point }

/**
 * All coordinates are logical design units. The renderer and pointer conversion
 * share the same box, including after moving a WebView to a different monitor.
 */
export const kinds = [
  "icon", "name", "status", "connection", "reading", "bar", "ring",
  "cells", "runtime", "health", "voltage", "batteryInfo", "lowAlert", "updated", "text", "shape",
  "history", "historyStats",
  "image", "gif", "svg", "divider", "statusLight", "scale", "tag", "corners",
  "hoverTitle", "refresh", "pin", "settings", "inspect", "open",
] as const
export type Kind = typeof kinds[number]
export const hoverControls: readonly Kind[] = ["hoverTitle", "refresh", "pin", "settings", "inspect", "open"]
export type Target = "overview" | "tray" | "hover"
export const detailKinds: readonly Kind[] = ["connection", "batteryInfo", "lowAlert", "updated"]
export const mediaKinds = ["image","gif","svg"] as const
export type MediaKind = typeof mediaKinds[number]
export const isMedia = (kind: Kind): kind is MediaKind => kind === "image" || kind === "gif" || kind === "svg"
export const decorations: readonly Kind[] = [...mediaKinds, "divider", "statusLight", "scale", "tag", "corners"]
export type CardMedia = { id:string; mime:string }
export type ImageContour = { media: CardMedia; background: boolean; removeMatte: boolean }
export function validMedia(kind:Kind, value:unknown): value is CardMedia {
  if (!object(value) || typeof value.id !== "string" || !/^[a-f0-9]{64}$/.test(value.id)) return false
  if (kind === "image") return ["image/png","image/jpeg","image/webp"].some(m=>value.mime===m)
  return kind === "svg" ? value.mime==="image/svg+xml" : kind === "gif" && value.mime==="image/gif"
}
// A contour is a static, content-addressed source. The extracted alpha and
// any object URL are transient and must not become part of a saved design.
export function validContourMedia(value: unknown): value is CardMedia {
  return (validMedia("image", value) || validMedia("svg", value)) &&
    Object.keys(value).every(key => key === "id" || key === "mime")
}

function validContour(value: unknown): value is ImageContour {
  return object(value) && validContourMedia(value.media) &&
    typeof value.background === "boolean" && typeof value.removeMatte === "boolean" &&
    Object.keys(value).every(key => key === "media" || key === "background" || key === "removeMatte")
}
export type Layer = {
  kind: Kind
  // Match the component's stable name, never its array position. A missing
  // left earbud must not turn a left-only layer into a right-ear reading.
  media?: CardMedia
  mediaFit?: "contain" | "cover" | "fill"
  lineStyle?: "solid" | "dashed" | "dotted"
  vertical?: boolean
  cell?: string
  cellView?: "name" | "value" | "state"
  icon?: string
  pixel?: boolean
  stroke?: number
  geometry?: Geometry
  chart?: ChartStyle
  gauge?: GaugeStyle
  track?: string
  trackOpacity?: number
  metric?: ChartMetric
  x: number
  y: number
  w: number
  h: number
  size: number
  bold: boolean
  align: "left" | "center" | "right"
  color: string
  opacity: number
  text: string
  font?: string
  showLabel?: boolean
  showIcon?: boolean
}
export type Design = {
  rules?: Rule<Design>[]
  // A hover design with a width describes the entire popup, edge to edge.
  // Previously only the inner 326px card was stored.
  width?: number
  height: number
  radius: number
  outline?: Point[]
  mask?: ImageContour
  // Preserve this selection even while the mask supplies the visible artwork.
  backgroundImage?: CardMedia
  background: string
  gradient: string
  ink: string
  items: Layer[]
}
export type Pair = Partial<Record<Target, Design>>
export type Layouts = Pair & { byDevice?: Record<string, Pair> }
export const layoutByteLimit = 2 * 1024 * 1024
export const width = { overview: 360, tray: 326, hover: 326 }
export const heights = { overview: [88, 280], tray: [48, 220], hover: [48, 420] } as const
export const popupBounds = { width: [64, 1280], height: [32, 960] } as const
export const maxLayers = 32
export const layerLimit = (target: Target) => target === "hover" ? 48 : maxLayers
const sizes: Record<Kind, [number, number, number]> = {
  icon: [36, 36, 16], name: [166, 24, 16], status: [100, 20, 13],
  connection: [96, 20, 13], reading: [88, 38, 28], bar: [180, 8, 4],
  ring: [54, 54, 7], cells: [180, 22, 12], runtime: [150, 22, 12],
  health: [134, 22, 12], voltage: [74, 22, 13], updated: [88, 22, 12],
  batteryInfo: [220, 22, 12], lowAlert: [148, 22, 12],
  text: [108, 24, 15], shape: [80, 36, 12],
  image: [84,60,0], gif: [64,64,0], svg: [52,52,0], divider: [154,8,1],
  statusLight: [22,22,0], scale: [180,22,0], tag: [78,24,12], corners: [104,46,2],
  history: [196, 62, 12], historyStats: [158, 22, 12],
  hoverTitle: [172, 32, 14], refresh: [32, 32, 15], pin: [32, 32, 15],
  settings: [88, 32, 13], inspect: [128, 32, 13], open: [124, 32, 13],
}
export const clamp = (value: number, min: number, max: number) =>
  Math.max(min, Math.min(max, Math.round(value)))

// A gauge and a centred value are independent, draggable layers. When they
// share the centre, the value owns that space even without a fresh sample.
export function ringLabels(items: Layer[]) {
  const labels = new Map<Layer, Layer>()
  const clocks = new Set<Layer>()
  for (const ring of items) {
    if (ring.kind !== "ring" || !ring.opacity) continue
    const diameter = Math.min(ring.w, ring.h)
    const cx = ring.x + ring.w / 2, cy = ring.y + ring.h / 2
    const label = items.find(l => l.kind === "reading" && l.opacity > 0 &&
      l.x <= cx && cx <= l.x + l.w && l.y <= cy && cy <= l.y + l.h)
    if (!label) continue
    labels.set(ring, label)
    // Reserve the area above the text for a small history clock. For very
    // small or off-centre layouts, retain the inline history prefix instead.
    if (ring.opacity >= 60 && diameter >= 40 && ring.size <= 10 &&
        label.align === "center" && Math.abs(label.x + label.w / 2 - cx) <= diameter * .1 &&
        label.y + label.h / 2 - label.size * .6 >= cy - diameter * .16)
      clocks.add(label)
  }
  return { labels, clocks }
}

export function layer(kind: Kind, x: number, y: number, patch: Partial<Layer> = {}): Layer {
  const [w, h, size] = sizes[kind]
  return {
    kind, x, y, w, h, size, bold: kind === "name" || kind === "reading",
    align: hoverControls.includes(kind) && kind !== "hoverTitle" ? "center" : "left",
    color: "", opacity: kind === "shape" ? 25 : 100, text: "",
    ...(kind === "divider" && {lineStyle:"solid" as const,vertical:false}),
    ...(kind === "tag" && {align:"center" as const,bold:true}),
    ...(isMedia(kind) && {mediaFit:"contain" as const}),
    ...(kind === "history" || kind === "historyStats" ? { chart: baseChart } : {}),
    ...(kind === "ring" || kind === "bar" ? { gauge: baseGauge } : {}),
    ...(kind === "refresh" || kind === "pin" ? { showLabel: false } : {}),
    ...patch,
  }
}

export function fit(item: Layer, target: Target, height: number, canvasWidth = width[target]): Layer {
  const w = clamp(item.w, 8, canvasWidth)
  const h = clamp(item.h, 4, height)
  return {
    ...item, w, h,
    x: clamp(item.x, 0, canvasWidth - w),
    y: clamp(item.y, 0, height - h),
  }
}

export function cellKey(value: unknown): value is string {
  return typeof value === "string" && value.trim().length > 0 && value.length <= 96 &&
    !/[\u0000-\u001f\u007f]/.test(value)
}

// Keep every new component inside the original layer's rectangle. Choose
// rows when the author has already made a tall, narrow component list.
export function splitCells(item: Layer, names: string[]): Layer[] | undefined {
  if (item.kind !== "cells" || item.cell || names.length < 2 ||
      names.some(name => !cellKey(name)) || new Set(names).size !== names.length) return
  const gap = 4, count = names.length
  const vertical = item.h >= count * (item.size * 1.2 + gap) && item.w < item.h * 2
  const length = vertical ? item.h : item.w
  const usable = length - gap * (count - 1)
  if (usable < count * (vertical ? 4 : 8)) return
  return names.map((cell,i) => {
    const start = Math.round(i * usable / count)
    const size = Math.round((i+1) * usable / count) - start
    const offset = start + gap*i
    const axis = vertical ? { y:item.y+offset,h:size } : { x:item.x+offset,w:size }
    return { ...item,cell,...axis }
  })
}

// Match the CSS polygon's nonzero winding rule. Even when all four corners
// are inside, a concave notch can run through the middle of a chart.
function insidePolygon(points: Point[], x: number, y: number, w: number, h: number) {
  const cx = x + w / 2, cy = y + h / 2
  let winding = 0
  let [a, b] = points[points.length - 1]
  for (const [u, v] of points) {
    const dx = u - a, dy = v - b
    const cross = dx * (cy - b) - dy * (cx - a)
    if (b <= cy && v > cy && cross > 0) winding++
    if (b > cy && v <= cy && cross < 0) winding--
    // Test the box axes and edge normal. Touching the border is fine.
    if (Math.min(a, u) < x + w && Math.max(a, u) > x &&
        Math.min(b, v) < y + h && Math.max(b, v) > y &&
        2 * Math.abs(cross) < Math.abs(dx) * h + Math.abs(dy) * w) return false
    a = u
    b = v
  }
  return winding !== 0
}

export function cardSpot(design: Design, target: Target, item: Layer, others = design.items) {
  const w = design.width ?? width[target], h = design.height
  const points = design.outline?.map<Point>(([x, y]) => [x * w / 100, y * h / 100])
  const r = Math.min(design.radius, w / 2, h / 2)
  function inside(x: number, y: number) {
    if (points) return insidePolygon(points, x, y, item.w, item.h)
    const dx = Math.max(0, r - x, x + item.w - (w - r))
    const dy = Math.max(0, r - y, y + item.h - (h - r))
    return dx * dx + dy * dy <= r * r
  }
  return openSpot(item, w, h, others.filter(l=>l.kind !== "corners"), 4, points || r ? inside : undefined)
}

// Offer a single undoable move for a covered field. Never enlarge a popup
// or move existing artwork just because a layer was added or dragged.
export function separateLayer(design: Design, target: Target, index: number, reserveCells: boolean) {
  const item = design.items[index]
  if (!item || item.kind === "shape" || item.kind === "corners") return
  const others = design.items.filter((l, i) => i !== index && l.kind !== "shape" && l.kind !== "corners" &&
    (reserveCells || l.kind !== "cells") && l.opacity)
  const collision = others.some(l => {
    // The default popup intentionally centres a reading inside the ring.
    if ((l.kind === "reading" && item.kind === "ring") || (l.kind === "ring" && item.kind === "reading")) return false
    return item.x < l.x + l.w && item.x + item.w > l.x && item.y < l.y + l.h && item.y + item.h > l.y
  })
  if (!collision) return
  const w = design.width ?? width[target]
  let height = design.height
  let next = cardSpot(design, target, item, others)
  if (!next) {
    if (design.outline || design.mask) return
    const limit = target === "hover" && design.width != null ? popupBounds.height[1] : heights[target][1]
    const y = Math.max(...others.map(l => l.y + l.h)) + 8
    if (y + item.h > limit) return
    height = Math.min(limit, Math.max(height, y + item.h + 12))
    // Growing a pill also changes its effective corner radius. Don't offer
    // a bottom row that would clip the newly moved layer.
    const bottom = { ...item, x: Math.round((w - item.w) / 2), y }
    next = cardSpot({ ...design, height }, target, bottom, others)
    if (!next || next.y < y - 8) return
  }
  const items = design.items.slice()
  items[index] = next
  return { ...design, height, items }
}

export function template(target: Target): Design {
  if (target === "hover") return hoverTemplate()
  const base = { background: "", gradient: "", ink: "" }
  return target === "overview" ? {
    ...base, height: 156, radius: 16,
    items: [
      layer("icon", 20, 22),
      layer("name", 70, 17, { w: 264, size: 17 }),
      layer("connection", 70, 42),
      layer("status", 172, 42, { w: 164 }),
      layer("reading", 20, 76, { w: 149, h: 42, size: 31 }),
      layer("cells", 172, 94, { w: 168, align: "right" }),
      layer("bar", 20, 127, { w: 320 }),
    ],
  } : {
    ...base, height: 68, radius: 12,
    items: [
      layer("icon", 12, 20, { w: 28, h: 28 }),
      layer("name", 53, 11, { w: 194, size: 15 }),
      layer("status", 53, 36, { w: 194, size: 12 }),
      layer("ring", 260, 8, { w: 52, h: 52 }),
      layer("reading", 264, 23, { w: 44, h: 22, size: 12, align: "center" }),
    ],
  }
}

type HoverSettings = { hover_percent: boolean; record: boolean; hover_runtime: boolean }

// The built-in card adapts its optional fields to the device. Turn its visible
// parts into real layers rather than an image, so even a small edit is possible.
export function builtInCard(target: Target, settings: HoverSettings & { card_runtime: boolean },
  device?: Pick<Device,"batteries"|"health"|"millivolts">, pixel = false): Design {
  const artwork = pixel ? {pixel:true} : {}
  if (target === "hover") return editablePopup(hoverTemplate(undefined, settings, pixel))
  const cells = !!device?.batteries?.length
  const base = template(target)
  if (target === "tray") {
    const runtime = settings.record && settings.hover_runtime
    return { ...base, items:[
      layer("shape",10,16,{w:36,h:36,opacity:9,size:9}),
      layer("icon",17,23,{...artwork,w:22,h:22}),
      layer("name",56,cells && runtime ? 4 : 10,{w:194,h:22,size:14}),
      layer(cells ? "cells" : "status",56,cells && runtime ? 26 : 36,
        { w:runtime && !cells ? 98 : 194,h:18,size:12 }),
      ...(runtime ? [cells ? layer("runtime",56,45,{w:194,h:18,size:11})
        : layer("runtime",157,36,{ w:95,h:20,size:11,align:"right" })] : []),
      ...base.items.filter(l => l.kind === "ring" || (l.kind === "reading" && settings.hover_percent !== false)),
    ]}
  }
  const runtime = settings.record && settings.card_runtime
  const extra = cells ? "cells" : device?.health != null ? "health" : (device?.millivolts ?? 0)>0 ? "voltage" : "cells"
  return { ...base, height:160, items:[
    layer("shape",22,20,{w:48,h:48,opacity:9,size:12}),
    layer("icon",pixel ? 30 : 33,pixel ? 28 : 31,{...artwork,w:pixel ? 32 : 26,h:pixel ? 32 : 26}),
    layer("name",84,20,{w:250,size:16}),
    layer("connection",84,48,{w:90,size:12}),
    layer("status",180,48,{w:158,size:12}),
    layer("reading",22,89,{w:100,h:34,size:28,bold:false}),
    ...(runtime ? [layer("runtime",128,extra === "cells" ? 77 : 96,
      {w:extra === "cells" ? 210 : 98,h:22,size:11,align:extra === "cells" ? "right" : "left"})] : []),
    extra === "cells" ? layer("cells",128,runtime ? 101 : 96,{w:210,size:12,align:"right"})
      : layer(extra,runtime ? 230 : 146,96,{w:runtime ? 108 : 192,size:12,align:"right"}),
    layer("bar",22,134,{w:316,h:6,size:3}),
  ]}
}

export function hoverField(kind: Kind) {
  return layer(kind, 0, 0, { w: 294, h: 24, size: 12, align: "right" })
}

// A previous tray design becomes the starting point, never a nested, locked
// card. Once edited, the whole canvas is saved independently of the list.
export function hoverTemplate(tray?: Design, settings?: HoverSettings, pixel = false): Design {
  if (tray?.rules?.length) return {
    ...hoverTemplate(baseOnly(tray), settings),
    rules: tray.rules.map(r => ({ condition: r.condition, design: hoverTemplate(r.design, settings) })),
  }
  const record = settings?.record !== false
  const runtime = record && settings?.hover_runtime !== false
  const base = tray ?? {
    height: 68, radius: 14, background: "", gradient: "", ink: "",
    items: [
      // A saved tray or hover card owns its icon style, even in a pixel theme.
      layer("icon", 16, 18, { w: 32, h: 32, ...(pixel && { pixel: true }) }),
      layer("name", 60, 12, { w: 194, size: 15 }),
      layer("status", 60, 36, { w: 194, size: 12 }),
      layer("ring", 260, 13, { w: 50, h: 50 }),
      ...(settings?.hover_percent === false ? [] :
        [layer("reading", 263, 27, { w: 44, h: 22, size: 12, align: "center" })]),
    ],
  }
  // Keep existing compact fields where the user placed them. Adding a
  // label to an inherited 88px clock would push its time out of view.
  const items: Layer[] = base.items.map(item => detailKinds.includes(item.kind)
    ? { ...item, showLabel: false } : { ...item })
  const needs = (kind: Kind) => !items.some(l => l.kind === kind)
  // LayoutSizes::detail reserves the same height for the native popup.
  const extra = record ? 168 : 36
  let y = base.height
  const link = needs("connection"), battery = needs("batteryInfo")
  if (link) items.push({ ...hoverField("connection"), x:16, y, w:battery ? 92 : 294, align:"left", showLabel:false })
  if (battery) items.push({ ...hoverField("batteryInfo"), x:link ? 112 : 16, y, w:link ? 198 : 294, showLabel:false })
  if (link || battery) y += 24
  if (runtime && needs("runtime")) {
    items.push({ ...hoverField("runtime"), x:16, y, showLabel:true })
    y += 24
  }
  if (record && needs("history")) {
    if (needs("historyStats")) {
      items.push(layer("historyStats",16,y,{w:294,h:22,size:12,metric:"period",showLabel:true,align:"right"}))
      y += 26
    }
    items.push(layer("history",16,y,{w:294,h:base.height + extra - y - 16,showLabel:true,chart:{...baseChart,auto:true}}))
  }
  return { ...base, height: base.height + extra, items }
}

// Only expand a legacy layout in the editor. Merely visiting it or editing
// another device must not save a new design or change any inheritance.
export function editablePopup(body: Design): Design {
  if (body.width != null) return body
  if (body.rules?.length) return {
    ...editablePopup(baseOnly(body)),
    rules: body.rules.map(r => ({ condition: r.condition, design: editablePopup(r.design) })),
  }
  const height = body.height + 112
  return {
    ...body, width: 344, height,
    items: [
      ...body.items.map(l => ({ ...l, x: l.x + 9, y: l.y + 57 })),
      layer("hoverTitle", 16, 11, { w: 234, bold: true }),
      layer("refresh", 264, 11),
      layer("pin", 300, 11),
      layer("settings", 8, height - 44),
      layer("inspect", 202, height - 44, { w: 134 }),
    ],
  }
}

export function cardOnly(design: Design): Design {
  const items = design.items.filter(l => !hoverControls.includes(l.kind))
  // Undo the original insets only while the card still fits its old box.
  // Never crop custom artwork or discard an explicitly chosen new width.
  if (design.width === 344 && design.height >= 160 &&
      items.every(l => l.x >= 9 && l.x + l.w <= 335 && l.y >= 57 && l.y + l.h <= design.height - 55)) {
    return { ...design, width: 326, height: design.height - 112,
      items: items.map(l => ({ ...l, x: l.x - 9, y: l.y - 57 })) }
  }
  return { ...design, items }
}

export function resizePopup(base: Design, w: number, h: number, scale: boolean): Design {
  const nextWidth = clamp(w, ...popupBounds.width)
  const height = clamp(h, ...popupBounds.height)
  const sx = nextWidth / (base.width ?? width.hover), sy = height / base.height
  // Scale type by the square root of the area change. Entering width and
  // height separately should give the same result as dragging one corner,
  // apart from rounding. The ring's stroke is already relative to its SVG.
  const sizeFactor = Math.sqrt(sx * sy)
  const items = base.items.map(l => fit(scale ? {
    ...l, x: l.x * sx, y: l.y * sy, w: l.w * sx, h: l.h * sy,
    size: l.kind === "ring" ? l.size : clamp(l.size * sizeFactor, l.size ? 1 : 0, 64),
    ...(l.geometry?.width && { geometry: { ...l.geometry, width: clamp(l.geometry.width * sizeFactor, 1, 32) } }),
    ...(l.chart && l.kind === "history" && { chart: { ...l.chart, width: clamp(l.chart.width * sizeFactor, 1, 16) } }),
  } : l, "hover", height, nextWidth))
  return { ...base, width: nextWidth, height, items }
}

function object(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === "object" && !Array.isArray(value)
}

function number(value: unknown, fallback: number) {
  return typeof value === "number" && Number.isFinite(value) ? value : fallback
}

// Settings can come from an older build or a hand-edited file. Never turn an
// arbitrary setting into a URL, CSS expression, element type or HTML string.
function color(value: unknown) {
  return typeof value === "string" && /^#[0-9a-f]{6}$/i.test(value) ? value : ""
}

function decoration(kind:Kind, value:Record<string,unknown>): Partial<Layer> {
  if(isMedia(kind)){
    const asset=value.media
    return {
      ...(validMedia(kind,asset) && {media:{id:asset.id,mime:asset.mime}}),
      mediaFit:value.mediaFit==="cover" || value.mediaFit==="fill" ? value.mediaFit : "contain",
    }
  }
  if(kind==="divider") return {
    lineStyle:value.lineStyle==="dotted" || value.lineStyle==="dashed" ? value.lineStyle : "solid",
    vertical:value.vertical===true,
  }
  if(kind==="tag" && color(value.track)) return {track:color(value.track)}
  return {}
}

function parseDesign(input: unknown, target: Target, allowRules = true): Design | undefined {
  if (!object(input) || !Array.isArray(input.items)) return
  const mask = input.mask
  if (mask !== undefined && (input.outline !== undefined || !validContour(mask))) return
  const backgroundImage = input.backgroundImage
  if (backgroundImage !== undefined && !validContourMedia(backgroundImage)) return
  const popup = target === "hover" && typeof input.width === "number" && Number.isFinite(input.width)
  const canvasWidth = popup ? clamp(Number(input.width), ...popupBounds.width) : width[target]
  const [min, max] = popup ? popupBounds.height : heights[target]
  const height = clamp(number(input.height, min), min, max)
  const items: Layer[] = []
  for (const value of input.items.slice(0, layerLimit(target))) {
    if (!object(value) || !kinds.includes(value.kind as Kind)) continue
    const control = hoverControls.includes(value.kind as Kind)
    if (control && !popup) continue
    const item = layer(value.kind as Kind, number(value.x, 0), number(value.y, 0))
    const icon = item.kind === "icon" && deviceSymbol(value.icon)
    const font = fontName(value.font)
    items.push(fit({
      ...item, ...decoration(item.kind,value), w: number(value.w, item.w), h: number(value.h, item.h),
      ...(item.kind === "cells" && cellKey(value.cell) && { cell:value.cell }),
      ...(item.kind === "cells" && (value.cellView === "name" || value.cellView === "value" ||
        value.cellView === "state") && { cellView:value.cellView }),
      ...(icon && { icon }),
      ...(item.kind === "icon" && value.stroke != null && { stroke: clamp(number(value.stroke, 1.75)*4, 3, 16) / 4 }),
      ...(item.kind === "icon" && value.pixel === true && { pixel: true }),
      ...(item.kind === "shape" && value.geometry ? { geometry: parseGeometry(value.geometry) } : {}),
      ...(item.chart && { chart: parseChart(value.chart) }),
      ...(item.gauge && {
        gauge: parseGauge(value.gauge),
        ...(color(value.track) && { track: color(value.track) }),
        ...(value.trackOpacity != null && { trackOpacity: clamp(number(value.trackOpacity, 16), 0, 100) }),
      }),
      ...(item.kind === "historyStats" && chartMetrics.some(m => m === value.metric) ? { metric: value.metric as ChartMetric } : {}),
      size: clamp(number(value.size, item.size), item.kind==="divider" || item.kind==="corners" ? 1 : 0, 64),
      align: value.align === "center" || value.align === "right" ? value.align : "left",
      bold: value.bold === true, color: color(value.color),
      opacity: clamp(number(value.opacity, 100), 5, 100),
      text: typeof value.text === "string" ? value.text.slice(0, 96) : "",
      ...(font && { font }),
      ...(typeof value.showLabel === "boolean" ? { showLabel: value.showLabel } : {}),
      ...(control && typeof value.showIcon === "boolean" ? { showIcon: value.showIcon } : {}),
      ...(control && value.showIcon === false && { showLabel: true }),
    }, target, height, canvasWidth))
  }
  if (input.items.length && !items.length) return
  const d: Design = {
    ...(popup && { width: canvasWidth }),
    ...(mask && { mask }),
    ...(backgroundImage && { backgroundImage }),
    background: color(input.background), gradient: color(input.gradient), ink: color(input.ink),
    height, radius: clamp(number(input.radius, 12), 0, 140), items,
  }
  if (Array.isArray(input.outline) && input.outline.length >= 3 && input.outline.length <= 16 &&
      input.outline.every(point => Array.isArray(point) && point.length === 2 && point.every(Number.isFinite))) {
    d.outline = input.outline.map(([x, y]) => [clamp(x, 0, 100), clamp(y, 0, 100)])
  }
  if (allowRules && Array.isArray(input.rules)) {
    const rules: Rule<Design>[] = []
    for (const raw of input.rules.slice(0, 109)) {
      if (!object(raw) || !object(raw.condition)) continue
      const c = raw.condition as Condition
      if (!accepts(rules, c)) continue
      const design = parseDesign(raw.design, target, false)
      if (design) rules.push({ condition: c.kind === "range" ? { kind: c.kind, min: c.min, max: c.max } : { kind: c.kind }, design })
    }
    if (rules.length) d.rules = rules
  }
  return d
}

function parsePair(value: Record<string, unknown>): Pair {
  const hover = parseDesign(value.hover, "hover")
  return {
    overview: parseDesign(value.overview, "overview"),
    tray: parseDesign(value.tray, "tray"),
    ...(hover && { hover }),
  }
}

// Device keys come from applications and drivers. Even names that match
// Object.prototype must remain ordinary entries, never inherited defaults.
export function devicePair(layouts: Layouts, key: string) {
  return layouts.byDevice && Object.hasOwn(layouts.byDevice, key) ? layouts.byDevice[key] : undefined
}

export function resolveDesign(layouts: Layouts, target: Target, key: string) {
  return devicePair(layouts, key)?.[target] ?? layouts[target]
}

export function resolveHover(layouts: Layouts, key: string, settings?: HoverSettings): Design {
  return resolveDesign(layouts, "hover", key) ?? hoverTemplate(resolveDesign(layouts, "tray", key), settings)
}

export function displayDesign(layouts: Layouts, target: Target, d: Device, settings?: HoverSettings, pixel = false) {
  const root = resolveDesign(layouts, target, d.key)
  if (root) return activeRule(root.rules, d)?.design ?? root
  if (target === "hover") {
    const tray = resolveDesign(layouts, "tray", d.key)
    return editablePopup(hoverTemplate(tray && (activeRule(tray.rules, d)?.design ?? baseOnly(tray)), settings, pixel))
  }
}

function hasDesign(pair: Pair) {
  return !!(pair.overview || pair.tray || pair.hover)
}

export function readLayouts(serialized?: string): Layouts {
  if (!serialized || serialized.length > layoutByteLimit ||
      new TextEncoder().encode(serialized).length > layoutByteLimit) return {}
  try {
    const data: unknown = JSON.parse(serialized)
    if (object(data) && data.version === 1) {
      const layouts: Layouts = parsePair(data)
      if (object(data.byDevice)) {
        const pairs = new Map<string, Pair>()
        for (const [key, raw] of Object.entries(data.byDevice)) {
          if (!key || !object(raw)) continue
          const pair = parsePair(raw)
          if (hasDesign(pair)) pairs.set(key, pair)
        }
        if (pairs.size) layouts.byDevice = Object.fromEntries(pairs)
      }
      return layouts
    }
  } catch {
    // A broken card configuration must never prevent opening the settings.
  }
  return {}
}

export function writeLayouts({ overview, tray, hover, byDevice }: Layouts) {
  const pairs = Object.entries(byDevice || {}).filter(([key, pair]) => key && hasDesign(pair))
  if (!overview && !tray && !hover && !pairs.length) return ""
  return JSON.stringify({ version: 1, overview, tray, hover, byDevice: pairs.length ? Object.fromEntries(pairs) : undefined })
}

export function position(item: Layer, target: Target, height: number, canvasWidth = width[target]) {
  return {
    left: item.x / canvasWidth * 100 + "%", top: item.y / height * 100 + "%",
    width: item.w / canvasWidth * 100 + "%", height: item.h / height * 100 + "%",
  }
}
