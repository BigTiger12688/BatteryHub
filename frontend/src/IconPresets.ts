import type { IconKind, IconLayer, IconLayout } from "./IconLayout"
import type { Device, Settings } from "./model"
import { baseChart, baseShape } from "./StudioLayers.ts"

export type Frame = Pick<IconLayout, "width" | "height">
export const meterFaces = [["classic", "经典"], ["battery", "彩色电池"], ["ring", "圆环"], ["number", "数字"]] as const
export const symbolFaces = [["device", "图标＋电量条"], ["glyph", "仅彩色图标"]] as const
export const fonts = ["Segoe UI", "Microsoft YaHei UI", "Arial", "Consolas"]
export const maxItems = 24
export const clamp = (n: number, min: number, max: number) => Math.min(max, Math.max(min, Math.round(n)))
export const words = (k: IconKind) => k === "name" || k === "reading" || k === "text"
export function fit(frame: Frame, item: IconLayer): IconLayer {
  const w = clamp(item.w, 1, frame.width), h = clamp(item.h, 1, frame.height)
  return { ...item, w, h, x: clamp(item.x, 0, frame.width - w), y: clamp(item.y, 0, frame.height - h) }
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
  const w = reading ? layout.width * .88 : kind === "bar" || words(kind) ? layout.width * .7 : side * .78
  const h = kind === "bar" ? side * .13 : reading ? side * .8 : words(kind) ? side * .54 : side * .78
  return fit(layout, {
    kind, id: nextId(layout.items), w, h, x: (layout.width - w) / 2, y: (layout.height - h) / 2,
    size: kind === "ring" ? (dock ? 4 : 9) : Math.round(side * (reading ? .94 : .42)), bold: true,
    ...(words(kind) && { fitText: true }),
    percent: dock, align: "center", color, track: "#485366", font: fonts[0],
    text: "BT", opacity: 100, radius: 4, icon: null,
    ...(kind === "history" && { chart: { ...baseChart, width: dock ? 2 : 4 },
      w: layout.width * .88, h: layout.height * .68 }),
    warning: kind === "bar" || kind === "reading" || kind === "ring", ...patch,
  })
}

// Translate a built-in face to ordinary, independently selectable layers.
// Layer edits are saved to a new canvas. The underlying preset stays intact
// so removing the override restores its original appearance and colour.
export function starter(d: Device, settings: Settings, dock: boolean, color: string,
  image: string | null, preset?: Settings["tray_style"]): IconLayout {
  const p = d.pref
  const label = p.dock_label ?? "value"
  const style = preset ?? (dock ? p.dock_style ?? "glyph" : p.tray_style ?? settings.device_tray_style ?? "device")
  const scale = p.dock_size ?? settings.dock_size ?? "normal"
  const [height, mark, font, gap] = scale === "compact" ? [26,20,12,4] : scale === "large" ? [42,31,16,7] : [34,26,14,5]
  const nameWidth = label === "name" ? font * 7 + gap : 0
  const valueWidth = label === "icon" ? 0 : font * 3 + gap
  const layout: IconLayout = { version: 1,
    width: dock ? height + nameWidth + valueWidth : 64,
    height: dock ? height : 64, items: [] }
  const side = dock ? mark : 64
  const inset = dock ? Math.floor((height - side) / 2) : 0
  const deviceIcon = (dock ? p.dock_icon : p.tray_icon) ?? null
  function put(kind: IconKind, patch: Partial<IconLayer>) {
    layout.items.push(fresh(layout, kind, dock, color, patch))
  }
  // Round shared edges, not lengths, in the same 64-unit design grid.
  function box(x: number, y: number, w: number, h: number) {
    const edge = (n: number) => Math.round(side * n / 64)
    return { x: inset + edge(x), y: inset + edge(y),
      w: edge(x + w) - edge(x), h: edge(y + h) - edge(y) }
  }
  const size = (n: number) => Math.max(1, Math.round(side * n / 64))
  const full = box(0,0,64,64)
  if (image && !preset) put("image", full)
  else switch (style) {
    case "glyph":
      put("icon", { ...full, icon: deviceIcon, warning: true, tone: "adaptive" })
      break
    case "device":
      put("icon", { ...box(0,0,64,48), icon: deviceIcon, tone: "foreground", iconFit: "wide" })
      put("bar", { ...box(4,56,56,8), radius: size(4), tone: "adaptive", trackAuto: true })
      break
    case "ring":
      put("ring", { ...full, size: size(12), tone: "adaptive", trackAuto: true })
      break
    case "number":
      put("shape", { ...box(0,2,64,60), radius: size(14), warning: true })
      put("reading", { ...box(4,5,56,54), size: size(62), percent: false, tone: "contrast", warning: false })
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
    const left = inset + mark + gap
    if (nameWidth) put("name", { x: left, y: 0, w: nameWidth-gap, h: height,
      align: "left", size: font, bold: false, tone: "foreground" })
    put("reading", { x: left+nameWidth, y: 0, w: valueWidth-gap, h: height,
      percent: true, size: font, tone: "foreground" })
  }
  return layout
}
