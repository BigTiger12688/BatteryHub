import { useEffect, useState } from "react"
import { Typography } from "@heroui/react"
import { motion } from "motion/react"
import { usePlotEntry } from "./useMotion"
import { dateLocale, t } from "./i18n"
import { call, type Device } from "./model"
import {
  chartBounds, chartCanFill, chartCrowded, chartGuides, chartRuns, chartTicks,
  type ChartMetric, type ChartPoint, type ChartStyle,
} from "./StudioLayers"

type HistoryWindow = { end: number; points: ChartPoint[] }
const pending = new Map<string, Promise<HistoryWindow>>()

// The explicit "Example data" entry is the only place a synthetic plot is
// shown. A real device with no readings must never receive the example line.
const example: ChartPoint[] = [79,76,72,68,63,61,52,47,44,42,40,35,31,28,26,30,46,61,76,92,91,88,85,81,76]
  .map((percent, i, all) => ({ at: i * 10000 / (all.length - 1), percent,
    gap: i === 6, charging: i >= 14 && i < 20 }))

export const period = (hours: number) => hours <= 24 ?
  t("{n} 小时").replace("{n}", String(hours)) : t("{n} 天").replace("{n}", String(hours / 24))

type Sample = { key: string; at: number; end?: number; points?: ChartPoint[]; failed?: boolean }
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
      request = call<HistoryWindow>("history_series", { key, hours })
        .finally(() => { pending.delete(id) })
      pending.set(id, request)
    }
    let active = true
    request.then(data => {
      if (active) set({ key: identity, at: historyAt!, ...data })
    }).catch(() => {
      if (active) set({ key: identity, at: historyAt!, failed: true })
    })
    return () => { active = false }
  }, [enabled, key, identity, historyAt, hours, minute])

  const sample = !key && allowExample
  const same = ready?.key === identity && ready.at === historyAt
  const points = sample ? example : enabled && same ? ready?.points : undefined
  const hint = sample ? "" :
    !record ? t("未开启电量记录") :
    !key || !historyAt ? t("暂无电量记录") :
    same && ready?.failed ? t("历史读取失败") :
    !points ? t("读取中…") :
    !points.length ? t("该时段暂无记录") :
    points.length === 1 ? t("仅有 1 次记录") : ""
  const end = sample ? updated || Math.floor(Date.now() / 1000) : same ? ready?.end : undefined
  return { points, hint, sample, end }
}

function summary(points: ChartPoint[], hours: number, metric?: ChartMetric) {
  const values = points.map(p => p.percent)
  const low = Math.min(...values), high = Math.max(...values)
  const delta = values[values.length - 1] - values[0]
  switch (metric) {
    case "period": return period(hours)
    case "high": return t("最高 {n}%").replace("{n}", String(high))
    case "low": return t("最低 {n}%").replace("{n}", String(low))
    case "change": return t("净变化 {n} 个百分点").replace("{n}", (delta > 0 ? "+" : "") + delta)
    default: return period(hours) + " · " + (low === high ? low + "%" : low + "% – " + high + "%")
  }
}

type Props = Source & { chart: ChartStyle; w: number; h: number; timeline?: boolean; metric?: ChartMetric }

