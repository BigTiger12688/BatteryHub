import { cellName } from "./reading"
import { RuntimeGuidance } from "./RuntimeGuidance"
import { pollVisible } from "./visibility"
import { Feedback } from "./Feedback"
import { t, localizeMessage, dateLocale } from "./i18n"
import { useContext, useEffect, useMemo, useRef, useState } from "react"
import { PixelContext } from "./PixelMark"
import { motion } from "motion/react"
import { usePlotEntry } from "./useMotion"
import { AlertDialog, Button, Card, ListBox, Select, Spinner } from "@heroui/react"
import {
  Activity,
  ArrowRight,
  BatteryCharging,
  ChartNoAxesCombined,
  ChevronDown,
  Clock3,
  Database,
  Plus,
  RefreshCw,
  Trash2,
  X,
  Zap,
} from "lucide-react"
import { runtimeMetrics } from "./RuntimeEstimate"
import { chartCanFill, chartCrowded, chartGuides, chartRuns, type ChartSample } from "./StudioLayers"
import { type Device, type Forecast, action, call } from "./model"

// History timestamps are Unix seconds. The summary retains Rust's field names.
type Point = ChartSample & { time: number }
type Session = {
  start: number
  end: number
  from: number
  to: number
  active: boolean
  completed: boolean
}
type Capacity = { time: number; design: number; full: number; health: number }
type Summary = {
  forecast: Forecast
  points: Point[]
  sessions: Session[]
  capacity: Capacity[]
  count: number
  min: number | null
  max: number | null
  latest: number | null
  change: number | null
  percent_per_hour: number | null
  remaining_hours: number | null
  full_hours: number | null
  minutes_to_full: number | null
}
type Props = { devices: Device[]; selected: string; select: (key: string) => void }
type Line = { name: string; points: Point[]; color: string }
type Data = { key: string; days: number; compare: string; at: number; main: Summary; second?: Summary }

const day = 86400
const ranges = [
  [1, "24 小时"],
  [7, "7 天"],
  [30, "30 天"],
] as const
const pad = (value: number) => String(value).padStart(2, "0")
function date(time: number, part: "time" | "day" | "both" = "both") {
  const d = new Date(time * 1000)
  const hours = pad(d.getHours()) + ":" + pad(d.getMinutes())
  if (part === "time") return hours
  const md = d.toLocaleDateString(dateLocale(), { month: "numeric", day: "numeric" })
  return part === "day" ? md : md + " " + hours
}
function duration(minutes: number | null) {
  if (minutes == null) return "—"
  const m = Math.round(minutes)
  if (m < 1) return t("不足 1 分钟")
  if (m < 60) return m + " " + t("分钟")
  if (m >= 1440)
    return (
      Math.floor(m / 1440) +
      " " +
      t("天") +
      (m % 1440 >= 60 ? " " + Math.floor((m % 1440) / 60) + " " + t("小时") : "")
    )
  return Math.floor(m / 60) + " " + t("小时") + (m % 60 ? " " + (m % 60) + " " + t("分") : "")
}

const percent = (value: number | null) => (value == null ? "—" : value + "%")
const errorText = localizeMessage

function Choose({
  label,
  value,
  items,
  change,
}: {
  label: string
  value: string
  items: Device[]
  change: (id: string) => void
}) {
  return (
    <Select
      aria-label={label}
      value={value}
      onChange={(x) => {
        if (x != null) change(String(x))
      }}
      className="min-w-0 flex-1 basis-44"
    >
      <Select.Trigger className="min-w-0">
        <Select.Value className="min-w-0 flex-1 truncate" />
        <Select.Indicator />
      </Select.Trigger>
      <Select.Popover className="max-h-72">
        <ListBox>
          {items.map((d) => (
            <ListBox.Item key={d.key} id={d.key} textValue={d.title}>
              <span className="min-w-0 flex-1 truncate" title={d.title}>
                {d.title}
              </span>
              <ListBox.ItemIndicator />
            </ListBox.Item>
          ))}
        </ListBox>
      </Select.Popover>
    </Select>
  )
}

