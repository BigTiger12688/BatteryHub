import shapes from "./StudioShapes.json" with { type: "json" }

type Box = { x: number; y: number; w: number; h: number }

// Find the closest open space to the requested position. On either axis
// it is the original coordinate, the canvas margin or a neighbour's edge.
// Checking those edges also works on very large canvases.
export function openSpot<T extends Box>(item: T, width: number, height: number, items: Box[], gap: number,
  inside?: (x: number, y: number) => boolean) {
  for (const pad of [gap, 0]) {
    const xs = new Set([item.x, pad, width - item.w - pad])
    const ys = new Set([item.y, pad, height - item.h - pad])
    if (inside) {
      // A curved or cut-out edge may rule out all the rectangular candidates.
      for (let i = 1; i < 8; i++) {
        xs.add(Math.round((width - item.w) * i / 8))
        ys.add(Math.round((height - item.h) * i / 8))
      }
    }
    for (const other of items) {
      xs.add(other.x - item.w - pad).add(other.x + other.w + pad)
      ys.add(other.y - item.h - pad).add(other.y + other.h + pad)
    }
    let best: T | undefined
    let distance = Infinity
    for (const y of ys) {
      if (y < pad || y + item.h > height - pad) continue
      const row = items.filter(b => y < b.y + b.h + pad && y + item.h + pad > b.y)
      for (const x of xs) {
        if (x < pad || x + item.w > width - pad) continue
        const d = (x - item.x) ** 2 + (y - item.y) ** 2
        if (d >= distance || row.some(b => x < b.x + b.w + pad && x + item.w + pad > b.x)) continue
        if (inside && !inside(x, y)) continue
        if (d === 0) return item
        best = { ...item, x, y }
        distance = d
      }
    }
    if (best) return best
  }
}

// Design documents contain only JSON values. Property order is irrelevant
// after parsing or a Rust round trip, but the order of layers is meaningful.
// Unchanged subtrees are shared during a drag and compare immediately.
export function sameDesignData(a: unknown, b: unknown): boolean {
  if (a === b) return true
  if (!a || !b || typeof a !== "object" || typeof b !== "object") return false
  if (Array.isArray(a) || Array.isArray(b)) {
    return Array.isArray(a) && Array.isArray(b) && a.length === b.length &&
      a.every((item, i) => sameDesignData(item, b[i]))
  }
  const left = a as Record<string, unknown>, right = b as Record<string, unknown>
  for (const k of Object.keys(left)) if (!sameDesignData(left[k], right[k])) return false
  return Object.keys(right).every(k => right[k] === undefined || Object.hasOwn(left, k))
}

// Both renderers use the same closed catalogue. Paths start with a point,
// then line, quadratic or cubic segments in a 100 by 100 design grid.
export type Point = [number, number]
export type Shape = keyof typeof shapes
export type ShapeSpec = { zh: string; en: string; path?: number[][]; open?: boolean }
export const catalog: Record<Shape, ShapeSpec> = shapes
export const shapeNames = Object.keys(shapes) as Shape[]
export type Geometry = {
  type: Shape
  turn: number
  width: number
  stroke: string
  hollow: boolean
  vertices?: Point[]
}

export const baseShape: Geometry = { type: "rect", turn: 0, width: 0, stroke: "", hollow: false }
export const customVertices = catalog.custom.path as Point[]

// Start is measured clockwise from twelve o'clock. In a vertical bar
// the natural direction is bottom to top. Gaps are a percentage of a
// single segment's pitch, so the design survives resizing and DPI changes.
export type GaugeStyle = {
  vertical: boolean
  reverse: boolean
  start: number
  span: number
  segments: number
  gap: number
  markers: boolean
}
export const baseGauge: GaugeStyle = {
  vertical: false, reverse: false, start: 0, span: 360, segments: 1, gap: 18, markers: true,
}
export function parseGauge(input: unknown): GaugeStyle | undefined {
  if (!input || typeof input !== "object" || Array.isArray(input)) return
  const v = input as Record<string, unknown>
  function bound(key: "start" | "span" | "segments" | "gap", min: number, max: number) {
    const value = v[key]
    return typeof value === "number" && Number.isFinite(value)
      ? Math.round(Math.max(min, Math.min(max, value))) : baseGauge[key]
  }
  return {
    vertical: v.vertical === true, reverse: v.reverse === true,
    start: bound("start", 0, 359), span: bound("span", 15, 360),
    segments: bound("segments", 1, 40), gap: bound("gap", 0, 70),
    markers: v.markers !== false,
  }
}

