/**
 * All coordinates are logical design units. The renderer and pointer conversion
 * share the same box, including after moving a WebView to a different monitor.
 */
export const kinds = [
  "icon", "name", "status", "connection", "reading", "bar", "ring",
  "cells", "runtime", "health", "voltage", "updated", "text", "shape",
] as const
export type Kind = typeof kinds[number]
export type Target = "overview" | "tray"
export type Point = [number, number]
export type Layer = {
  kind: Kind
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
}
export type Design = {
  height: number
  radius: number
  outline?: Point[]
  background: string
  gradient: string
  ink: string
  items: Layer[]
}
export type Pair = Partial<Record<Target, Design>>
export type Layouts = Pair & { byDevice?: Record<string, Pair> }
export const layoutByteLimit = 2 * 1024 * 1024
export const width = { overview: 360, tray: 326 }
export const heights = { overview: [88, 280], tray: [48, 220] } as const
export const maxLayers = 32
const sizes: Record<Kind, [number, number, number]> = {
  icon: [36, 36, 16], name: [166, 24, 16], status: [100, 20, 13],
  connection: [96, 20, 13], reading: [88, 38, 28], bar: [180, 8, 4],
  ring: [54, 54, 7], cells: [180, 22, 12], runtime: [150, 22, 12],
  health: [134, 22, 12], voltage: [74, 22, 13], updated: [88, 22, 12],
  text: [108, 24, 15], shape: [80, 36, 12],
}
export const clamp = (value: number, min: number, max: number) =>
  Math.max(min, Math.min(max, Math.round(value)))

export function layer(kind: Kind, x: number, y: number, patch: Partial<Layer> = {}): Layer {
  const [w, h, size] = sizes[kind]
  return {
    kind, x, y, w, h, size, bold: kind === "name" || kind === "reading",
    align: "left", color: "", opacity: kind === "shape" ? 25 : 100, text: "", ...patch,
  }
}

export function fit(item: Layer, target: Target, height: number): Layer {
  const w = clamp(item.w, 8, width[target])
  const h = clamp(item.h, 4, height)
  return {
    ...item, w, h,
    x: clamp(item.x, 0, width[target] - w),
    y: clamp(item.y, 0, height - h),
  }
}

export function template(target: Target): Design {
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

function parseDesign(input: unknown, target: Target): Design | undefined {
  if (!object(input) || !Array.isArray(input.items)) return
  const [min, max] = heights[target]
  const height = clamp(number(input.height, min), min, max)
  const items: Layer[] = []
  for (const value of input.items.slice(0, maxLayers)) {
    if (!object(value) || !kinds.includes(value.kind as Kind)) continue
    const item = layer(value.kind as Kind, number(value.x, 0), number(value.y, 0))
    items.push(fit({
      ...item, w: number(value.w, item.w), h: number(value.h, item.h),
      size: clamp(number(value.size, item.size), 0, 64),
      align: value.align === "center" || value.align === "right" ? value.align : "left",
      bold: value.bold === true, color: color(value.color),
      opacity: clamp(number(value.opacity, 100), 5, 100),
      text: typeof value.text === "string" ? value.text.slice(0, 96) : "",
    }, target, height))
  }
  if (input.items.length && !items.length) return
  const d: Design = {
    background: color(input.background), gradient: color(input.gradient), ink: color(input.ink),
    height, radius: clamp(number(input.radius, 12), 0, 140), items,
  }
  if (Array.isArray(input.outline) && input.outline.length >= 3 && input.outline.length <= 16 &&
      input.outline.every(point => Array.isArray(point) && point.length === 2 && point.every(Number.isFinite))) {
    d.outline = input.outline.map(([x, y]) => [clamp(x, 0, 100), clamp(y, 0, 100)])
  }
  return d
}

function parsePair(value: Record<string, unknown>): Pair {
  return {
    overview: parseDesign(value.overview, "overview"),
    tray: parseDesign(value.tray, "tray"),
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
          if (pair.overview || pair.tray) pairs.set(key, pair)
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

export function writeLayouts({ overview, tray, byDevice }: Layouts) {
  const pairs = Object.entries(byDevice || {}).filter(([key, pair]) => key && (pair.overview || pair.tray))
  if (!overview && !tray && !pairs.length) return ""
  return JSON.stringify({ version: 1, overview, tray, byDevice: pairs.length ? Object.fromEntries(pairs) : undefined })
}

export function position(item: Layer, target: Target, height: number) {
  return {
    left: item.x / width[target] * 100 + "%", top: item.y / height * 100 + "%",
    width: item.w / width[target] * 100 + "%", height: item.h / height * 100 + "%",
  }
}