// A comparison line can have a reading where the primary device is silent.
// A dashed guide alone must never count as measured coverage for the cursor.
function measured(points: Point[], target: number) {
  if (!points.length || target < points[0].time || target > points[points.length - 1].time) return false
  let lo = 0, hi = points.length - 1
  while (lo < hi) {
    const mid = (lo + hi) >> 1
    if (points[mid].time < target) lo = mid + 1
    else hi = mid
  }
  return points[lo].time === target || !points[lo].gap
}

function nearest(times: number[], target: number) {
  let lo = 0,
    hi = times.length - 1
  while (lo < hi) {
    const mid = (lo + hi) >> 1
    if (times[mid] < target) lo = mid + 1
    else hi = mid
  }
  return lo > 0 && target - times[lo - 1] < times[lo] - target ? lo - 1 : lo
}

function Chart({ data, device, compare }: { data: Data; device: Device; compare?: Device }) {
  const entry = usePlotEntry()
  const pixel = useContext(PixelContext)
  const holder = useRef<HTMLDivElement>(null)
  const [width, setWidth] = useState(660)
  const [cursor, setCursor] = useState<number | null>(null)
  useEffect(() => {
    const area = holder.current
    if (!area) return
    const observer = new ResizeObserver(([entry]) =>
      setWidth(Math.max(160, Math.round(entry.contentRect.width))),
    )
    observer.observe(area)
    return () => observer.disconnect()
  }, [])
  const lines = useMemo(() => {
    const list: Line[] = [{ name: device.title, points: data.main.points, color: "var(--accent)" }]
    if (compare && data.second)
      list.push({ name: compare.title, points: data.second.points, color: "var(--foreground)" })
    return list
  }, [data, device.title, compare?.title])
  const { times, samples } = useMemo(
    () => ({
      times: [...new Set(lines.flatMap((s) => s.points.map((p) => p.time)))].sort((a, b) => a - b),
      samples: lines.map((s) => new Map(s.points.map((p) => [p.time, p]))),
    }),
    [lines],
  )
  const t0 = Math.min(data.at - data.days * day, times[0] ?? data.at)
  const t1 = Math.max(data.at, times.at(-1) ?? data.at)
  const left = 37,
    right = width - 9,
    top = 12,
    bottom = 185
  const x = (time: number) => left + ((time - t0) / (t1 - t0)) * (right - left)
  const y = (v: number) => bottom - (v / 100) * (bottom - top)
  const ticks = width < 390 ? 2 : width < 615 ? 4 : 6
  const at = cursor == null ? -1 : nearest(times, cursor)
  const time = times[at]
  const readings = samples.map((s, i) => ({ ...lines[i], point: s.get(time) }))
  // Paths are static during pointer movement. In a long history this avoids
  // rebuilding thousands of individual line segments for each pointer event.
  const { paths, hasGuides } = useMemo(() => {
    let hasGuides = false
    const paths = lines.map((s, i) => {
      const pointX = (p: Point) => x(p.time)
      const guides = chartGuides(s.points, pointX, p => y(p.percent))
      const thickness = i ? 1.75 : 2.4
      if (guides) hasGuides = true
      return (
        <g key={i}>
          {guides && <path d={guides} stroke={s.color} strokeWidth={1.5} strokeOpacity={.55}
            strokeDasharray="2 2" fill="none" pointerEvents="none" />}
          {chartRuns(s.points).map((chunk, index, runs) => {
            const first = chunk[0],
              last = chunk[chunk.length - 1]
            if (chunk.length === 1) {
              const r = chartCrowded(runs, index, pointX, 6) ? thickness / 2 : 3
              return (
                pixel ? <rect key={first.time} x={x(first.time)-r} y={y(first.percent)-r} width={2*r} height={2*r} fill={s.color} /> :
                  <circle key={first.time} cx={x(first.time)} cy={y(first.percent)} r={r} fill={s.color} />
              )
            }
            const path = chunk.map((p, n) => {
              const xx = x(p.time).toFixed(2), yy = y(p.percent).toFixed(2)
              return !n ? "M" + xx + " " + yy : pixel ? "H" + xx + "V" + yy : "L" + xx + " " + yy
            }).join("")
            return (
              <g key={first.time}>
                {!i && chartCanFill(x(last.time) - x(first.time), thickness, bottom - top) && (
                  <path
                    d={path + "V" + bottom + "H" + x(first.time) + "Z"}
                    fill="var(--accent)"
                    fillOpacity={0.07}
                  />
                )}
                <path
                  d={path}
                  stroke={s.color}
                  strokeWidth={thickness}
                  strokeOpacity={i ? 0.72 : 1}
                  strokeLinejoin={pixel ? "miter" : "round"}
                  strokeLinecap={pixel ? "square" : "round"}
                  strokeDasharray={i ? "5 5" : undefined}
                  fill="none"
                />
                {!i &&
                  chunk.map(
                    (p, j) =>
                      p.charging &&
                      j + 1 < chunk.length && (
                        <path
                          key={p.time}
                          d={"M" + x(p.time) + " " + (bottom + 5) + "H" + x(chunk[j + 1].time)}
                          stroke="var(--success)"
                          strokeWidth={3}
                        />
                      ),
                  )}
                {last === s.points.at(-1) && (pixel ?
                  <rect x={x(last.time)-4} y={y(last.percent)-4} width={8} height={8} fill={s.color}
                    stroke="var(--surface)" strokeWidth={2} /> :
                  <circle
                    cx={x(last.time)}
                    cy={y(last.percent)}
                    r={4}
                    fill={s.color}
                    stroke="var(--surface)"
                    strokeWidth={2}
                  />
                )}
              </g>
            )
          })}
        </g>
      )
    })
    return {paths, hasGuides}
  }, [lines, width, t0, t1, pixel])

  return (
    <div ref={holder} className="relative min-w-0">
      {!times.length ? (
        <div className="flex h-56 flex-col items-center justify-center gap-2 text-center text-sm text-muted">
          <ChartNoAxesCombined size={26} strokeWidth={1.6} aria-hidden />
          <p className="font-medium text-foreground">{t("该时段暂无记录")}</p>
        </div>
      ) : (
        <>
          <div
            role="slider"
            aria-label={t("按左右方向键查看电量记录")}
            tabIndex={0}
            aria-valuemin={0}
            aria-valuemax={times.length - 1}
            aria-valuenow={at < 0 ? times.length - 1 : at}
            aria-valuetext={
              at < 0
                ? t("最新记录")
                : date(time) +
                  " " +
                  readings.map((s) => (s.point ? s.name + percent(s.point.percent) : "")).join(" ")
            }
            className="history-chart cursor-crosshair rounded-lg outline-none focus-visible:ring-2 focus-visible:ring-focus"
            onPointerMove={(event) => {
              const pos = event.clientX - event.currentTarget.getBoundingClientRect().left
              const target = t0 + ((pos - left) / (right - left)) * (t1 - t0)
              const actual = times[nearest(times, target)]
              setCursor(Math.abs(pos - x(actual)) <= 6 || lines.some(s => measured(s.points, target))
                ? actual : null)
            }}
            onPointerLeave={() => setCursor(null)}
            onFocus={() => setCursor(times.at(-1) ?? null)}
            onBlur={() => setCursor(null)}
            onKeyDown={(event) => {
              const from = at < 0 ? times.length - 1 : at
              const next = (
                { ArrowLeft: from - 1, ArrowRight: from + 1, Home: 0, End: times.length - 1 } as Record<
                  string,
                  number
                >
              )[event.key]
              if (event.key === "Escape") setCursor(null)
              if (next == null) return
              event.preventDefault()
              setCursor(times[Math.min(times.length - 1, Math.max(0, next))])
            }}
          >
            <svg
              width="100%"
              height={218}
              aria-hidden
              className="block overflow-visible text-[11px] tabular-nums"
            >
              {[0, 25, 50, 75, 100].map((v) => (
                <g key={v}>
                  <text x={left - 9} y={y(v) + 4} textAnchor="end" fill="var(--muted)">
                    {v}%
                  </text>
                  <line
                    x1={left}
                    x2={right}
                    y1={y(v)}
                    y2={y(v)}
                    stroke="var(--separator)"
                    strokeDasharray={v ? "4 4" : undefined}
                  />
                </g>
              ))}
              {Array.from({ length: ticks + 1 }, (_, i) => {
                const t = t0 + ((t1 - t0) * i) / ticks
                return (
                  <text
                    key={i}
                    x={x(t)}
                    y={210}
                    fill="var(--muted)"
                    textAnchor={i === 0 ? "start" : i === ticks ? "end" : "middle"}
                  >
                    {date(t, data.days === 1 ? "time" : "day")}
                  </text>
                )
              })}
              <motion.g {...entry}>{paths}</motion.g>
              {time != null && (
                <>
                  <line
                    x1={x(time)}
                    y1={top}
                    x2={x(time)}
                    y2={bottom}
                    stroke="var(--muted)"
                    strokeDasharray="3 3"
                  />
                  {readings.map(
                    (s, i) =>
                      s.point && (pixel ?
                        <rect key={i} x={x(time)-4} y={y(s.point.percent)-4} width={8} height={8}
                          strokeWidth={2} stroke="var(--surface)" fill={s.color} /> :
                        <circle
                          key={i}
                          cx={x(time)}
                          cy={y(s.point.percent)}
                          r={4.5}
                          strokeWidth={2}
                          stroke="var(--surface)"
                          fill={s.color}
                        />
                      ),
                  )}
                </>
              )}
            </svg>
          </div>
          {time != null && (
            <div
              className="pointer-events-none absolute top-3 w-52 max-w-full space-y-1.5 rounded-xl border border-border bg-overlay p-3 text-xs text-overlay-foreground"
              style={{
                left: Math.max(
                  0,
                  Math.min(width - 208, x(time) > width / 2 ? x(time) - 224 : x(time) + 16),
                ),
              }}
            >
              <p className="tabular-nums text-muted">{date(time)}</p>
              {readings.map((s, i) => (
                <div key={i} className="flex items-center gap-1.5">
                  <span className="size-2 shrink-0 rounded-full" style={{ background: s.color }} />
                  <span className="min-w-0 grow truncate">{s.name}</span>
                  {s.point?.charging && (
                    <Zap size={12} aria-label={t("充电中")} className="text-success" />
                  )}
                  <b className="shrink-0 tabular-nums">
                    {s.point ? percent(s.point.percent) : t("无采样")}
                  </b>
                </div>
              ))}
            </div>
          )}
        </>
      )}
      <div className="mt-2 flex flex-wrap items-center gap-x-5 gap-y-2 text-xs">
        {lines.map((s, i) => (
          <span key={i} className="flex min-w-0 items-center gap-2">
            <span
              className={
                "w-5 shrink-0 border-t-2 " + (i ? "border-dashed border-foreground/70" : "border-accent")
              }
            />
            <span className="max-w-56 truncate" title={s.name}>
              {s.name}
            </span>
            <b className="shrink-0 tabular-nums">{percent(s.points.at(-1)?.percent ?? null)}</b>
          </span>
        ))}
        {data.main.points.some((p) => p.charging) && (
          <span className="flex items-center gap-1.5 text-muted">
            <span className="h-1 w-4 rounded-full bg-success" />
            {t("主设备充电时段")}
          </span>
        )}
        {hasGuides && (
          <span className="flex items-center gap-1.5 text-muted">
            <svg width={20} height={4} aria-hidden>
              <path d="M0 2H20" stroke="currentColor" strokeWidth={1.5} strokeDasharray="2 2" />
            </svg>
            {t("短时缺测")}
          </span>
        )}
      </div>
    </div>
  )
}