// Open tracks should finish flush at both ends. Closed rings also need
// a gap at the join. The native renderer uses the same normalized intervals.
export function gaugeIntervals({ segments, gap }: GaugeStyle, closed: boolean): Point[] {
  if (segments <= 1 || !gap) return [[0, 1]]
  const spacing = gap / 100
  const pitch = 1 / (segments - (closed ? 0 : spacing))
  return Array.from({length: segments}, (_, i) => {
    const start = (i + (closed ? spacing / 2 : 0)) * pitch
    return [start, Math.min(1, start + (1 - spacing) * pitch)]
  })
}

export function gaugeBounds(item: {x: number; y: number; w: number; h: number; gauge?: GaugeStyle},
  gauge: GaugeStyle, width: number, height: number) {
  if (gauge.vertical === !!item.gauge?.vertical || (gauge.vertical ? item.h >= item.w : item.w >= item.h)) return { gauge }
  const w = Math.min(item.h, width), h = Math.min(item.w, height)
  const x = Math.max(0, Math.min(width - w, Math.round(item.x + (item.w - w) / 2)))
  const y = Math.max(0, Math.min(height - h, Math.round(item.y + (item.h - h) / 2)))
  return { gauge, x, y, w, h }
}

export const chartWindows = [1, 6, 12, 24, 72, 168, 336, 720] as const
export const chartModes = ["line", "step", "area", "bars"] as const
export const chartMetrics = ["range", "high", "low", "change", "period"] as const
export type ChartMetric = typeof chartMetrics[number]
export type ChartSample = { percent: number; gap: boolean; bridge?: boolean; charging: boolean }
export type ChartPoint = ChartSample & { at: number }
export type ChartMode = typeof chartModes[number]
export type ChartStyle = {
  hours: number
  mode: ChartMode
  auto: boolean
  grid: boolean
  dots: boolean
  charging: string
  width: number
}
export const baseChart: ChartStyle = {
  hours: 24, mode: "area", auto: false, grid: false, dots: false, charging: "", width: 2,
}
export function parseChart(input: unknown): ChartStyle {
  if (!input || typeof input !== "object") return baseChart
  const v = input as Record<string, unknown>
  return {
    hours: chartWindows.find(n => n === v.hours) ?? baseChart.hours,
    mode: chartModes.find(m => m === v.mode) ?? baseChart.mode,
    auto: v.auto === true, grid: v.grid === true, dots: v.dots === true,
    charging: typeof v.charging === "string" && /^#[0-9a-f]{6}$/i.test(v.charging) ? v.charging : "",
    width: typeof v.width === "number" && Number.isFinite(v.width)
      ? Math.max(1, Math.min(16, Math.round(v.width))) : baseChart.width,
  }
}

// Positions in chart data are relative to a fixed elapsed-time window.
// Format each instant independently so midnight and DST use local time.
export function chartTicks(end: number, hours: number, width: number, locale: string) {
  if (!Number.isFinite(end) || end <= 0 || width < 152 || !hours) return []
  const begin = end - hours * 3600
  const date = new Intl.DateTimeFormat(locale, {month:"numeric",day:"numeric"})
  const time = new Intl.DateTimeFormat(locale, {hour:"2-digit",minute:"2-digit",hourCycle:"h23"})
  const crossDay = hours >= 24 || date.format(begin * 1000) !== date.format(end * 1000)
  const ticks = width >= 238 ? [0, .5, 1] : [0, 1]
  return ticks.map(fraction => {
    const at = (begin + fraction * hours * 3600) * 1000
    // Localized dates can contain RTL marks. Isolate the two fields so
    // the day cannot run into the hour on a left-to-right time axis.
    const stamp = "⁨" + date.format(at) + "⁩ ⁨" + time.format(at) + "⁩"
    const label = hours > 24 ? date.format(at) :
      crossDay && fraction !== .5 ? stamp : time.format(at)
    return {fraction, at, label, stamp}
  })
}

