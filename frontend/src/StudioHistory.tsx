import { useEffect, useState } from "react"
import { localeCode } from "./i18n"
import { call, type Device } from "./model"
import {
  chartBounds, chartRuns, type ChartMetric, type ChartPoint, type ChartStyle,
} from "./StudioLayers"

const tr = (zh: string, en: string) => localeCode().startsWith("zh") ? zh : en
const pending = new Map<string, Promise<ChartPoint[]>>()

// The explicit "Example data" entry is the only place a synthetic plot is
// shown. A real device with no readings must never receive the example line.
const example = [79,76,72,68,63,61,52,47,44,42,40,35,31,28,26,30,46,61,76,92,91,88,85,81,76]
  .map((percent, i, all) => ({ at: i * 10000 / (all.length - 1), percent,
    gap: i === 6, charging: i >= 14 && i < 20 }))

export const period = (hours: number) => hours <= 24 ? hours + tr(" 小时", "h") : hours / 24 + tr(" 天", "d")

type Sample = { key: string; at: number; points?: ChartPoint[]; failed?: boolean }
export type Source = { d: Device; updated?: number; record: boolean }

export function useSeries({ d, record, updated }: Source, hours: number, allowExample: boolean) {
  const [ready, set] = useState<Sample>()
  const { key, historyAt } = d
  const identity = JSON.stringify([key, hours])
  const minute = Math.floor((updated || 0) / 60)
  const enabled = record && !!key && !!historyAt
  useEffect(() => {
    if (!enabled) {
      set(undefined)
      return
    }
    // Several chart and statistic layers can share one bounded IPC call.
    const id = JSON.stringify([identity, historyAt, minute])
    let request = pending.get(id)
    if (!request) {
      request = call<ChartPoint[]>("history_series", { key, hours })
        .finally(() => { pending.delete(id) })
      pending.set(id, request)
    }
    let active = true
    request.then(data => {
      if (active) set({ key: identity, at: historyAt!, points: data })
    }).catch(() => {
      if (active) set({ key: identity, at: historyAt!, failed: true })
    })
    return () => { active = false }
  }, [enabled, key, identity, historyAt, hours, minute])

  const sample = !key && allowExample
  const same = ready?.key === identity && ready.at === historyAt
  const points = sample ? example : enabled && same ? ready?.points : undefined
  const hint = sample ? "" :
    !record ? tr("未开启电量记录", "Recording is off") :
    !key || !historyAt ? tr("暂无电量记录", "No readings") :
    same && ready?.failed ? tr("历史读取失败", "History unavailable") :
    !points ? tr("读取中…", "Loading…") :
    !points.length ? tr("该时段暂无记录", "No readings in range") :
    points.length === 1 ? tr("仅有 1 次记录", "Only one reading") : ""
  return { points, hint, sample }
}

function summary(points: ChartPoint[], hours: number, metric?: ChartMetric) {
  const values = points.map(p => p.percent)
  const low = Math.min(...values), high = Math.max(...values)
  const delta = values[values.length - 1] - values[0]
  switch (metric) {
    case "period": return period(hours)
    case "high": return tr("最高 ", "High ") + high + "%"
    case "low": return tr("最低 ", "Low ") + low + "%"
    case "change": return tr("净变化 ", "Change ") + (delta > 0 ? "+" : "") + delta + tr(" 个百分点", " pp")
    default: return period(hours) + " · " + (low === high ? low + "%" : low + "% – " + high + "%")
  }
}

type Props = Source & { chart: ChartStyle; w: number; h: number; metric?: ChartMetric }

// Mirror the native plot in shell_tray/canvas/chart.rs. A time gap starts
// a new path even when both readings have exactly the same percentage.
export function StudioHistory({ chart, w, h, metric, ...source }: Props) {
  const { hours, mode, charging, grid, dots, auto } = chart
  const { points, hint, sample } = useSeries({ ...source, record: source.record && metric !== "period" }, hours, true)
  if (metric === "period") return <span>{period(hours)}</span>
  if (hint || !points) return <span className="studio-history-empty" title={hint}>
    {w < 84 || h < 11 ? "—" : hint}
  </span>
  const caption = summary(points, hours, metric)
  if (metric) return <span title={caption}>{caption}</span>
  const [low, high] = chartBounds(points, auto)
  const line = Math.min(chart.width, Math.min(w, h) * .75)
  const radius = Math.min(line * .9, Math.min(w, h) * .45)
  const pad = dots ? radius : line / 2
  const bottom = h - pad
  const ink = "currentColor"
  const periodLabel = (sample ? tr("示例数据", "Sample data") : source.d.title) + " · " + caption
  const runs = chartRuns(points)
  const path = ["", ""]
  const marks = ["", ""]
  let area = ""
  for (const group of runs) {
    let x = 0, y = 0, start = 0
    let lastColor = -1
    for (const [i,p] of group.entries()) {
      const nx = pad + (w - 2 * pad) * p.at / 10000
      const ny = bottom - (h - 2 * pad) * (p.percent - low) / Math.max(1,high - low)
      const color = charging && p.charging ? 1 : 0
      if (mode === "bars") {
        path[color] += `M${nx} ${bottom}V${ny}`
      } else if (!i) {
        start = nx
        if (mode === "area") area += `M${nx} ${bottom}V${ny}`
      } else {
        const k = group[i - 1].charging ? color : 0
        if (k !== lastColor) path[k] += `M${x} ${y}`
        lastColor = k
        path[k] += mode === "step" ? `H${nx}V${ny}` : `L${nx} ${ny}`
        if (mode === "area") area += `L${nx} ${ny}`
      }
      if (dots || (mode !== "bars" && group.length === 1)) marks[color] += `M${nx} ${ny}h0`
      x = nx
      y = ny
    }
    if (mode === "area") area += `V${bottom}H${start}Z`
  }
  return <svg role="img" aria-label={periodLabel} data-chart-kind={mode} data-chart-runs={runs.length}
    width="100%" height="100%" viewBox={`0 0 ${w} ${h}`} preserveAspectRatio="none"
    strokeLinecap="round" strokeLinejoin="round" fill="none">
    <title>{periodLabel}</title>
    {grid && [1,2,3].map(i => {
      const y = pad + (h - 2 * pad) * i / 4
      return <line key={i} x1={pad} x2={w - pad} y1={y} y2={y} stroke={ink} opacity=".21" />
    })}
    {area && <path d={area} fill={ink} opacity=".19" />}
    {[ink, charging].map((color, i) => color && <g key={i} stroke={color}>
      {path[i] && <path d={path[i]} strokeWidth={line} />}
      {marks[i] && <path d={marks[i]} strokeWidth={radius * 2} />}
    </g>)}
  </svg>
}