function Metrics({ summary: s, name, kind }: { summary: Summary; name?: string; kind: string }) {
  const part = cellName(s.forecast.part, kind)
  const metrics = [
    [
      t("电量范围"),
      s.min == null ? "—" : s.min === s.max ? percent(s.min) : s.min + "% – " + s.max + "%",
    ],
    [
      t("净变化"),
      s.change == null || s.count < 2 ? "—" : (s.change > 0 ? "+" : "") + s.change + " " + t("个百分点"),
    ],
    ...runtimeMetrics(s.forecast, part),
  ]
  return (
    <div className="min-w-0">
      {name && (
        <div className="mb-2 truncate text-sm font-medium" title={name}>
          {name}
        </div>
      )}
      <dl className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,9rem),1fr))] gap-x-2 gap-y-4">
        {metrics.map(([label, value]) => (
          <div key={label}>
            <dt className="text-xs text-muted wrap-anywhere">{label}</dt>
            <dd className="mt-1 text-lg font-semibold tracking-tight tabular-nums [overflow-wrap:anywhere]">{value}</dd>
          </div>
        ))}
      </dl>
      {s.forecast.guidance && <div className="mt-3"><RuntimeGuidance forecast={s.forecast} part={part} /></div>}
    </div>
  )
}

function ChargeLog({ sessions }: { sessions: Session[] }) {
  const [limit, setLimit] = useState(5)
  return (
    <Card className="min-w-0 gap-3 p-5" data-retain={limit !== 5 ? "" : undefined}>
      <div className="flex items-center gap-2">
        <BatteryCharging size={18} aria-hidden />
        <Card.Title>{t("充电记录")}</Card.Title>
        <span className="ml-auto text-xs text-muted">
          {sessions.length} {t("次")}
        </span>
      </div>
      {!sessions.length && (
        <div className="flex flex-1 items-center justify-center gap-2 py-6 text-sm text-muted">
          <Clock3 size={16} aria-hidden />
          {t("这段时间没有充电记录")}
        </div>
      )}
      <ol className="divide-y divide-separator">
        {sessions.slice(0, limit).map((s) => (
          <li
            key={s.start}
            className="flex flex-wrap items-center gap-x-4 gap-y-2 py-3 text-sm tabular-nums last:pb-0"
          >
            <div className="min-w-32 flex-1">
              <div className="font-medium">{date(s.start)}</div>
              <div className="mt-1 text-xs text-muted" title={t("上次记录") + " " + date(s.end)}>
                {duration((s.end - s.start) / 60)}
              </div>
            </div>
            <div className="w-28">
              <div className="flex items-center justify-between gap-1">
                <span>{s.from}%</span>
                <ArrowRight className="text-muted" size={13} aria-hidden />
                <b>{s.to}%</b>
              </div>
              <div className="relative mt-2 h-1 rounded-full bg-default">
                <div
                  className="absolute h-full rounded-full bg-success"
                  style={{ left: Math.min(s.from, s.to) + "%", width: Math.abs(s.to - s.from) + "%" }}
                />
              </div>
            </div>
            <span
              className={
                "min-w-14 text-right text-xs " +
                (s.active ? "text-success-soft-foreground" : "text-muted")
              }
            >
              {s.active ? t("充电中") : s.completed ? t("已充满") : t("已结束")}
            </span>
          </li>
        ))}
      </ol>
      {sessions.length > limit && (
        <Button variant="ghost" size="sm" onPress={() => setLimit((n) => n + 10)}>
          {t("再看 {n} 条").replace("{n}", String(Math.min(sessions.length - limit, 10)))}
          <ChevronDown size={14} aria-hidden />
        </Button>
      )}
    </Card>
  )
}