// Mirror the native plot in shell_tray/canvas/chart.rs. A time gap starts
// a new path even when both readings have exactly the same percentage.
export function StudioHistory({ chart, w, h: height, metric, timeline, ...source }: Props) {
  const entry = usePlotEntry()
  const { hours, mode, charging, grid, dots, auto } = chart
  const { points, hint, sample, end } = useSeries({ ...source, record: source.record && metric !== "period" }, hours, true)
  if (metric === "period") return <span>{period(hours)}</span>
  if (hint || !points) return <span className="studio-history-empty" title={hint}>
    {w < 84 || height < 11 ? "—" : hint}
  </span>
  const caption = summary(points, hours, metric)
  if (metric) return <span title={caption}>{caption}</span>
  const ticks = timeline && height >= 52 && end ? chartTicks(end, hours, w, dateLocale()) : []
  const h = height - (ticks.length ? 18 : 0)
  const [low, high] = chartBounds(points, auto)
  const line = Math.min(chart.width, Math.min(w, h) * .75)
  const radius = Math.min(line * .9, Math.min(w, h) * .45)
  const pad = dots ? radius : line / 2
  const bottom = h - pad
  const ink = "currentColor"
  const periodLabel = (sample ? t("示例数据") : source.d.title) + " · " + caption
  const runs = chartRuns(points)
  const pointX = (p: ChartPoint) => pad + (w - 2 * pad) * p.at / 10000
  const pointY = (p: ChartPoint) => bottom - (h - 2 * pad) * (p.percent - low) / Math.max(1,high - low)
  const guides = mode === "bars" ? "" : chartGuides(points, pointX, pointY)
  const path = ["", ""]
  const marks = ["", ""]
  let area = ""
  for (const [index, group] of runs.entries()) {
    const start = pointX(group[0])
    const fill = mode === "area" && chartCanFill(pointX(group[group.length - 1]) - start, line, h)
    let x = 0, y = 0
    let lastColor = -1
    for (const [i,p] of group.entries()) {
      const nx = pointX(p), ny = pointY(p)
      const color = charging && p.charging ? 1 : 0
      if (mode === "bars") {
        path[color] += `M${nx} ${bottom}V${ny}`
      } else if (!i) {
        if (fill) area += `M${nx} ${bottom}V${ny}`
      } else {
        const k = group[i - 1].charging ? color : 0
        if (k !== lastColor) path[k] += `M${x} ${y}`
        lastColor = k
        path[k] += mode === "step" ? `H${nx}V${ny}` : `L${nx} ${ny}`
        if (fill) area += `L${nx} ${ny}`
      }
      if (dots) marks[color] += `M${nx} ${ny}h0`
      else if (mode !== "bars" && group.length === 1) {
        const layer = chartCrowded(runs, index, pointX, 2 * radius) ? path : marks
        layer[color] += `M${nx} ${ny}h0`
      }
      x = nx
      y = ny
    }
    if (fill) area += `V${bottom}H${start}Z`
  }
  const plot = <motion.svg {...entry} role="img" aria-label={periodLabel} data-chart-kind={mode} data-chart-runs={runs.length}
    width="100%" height="100%" viewBox={`0 0 ${w} ${h}`} preserveAspectRatio="none"
    strokeLinecap="round" strokeLinejoin="round" fill="none">
    <title>{periodLabel}</title>
    {grid && [1,2,3].map(i => {
      const y = pad + (h - 2 * pad) * i / 4
      return <line key={i} x1={pad} x2={w - pad} y1={y} y2={y} stroke={ink} opacity=".21" />
    })}
    {ticks.length > 2 && <line x1={w/2} x2={w/2} y1={pad} y2={bottom}
      stroke={ink} opacity=".22" strokeDasharray="2 3" />}
    {area && <path d={area} fill={ink} opacity=".19" />}
    {guides && <path d={guides} stroke={ink} strokeWidth={Math.min(1.5, line * .8)}
      strokeDasharray="2 2" strokeLinecap="butt" opacity=".55" pointerEvents="none" />}
    {[ink, charging].map((color, i) => color && <g key={i} stroke={color}>
      {path[i] && <path d={path[i]} strokeWidth={line} />}
      {marks[i] && <path d={marks[i]} strokeWidth={radius * 2} />}
    </g>)}
  </motion.svg>
  if (!ticks.length) return plot
  return <span className="studio-timeline" dir="ltr" style={{gridTemplateRows: h/height*100 + "% 1fr"}}>
    {plot}
    <Typography className="studio-times">
      {ticks.map(({at,label,stamp}) => <time key={at} dateTime={new Date(at).toISOString()} title={stamp}>{label}</time>)}
    </Typography>
  </span>
}
