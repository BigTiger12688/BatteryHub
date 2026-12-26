import shapes from "./StudioShapes.json" with { type: "json" }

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

export const chartWindows = [1, 6, 12, 24, 72, 168, 336, 720] as const
export const chartModes = ["line", "step", "area", "bars"] as const
export const chartMetrics = ["range", "high", "low", "change", "period"] as const
export type ChartMetric = typeof chartMetrics[number]
export type ChartPoint = { at: number; percent: number; gap: boolean; charging: boolean }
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

export function chartBounds(points: ChartPoint[], auto: boolean): Point {
  if (!auto || !points.length) return [0, 100]
  const levels = points.map(p => p.percent)
  return [Math.max(0, Math.min(...levels) - 5), Math.min(100, Math.max(...levels) + 5)]
}

export function chartRuns(points: ChartPoint[]) {
  const groups: ChartPoint[][] = []
  for (const point of points) {
    if (point.gap || !groups.length) groups.push([])
    groups[groups.length - 1].push(point)
  }
  return groups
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