function Health({ device, summary }: { device: Device; summary: Summary }) {
  const last = summary.capacity.at(-1)
  const health = device.health ?? last?.health ?? null
  const full = device.fullMwh || last?.full
  const design = device.designMwh || last?.design
  const wh = (val?: number) => (val ? (val / 1000).toFixed(2) + " Wh" : "—")
  const rate = summary.percent_per_hour
  return (
    <Card className="min-w-0 gap-4 p-5">
      <div className="flex items-center gap-2">
        <Activity size={17} aria-hidden />
        <Card.Title>{t("电池健康")}</Card.Title>
      </div>
      {health == null ? (
        <p className="text-sm leading-6 text-muted">
          {t("设备没有上报满充容量和设计容量，暂时无法计算健康度。")}
        </p>
      ) : (
        <div>
          <div className="flex items-center justify-between gap-2">
            <strong className="text-2xl tracking-tight tabular-nums">{health}%</strong>
            <span className="text-xs text-muted">
              {device.health == null && last ? date(last.time) : t("满充容量占比")}
            </span>
          </div>
          <div className="mt-2 h-1.5 overflow-hidden rounded-full bg-default">
            <div
              className="h-full rounded-full bg-accent"
              style={{ width: Math.min(100, health) + "%" }}
            />
          </div>
        </div>
      )}
      <dl className="space-y-3 text-sm tabular-nums">
        {health != null && (
          <>
            <div className="flex justify-between">
              <dt className="text-muted">{t("满充容量")}</dt>
              <dd>{wh(full)}</dd>
            </div>
            <div className="flex justify-between">
              <dt className="text-muted">{t("设计容量")}</dt>
              <dd>{wh(design)}</dd>
            </div>
          </>
        )}
        <div className="flex flex-wrap justify-between gap-1">
          <dt className="text-muted">{t("近期耗电")}</dt>
          <dd>{rate == null ? "—" : rate.toFixed(2) + t("% / 小时")}</dd>
        </div>
      </dl>
      <p className="border-t border-separator pt-3 text-xs leading-5 text-muted">
        {rate == null
          ? t("连续放电记录不足时，不估算剩余使用时间。")
          : t("续航根据实际放电记录估算，使用强度变化会影响结果。")}
      </p>
    </Card>
  )
}