export function chartBounds(points: ChartPoint[], auto: boolean): Point {
  if (!auto || !points.length) return [0, 100]
  const levels = points.map(p => p.percent)
  return [Math.max(0, Math.min(...levels) - 5), Math.min(100, Math.max(...levels) + 5)]
}

export function chartRuns<T extends ChartSample>(points: T[]) {
  const groups: T[][] = []
  for (const point of points) {
    if (point.gap || !groups.length) groups.push([])
    groups[groups.length - 1].push(point)
  }
  return groups
}

// A guide is never part of a measured run. In particular it cannot close an
// area, extend a charge session, or add a point to cursor/summary data.
export function chartGuides<T extends ChartSample>(points: T[], x: (p: T) => number, y: (p: T) => number) {
  let path = ""
  for (let i = 1; i < points.length; i++) {
    const p = points[i], previous = points[i - 1]
    if (!p.gap || !p.bridge || x(p) <= x(previous)) continue
    path += `M${x(previous)} ${y(previous)}L${x(p)} ${y(p)}`
  }
  return path
}

// Filling an extremely short run looks like a vertical drop to zero.
export function chartCanFill(span: number, stroke: number, height: number) {
  return span >= Math.max(4, 2 * stroke, height / 10)
}

// A lone reading gets an explicit marker. Keep dense clusters at the stroke
// width so neighboring readings do not merge into a row of oversized dots.
export function chartCrowded<T>(runs: T[][], index: number, x: (p: T) => number, diameter: number) {
  const here = x(runs[index][0])
  const left = runs[index - 1]?.at(-1), right = runs[index + 1]?.[0]
  return (left !== undefined && here - x(left) <= diameter + 2)
    || (right !== undefined && x(right) - here <= diameter + 2)
}

export function changeShape(type: Shape, value = baseShape): Geometry {
  const wasLine = catalog[value.type].open
  if (catalog[type].open) return { ...value, type, width: value.width || 3 }
  return { ...value, type, width: wasLine && !value.hollow ? 0 : value.width }
}

export function turnPoint(x: number, y: number, turn: number): Point {
  if (turn === 1) return [100 - y, x]
  if (turn === 2) return [100 - x, 100 - y]
  if (turn === 3) return [y, 100 - x]
  return [x, y]
}

export function parseGeometry(input: unknown): Geometry | undefined {
  if (!input || typeof input !== "object") return
  const v = input as Record<string, unknown>
  if (typeof v.type !== "string" || !Object.hasOwn(catalog, v.type)) return
  const type = v.type as Shape
  const hollow = v.hollow === true
  const min = catalog[type].open || hollow ? 1 : 0
  const width = typeof v.width === "number" && Number.isFinite(v.width)
    ? Math.max(min, Math.min(32, Math.round(v.width))) : min
  const turn = typeof v.turn === "number" && [0, 1, 2, 3].includes(v.turn) ? v.turn : 0
  const stroke = typeof v.stroke === "string" && /^#[0-9a-f]{6}$/i.test(v.stroke) ? v.stroke : ""
  const g: Geometry = { type, turn, width, stroke, hollow }
  if (Array.isArray(v.vertices) && v.vertices.length >= 3 && v.vertices.length <= 16 &&
      v.vertices.every(p => Array.isArray(p) && p.length === 2 && p.every(n => Number.isInteger(n) && n >= 0 && n <= 100)))
    g.vertices = v.vertices as Point[]
  return g
}
