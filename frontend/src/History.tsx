import { t } from "./i18n"
import { useEffect, useId, useMemo, useRef, useState } from "react"
import { AlertDialog, Button, Card, ListBox, Modal, Select, Spinner } from "@heroui/react"
import {
  Activity,
  ArrowRight,
  BatteryCharging,
  ChartNoAxesCombined,
  ChevronDown,
  Clock3,
  Database,
  Import,
  Plus,
  RefreshCw,
  Trash2,
  X,
  Zap,
} from "lucide-react"
import { type Device, action, call } from "./model"
import { badge } from "./Devices"

// History timestamps are Unix seconds. The summary retains Rust's field names.
type Point = { time: number; percent: number; charging: boolean; gap: boolean }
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
type Source = { key: string; count: number; last_time: number; last_percent: number }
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
  const md = d.getMonth() + 1 + "/" + d.getDate()
  return part === "time" ? hours : part === "day" ? md : md + " " + hours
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
const hours = (value: number | null) => duration(value == null ? null : value * 60)
const percent = (value: number | null) => (value == null ? "—" : value + "%")
const errorText = (e: unknown) => (e instanceof Error ? e.message : String(e))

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

// Never bridge a period when the receiver stopped reporting or the level jumped.
function segments(points: Point[]) {
  const chunks: Point[][] = []
  for (const point of points) {
    if (point.gap || !chunks.length) chunks.push([])
    chunks[chunks.length - 1].push(point)
  }
  return chunks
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
  const id = useId().replace(/[^\w-]/g, "")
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
  const paths = useMemo(
    () =>
      lines.map((s, i) => (
        <g key={i}>
          {segments(s.points).map((chunk) => {
            const first = chunk[0],
              last = chunk[chunk.length - 1]
            if (chunk.length === 1)
              return (
                <circle key={first.time} cx={x(first.time)} cy={y(first.percent)} r={3} fill={s.color} />
              )
            const path =
              "M" + chunk.map((p) => x(p.time).toFixed(2) + " " + y(p.percent).toFixed(2)).join("L")
            return (
              <g key={first.time}>
                {!i && (
                  <path d={path + "V" + bottom + "H" + x(first.time) + "Z"} fill={"url(#" + id + ")"} />
                )}
                <path
                  d={path}
                  stroke={s.color}
                  strokeWidth={i ? 1.75 : 2.4}
                  strokeOpacity={i ? 0.72 : 1}
                  strokeLinejoin="round"
                  strokeLinecap="round"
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
                {last === s.points.at(-1) && (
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
      )),
    [lines, width, t0, t1, id],
  )

  return (
    <div ref={holder} className="relative min-w-0">
      {!times.length ? (
        <div className="flex h-56 flex-col items-center justify-center gap-2 text-center text-sm text-muted">
          <ChartNoAxesCombined size={26} strokeWidth={1.6} aria-hidden />
          <p className="font-medium text-foreground">{t("这段时间没有电量记录")}</p>
          <p className="text-xs">{t("可切换时间范围，或从旧版导入历史记录。")}</p>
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
            className="cursor-crosshair rounded-lg outline-none focus-visible:ring-2 focus-visible:ring-focus"
            onPointerMove={(event) => {
              const pos = event.clientX - event.currentTarget.getBoundingClientRect().left
              setCursor(times[nearest(times, t0 + ((pos - left) / (right - left)) * (t1 - t0))])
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
              <defs>
                <linearGradient id={id} x1={0} y1={0} x2={0} y2={1}>
                  <stop offset="0%" stopColor="var(--accent)" stopOpacity={0.18} />
                  <stop offset="100%" stopColor="var(--accent)" stopOpacity={0.012} />
                </linearGradient>
              </defs>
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
              {paths}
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
                      s.point && (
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
              className="pointer-events-none absolute top-3 w-52 max-w-full space-y-1.5 rounded-xl border border-border bg-overlay p-3 text-xs text-overlay-foreground shadow-overlay"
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
      </div>
    </div>
  )
}

function Metrics({ summary: s, name }: { summary: Summary; name?: string }) {
  const metrics = [
    [
      t("电量范围"),
      s.min == null ? "—" : s.min === s.max ? percent(s.min) : s.min + "% – " + s.max + "%",
    ],
    [
      t("净变化"),
      s.change == null || s.count < 2 ? "—" : (s.change > 0 ? "+" : "") + s.change + " " + t("个百分点"),
    ],
    [
      s.minutes_to_full == null ? t("预计剩余") : t("预计充满"),
      s.minutes_to_full === 0
        ? t("已充满")
        : s.minutes_to_full == null
          ? hours(s.remaining_hours)
          : duration(s.minutes_to_full),
    ],
    [t("预计满电续航"), hours(s.full_hours)],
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
            <dt className="text-xs text-muted">{label}</dt>
            <dd className="mt-1 text-lg font-semibold tracking-tight tabular-nums">{value}</dd>
          </div>
        ))}
      </dl>
    </div>
  )
}

function ChargeLog({ sessions }: { sessions: Session[] }) {
  const [limit, setLimit] = useState(5)
  return (
    <Card className="min-w-0 gap-3 p-5">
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
          {t("再看")} {Math.min(sessions.length - limit, 10)} {t("条")}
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

function Manage({ device, changed }: { device: Device; changed: () => void }) {
  const [mode, setMode] = useState<"import" | "clear" | null>(null)
  const [sources, setSources] = useState<Source[] | null>(null)
  const [source, setSource] = useState("")
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState("")
  const [notice, setNotice] = useState("")
  const key = device.key
  useEffect(() => {
    if (mode !== "import") return
    let cancelled = false
    action<Source[]>("sources").then(
      (rows) => {
        if (!cancelled) setSources(rows)
      },
      (e) => {
        if (!cancelled) setError(errorText(e))
      },
    )
    return () => {
      cancelled = true
    }
  }, [mode])
  function open(next: "import" | "clear") {
    setSources(null)
    setError("")
    setNotice("")
    setSource("")
    setMode(next)
  }
  function close() {
    if (!saving) setMode(null)
  }
  async function save() {
    if (saving || !mode || !key || (mode === "import" && !source)) return
    setSaving(true)
    setError("")
    try {
      if (mode === "import") {
        const added = await action<number>("import", { key, source })
        setNotice(added ? t("已导入") + " " + added + " " + t("条电量记录") : t("没有可新增的记录"))
      } else {
        await action("clear", { key })
        setNotice(t("已清空当前设备的历史记录"))
      }
      setMode(null)
      changed()
    } catch (e) {
      setError(errorText(e))
    } finally {
      setSaving(false)
    }
  }
  return (
    <div className="flex flex-wrap items-center justify-end gap-x-1 gap-y-2">
      <span role="status" className="mr-auto text-sm text-muted">
        {notice}
      </span>
      <Button variant="ghost" size="sm" onPress={() => open("import")}>
        <Import size={15} aria-hidden />
        {t("导入旧版记录")}
      </Button>
      <Button variant="ghost" size="sm" onPress={() => open("clear")}>
        <Trash2 size={15} aria-hidden />
        {t("清空记录")}
      </Button>
      <Modal.Backdrop
        isOpen={mode === "import"}
        onOpenChange={(value) => {
          if (!value) close()
        }}
      >
        <Modal.Container>
          <Modal.Dialog className="sm:max-w-[450px]">
            <Modal.Header>
              <Modal.Heading>{t("导入旧版记录")}</Modal.Heading>
            </Modal.Header>
            <Modal.Body>
              <p className="mb-3 text-sm leading-6 text-muted">
                {t("选择旧版中的对应设备，最近 30 天的电量记录将合并到")}
                <strong className="break-words text-foreground"> {device.title} </strong>
                {t("，重复采样会自动跳过。")}
              </p>
              {error && (
                <p role="alert" className="break-words text-sm text-danger">
                  {error}
                </p>
              )}
              {!sources && !error && <Spinner size="sm" aria-label={t("正在读取旧版记录")} />}
              {sources?.length === 0 && (
                <p className="rounded-xl bg-default p-3 text-sm">{t("没有找到可导入的旧版电量记录。")}</p>
              )}
              {sources && sources.length > 0 && (
                <ListBox
                  aria-label={t("旧版设备")}
                  className="max-h-64 overflow-auto"
                  selectionMode="single"
                  selectedKeys={new Set(source ? [source] : [])}
                  onSelectionChange={(keys) => {
                    if (keys !== "all") setSource(String([...keys][0] ?? ""))
                  }}
                >
                  {sources.map((s) => (
                    <ListBox.Item key={s.key} id={s.key} textValue={s.key}>
                      <div className="min-w-0 flex-1">
                        <div className="break-all text-sm">{s.key}</div>
                        <div className="mt-1 text-xs text-muted">
                          {s.count} {t("条 ·")} {date(s.last_time)} · {s.last_percent}%
                        </div>
                      </div>
                      <ListBox.ItemIndicator />
                    </ListBox.Item>
                  ))}
                </ListBox>
              )}
            </Modal.Body>
            <Modal.Footer>
              <Button variant="tertiary" isDisabled={saving} onPress={close}>
                {t("取消")}
              </Button>
              <Button isDisabled={!source || saving} onPress={() => void save()}>
                {saving ? t("正在导入") : t("合并记录")}
              </Button>
            </Modal.Footer>
          </Modal.Dialog>
        </Modal.Container>
      </Modal.Backdrop>
      <AlertDialog.Backdrop
        isOpen={mode === "clear"}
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
              <Button variant="danger" isDisabled={saving} onPress={() => void save()}>
                {saving ? t("正在清空") : t("确认清空")}
              </Button>
            </AlertDialog.Footer>
          </AlertDialog.Dialog>
        </AlertDialog.Container>
      </AlertDialog.Backdrop>
    </div>
  )
}

export function History({ devices: all, selected, select }: Props) {
  // Preserve the overview's device numbering even when two keyboards have
  // identical names. Put the identifier first so a narrow list cannot clip it.
  const devices = useMemo(
    () =>
      all.map((d) => {
        const id = badge(d, all)
        return id ? { ...d, title: "[" + id + "] " + d.title } : d
      }),
    [all],
  )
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
    let busy = false
    const refresh = async () => {
      if (busy || !active) return
      busy = true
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
      } finally {
        busy = false
      }
    }
    setError("")
    void refresh()
    const timer = window.setInterval(() => {
      if (!document.hidden) void refresh()
    }, 60000)
    return () => {
      active = false
      window.clearInterval(timer)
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
    <div className="flex min-w-0 flex-col gap-4">
      <div className="flex flex-wrap items-center justify-between gap-3">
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
            <Button variant="outline" isDisabled={!others.length} onPress={() => setOther(others[0].key)}>
              <Plus size={15} aria-hidden />
              {t("对比设备")}
            </Button>
          )}
        </div>
        <div
          role="group"
          aria-label={t("时间范围")}
          className="flex items-center gap-0.5 rounded-xl bg-default p-1"
        >
          {ranges.map(([n, label]) => (
            <Button
              key={n}
              size="sm"
              variant="ghost"
              aria-pressed={days === n}
              className={days === n ? "bg-surface text-foreground shadow-sm" : "text-muted"}
              onPress={() => setDays(n)}
            >
              {t(label)}
            </Button>
          ))}
        </div>
      </div>
      {error && (
        <div
          role="alert"
          className="flex items-center gap-2 rounded-xl bg-danger-soft p-3 text-sm text-danger-soft-foreground"
        >
          <span className="min-w-0 flex-1 break-words">{error}</span>
          <Button size="sm" variant="ghost" onPress={reload}>
            <RefreshCw size={14} />
            {t("重新读取")}
          </Button>
        </div>
      )}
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
            <Metrics summary={data.main} name={compare ? device.title : undefined} />
            {compare && data.second && <Metrics summary={data.second} name={compare.title} />}
            <Chart key={key + ":" + days + ":" + second} data={data} device={device} compare={compare} />
          </Card>
          <div className="grid min-w-0 grid-cols-[repeat(auto-fit,minmax(min(100%,19rem),1fr))] items-start gap-4">
            <ChargeLog key={key + ":" + days} sessions={data.main.sessions} />
            <Health device={device} summary={data.main} />
          </div>
        </>
      ) : (
        !error && (
          <div className="flex min-h-64 items-center justify-center gap-2 text-sm text-muted">
            <Spinner size="sm" />
            {t("正在读取电量记录")}
          </div>
        )
      )}
      <Manage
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