function ClearHistory({ device, changed }: { device: Device; changed: () => void }) {
  const [isOpen, setOpen] = useState(false)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState("")
  const [notice, setNotice] = useState("")
  function open() {
    setError("")
    setNotice("")
    setOpen(true)
  }
  function close() {
    if (!saving) setOpen(false)
  }
  async function clear() {
    if (saving || !isOpen || !device.key) return
    setSaving(true)
    setError("")
    try {
      await action("clear", { key: device.key })
      setNotice(t("已清空当前设备的历史记录"))
      setOpen(false)
      changed()
    } catch (e) {
      setError(errorText(e))
    } finally {
      setSaving(false)
    }
  }
  return (
    <div className="flex flex-wrap items-center justify-end gap-x-1 gap-y-2">
      <Feedback message={notice} />
      <Button variant="ghost" size="sm" onPress={open}>
        <Trash2 size={15} aria-hidden />
        {t("清空记录")}
      </Button>
      <AlertDialog.Backdrop
        isOpen={isOpen}
        onOpenChange={(value) => {
          if (!value) close()
        }}
      >
        <AlertDialog.Container>
          <AlertDialog.Dialog className="sm:max-w-[400px]">
            <AlertDialog.Header>
              <AlertDialog.Icon status="danger" />
              <AlertDialog.Heading>{t("清空设备历史记录？")}</AlertDialog.Heading>
            </AlertDialog.Header>
            <AlertDialog.Body>
              <p className="break-words text-sm leading-6">
                {t("将永久删除")} <strong>{device.title}</strong>{" "}
                {t("的全部电量、充电和容量记录。其他设备不受影响。")}
              </p>
              {error && (
                <p role="alert" className="text-sm text-danger">
                  {error}
                </p>
              )}
            </AlertDialog.Body>
            <AlertDialog.Footer>
              <Button autoFocus variant="tertiary" isDisabled={saving} onPress={close}>
                {t("取消")}
              </Button>
              <Button variant="danger" isDisabled={saving} onPress={() => void clear()}>
                {saving ? t("正在清空") : t("确认清空")}
              </Button>
            </AlertDialog.Footer>
          </AlertDialog.Dialog>
        </AlertDialog.Container>
      </AlertDialog.Backdrop>
    </div>
  )
}

export function History({ devices, selected, select }: Props) {
  const device = devices.find((d) => d.key === selected) ?? devices[0]
  const [days, setDays] = useState(1)
  const [other, setOther] = useState("")
  const compare = devices.find((d) => d.key === other && d.key !== device?.key)
  const key = device?.key ?? ""
  const second = compare?.key ?? ""
  const [loaded, setLoaded] = useState<Data | null>(null)
  const [error, setError] = useState("")
  const [revision, setRevision] = useState(0)
  const reload = () => setRevision((r) => r + 1)
  useEffect(() => {
    if (!key) return
    let active = true
    const refresh = async () => {
      try {
        const [main, extra] = await Promise.all([
          call<Summary>("history", { key, days }),
          second ? call<Summary>("history", { key: second, days }) : undefined,
        ])
        if (active) {
          setLoaded({
            key,
            days,
            at: Math.floor(Date.now() / 1000),
            main,
            second: extra,
            compare: second,
          })
          setError("")
        }
      } catch (e) {
        if (active) setError(errorText(e))
      }
    }
    setError("")
    const stop = pollVisible(refresh, 60000)
    return () => {
      active = false
      stop()
    }
  }, [
    key,
    days,
    second,
    revision,
    device?.percent,
    device?.charging,
    device?.live,
    compare?.percent,
    compare?.charging,
    compare?.live,
  ])
  if (!device)
    return (
      <Card className="flex min-h-60 items-center justify-center gap-3 p-5 text-center">
        <Database size={28} aria-hidden className="text-muted" />
        <Card.Title>{t("还没有设备记录")}</Card.Title>
        <p className="text-sm text-muted">{t("设备连接后即可在这里查看电量走势。")}</p>
      </Card>
    )
  const data = loaded?.key === key && loaded.days === days && loaded.compare === second ? loaded : null
  const others = devices.filter((d) => d.key !== key)
  return (
    <div className="history-page flex min-w-0 flex-col gap-4" data-retain={other || days !== 1 ? "" : undefined}>
      <div className="@container flex flex-wrap items-center justify-between gap-3">
        <div className="flex min-w-0 flex-1 basis-80 items-center gap-2">
          <Choose
            label={t("查看设备")}
            items={devices}
            value={key}
            change={(id) => {
              if (id === other) setOther(key)
              select(id)
            }}
          />
          {compare ? (
            <>
              <span className="text-xs text-muted">{t("对比")}</span>
              <Choose label={t("对比设备")} items={others} value={compare.key} change={setOther} />
              <Button
                aria-label={t("取消对比")}
                isIconOnly
                variant="ghost"
                size="sm"
                onPress={() => setOther("")}
              >
                <X size={15} />
              </Button>
            </>
          ) : (
            <Button
              className="h-auto min-h-9 max-w-1/2 whitespace-normal py-1"
              variant="outline"
              isDisabled={!others.length}
              onPress={() => setOther(others[0].key)}
            >
              <Plus size={15} aria-hidden />
              {t("对比设备")}
            </Button>
          )}
        </div>
        <div
          role="group"
          aria-label={t("时间范围")}
          className="grid w-full max-w-full grid-cols-3 gap-0.5 rounded-xl bg-default p-1 @xl:w-auto"
        >
          {ranges.map(([n, label]) => (
            <Button
              key={n}
              size="sm"
              variant="ghost"
              aria-pressed={days === n}
              className={`h-auto min-h-8 w-full min-w-0 whitespace-normal py-1 ${
                days === n ? "bg-surface text-foreground outline outline-separator" : "text-muted"
              }`}
              onPress={() => setDays(n)}
            >
              {t(label)}
            </Button>
          ))}
        </div>
      </div>
      <Feedback message={error} />
      {data ? (
        <>
          <Card className="min-w-0 gap-5 p-5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <div className="flex items-center gap-2">
                <ChartNoAxesCombined size={17} aria-hidden />
                <Card.Title>{t("电量走势")}</Card.Title>
              </div>
              <span className="text-xs tabular-nums text-muted">
                {data.main.count} {t("条记录")}
                {data.main.points.length > 0 &&
                  " " + t("· 最近采样") + " " + date(data.main.points.at(-1)!.time)}
              </span>
            </div>
            <Metrics summary={data.main} kind={device.kind} name={compare ? device.title : undefined} />
            {compare && data.second && <Metrics summary={data.second} kind={compare.kind} name={compare.title} />}
            <Chart key={key + ":" + days + ":" + second} data={data} device={device} compare={compare} />
          </Card>
          <div className="grid min-w-0 grid-cols-[repeat(auto-fit,minmax(min(100%,19rem),1fr))] gap-4">
            <ChargeLog key={key + ":" + days} sessions={data.main.sessions} />
            <Health device={device} summary={data.main} />
          </div>
        </>
      ) : (
        error ? (
          <div className="flex min-h-64 items-center justify-center">
            <Button size="sm" variant="ghost" onPress={reload}>
              <RefreshCw size={14} />{t("重新读取")}
            </Button>
          </div>
        ) : (
          <div className="flex min-h-64 items-center justify-center gap-2 text-sm text-muted">
            <Spinner size="sm" />
            {t("正在读取电量记录")}
          </div>
        )
      )}
      <ClearHistory
        key={key}
        device={device}
        changed={() => {
          setLoaded(null)
          reload()
        }}
      />
    </div>
  )
}
