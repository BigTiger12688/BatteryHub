import { RuntimeEstimate } from "./RuntimeEstimate"
import { memo, useState } from "react"
import { cellName, formatReading, formatCellStatus, lowReading, stateLabel } from "./reading"
import { Button, Card } from "@heroui/react"
import {
  Battery, CircleAlert, Bluetooth, History as HistoryIcon, Check, ChevronRight, CircleDashed,
  Gamepad2, Headphones, Keyboard, Laptop, Mic, MicOff, MonitorSmartphone, Moon, Mouse, Radio,
  Search, Smartphone, Speaker, Unplug, Usb, WifiOff, Zap, type LucideIcon,
} from "lucide-react"
import { action, type Device, type Snapshot } from "./model"
import { t, dateLocale } from "./i18n"
import { deviceLevels, warningLabel } from "./thresholds"
import type { Levels } from "./model"

const glyphs: Record<string, LucideIcon> = {
  mouse: Mouse,
  keyboard: Keyboard,
  headset: Headphones,
  gamepad: Gamepad2,
  microphone: Mic,
  phone: Smartphone,
  speaker: Speaker,
  laptop: Laptop,
  tablet: MonitorSmartphone,
}
export function deviceIcon(d: Device) {
  return glyphs[d.icon ?? d.kind] ?? Battery
}
export function SymbolIcon({ d }: { d: Device }) {
  const Icon = deviceIcon(d)
  return (
    <span className={"device-symbol" + (!d.live && !d.holding ? " quiet" : "")}>
      <Icon size={26} strokeWidth={1.75} aria-hidden />
    </span>
  )
}
const phase = (d: Device) => (!d.connected ? "offline" : d.asleep ? "sleep" : "online")
export function status(d: Device, levels: Levels) {
  if (!d.connected) return t("未连接")
  if (d.asleep) return t("休眠")
  if (d.pendingReading) return t("等待读数")
  if (!d.live) {
    const only = d.batteries?.filter((cell) => cell.online)
    if (only?.length === 1 && only[0].status) return formatCellStatus(only[0])
    return t("已连接")
  }
  if (d.hardwareLow) {
    if (!d.charging && !stateLabel(d.level) && d.percent <= levels[1]) return warningLabel(d.percent, levels)
    return t("硬件低电信号")
  }
  if (d.inferredFull) return t("可能已充满")
  if (d.full) return t("已充满")
  if (d.charging) return t("充电中")
  if (stateLabel(d.level)) return t("已连接")
  return d.percent <= levels[0] ? warningLabel(d.percent, levels) : t("已连接")
}
function color(d: Device, low: number) {
  if (!d.live && !d.holding) return "faded"
  if (d.hardwareLow) return "critical"
  if (d.charging) return "charging"
  return lowReading(d, low) ? "critical" : "normal"
}
function Connection({ d }: { d: Device }) {
  const Icon = /bluetooth|^bt|ble/i.test(d.via) ? Bluetooth : /usb|hid/i.test(d.via) ? Usb : Radio
  return d.via ? (
    <span className="via">
      <Icon size={14} aria-hidden />
      {d.via}
    </span>
  ) : null
}
function Cells({ d }: { d: Device }) {
  return (
    <span className="cells">
      {d.batteries?.map((cell, i) => {
        const linked = cell.online && d.connected
        return (
          <span key={i} className={linked ? "" : "cell-off"}>
            <span className="cell-name" title={cellName(cell.name, d.kind)}>{cellName(cell.name, d.kind)}</span>{" "}
            <b>{linked ? (cell.percent >= 0 ? formatReading(cell) : formatCellStatus(cell)) : t("离线")}</b>
            {linked && cell.full && !cell.charging && (!cell.level ? cell.percent !== 100 : cell.level !== "Full") && <Check size={12} aria-label={t("已充满")} />}
            {linked && cell.charging && (
              <Zap size={12} className="text-success" fill="currentColor" aria-label={t("充电中")} />
            )}
            {linked && cell.muted && <MicOff size={13} aria-label={t("已静音")} />}
          </span>
        )
      })}
    </span>
  )
}

export function lastReadingTime(d: Device) {
  if (d.cachedAt == null) return undefined
  return t("上次更新") + " " + new Date(d.cachedAt * 1000).toLocaleString(dateLocale())
}

function CardReading({ d, estimate }: { d: Device; estimate: boolean }) {
  const pending = d.pendingReading && d.percent >= 0 && d.percent <= 100
  if (!pending && !d.live && !d.holding) {
    const last = d.percent >= 0 && d.percent <= 100
    const Icon = last ? HistoryIcon : !d.connected ? Unplug : d.asleep ? Moon : CircleDashed
    return (
      <span className="previous" title={lastReadingTime(d)}>
        <Icon size={16} strokeWidth={1.7} aria-hidden />
        {last ? t("上次电量") : !d.connected ? t("等待重连") : d.asleep ? t("休眠") : t("等待读数")}
        {last && <strong>{formatReading(d)}</strong>}
      </span>
    )
  }
  const approximate = d.level && d.level !== d.percent + "%"
  return (
    <span className="current" title={lastReadingTime(d)}>
      <span className="readout">
        <span className="runtime-reading">
          <strong className={approximate ? "label-value" : undefined}>
            {approximate ? (
              formatReading(d)
            ) : (
              <>
                {d.percent}
                <small>%</small>
              </>
            )}
          </strong>
          {!pending && estimate && <RuntimeEstimate d={d} part={cellName(d.forecast?.part ?? "", d.kind)} />}
        </span>
        {pending ? <span>{t("上次电量")}</span> : d.batteries?.length ? (
          <Cells d={d} />
        ) : d.health != null ? (
          <span>
            {t("电池健康度")} {d.health}%
          </span>
        ) : d.millivolts > 0 ? (
          <span>{(d.millivolts / 1000).toFixed(2)} V</span>
        ) : null}
      </span>
      {!stateLabel(d.level) && (
        <span className="charge-track" aria-hidden>
          <span style={{ width: d.percent + "%" }} />
        </span>
      )}
    </span>
  )
}

const Tile = memo(function Tile({ d, settings, open }: {
  d: Device
  settings: Snapshot["settings"]
  open: (key: string) => void
}) {
  const limits = deviceLevels(d, settings)
  const low = limits[0]
  return (
    <Card className={"tile " + color(d, low)}>
      <button className="tile-inner" data-device-key={d.key} onClick={() => open(d.key)}>
        <span className="device-head">
          <SymbolIcon d={d} />
          <span className="title-copy">
            <strong title={d.title}>{d.title}</strong>
            <span className="device-meta">
              <Connection d={d} />
              <span className="state">
                {!d.connected ? (
                  <Unplug size={13} />
                ) : d.asleep ? (
                  <Moon size={13} />
                ) : d.live && d.charging ? (
                  <Zap size={13} fill="currentColor" />
                ) : (d.live || d.holding) && (d.hardwareLow || lowReading(d, low)) ? (
                  <CircleAlert size={14} strokeWidth={2.3} />
                ) : (
                  <i />
                )}
                {status(d, limits)}
              </span>
            </span>
          </span>
          <ChevronRight className="open-detail" size={16} strokeWidth={1.8} aria-hidden />
        </span>
        <CardReading d={d} estimate={settings.record && settings.card_runtime} />
      </button>
    </Card>
  )
})

export const Overview = memo(function Overview({ devices, polling, settings, inspect }: {
  devices: Device[]
  polling: boolean
  settings: Snapshot["settings"]
  inspect: (key: string) => void
}) {
  const [query, setQuery] = useState("")
  const [filter, setFilter] = useState("all")
  const counts: Record<string, number> = { all: 0, online: 0, sleep: 0, offline: 0, hidden: 0 }
  const search = query.trim().toLowerCase()
  const shown = devices.filter(d => {
    const state = d.pref.hidden ? "hidden" : phase(d)
    counts[state]++
    if (!d.pref.hidden) counts.all++
    if (filter === "all" ? d.pref.hidden : filter !== state) return false
    return !search || [d.title, d.name, d.via, d.kind].join(" ").toLowerCase().includes(search)
  })
  const tabs = [
    ["all", t("全部")],
    ["online", t("已连接")],
    ["sleep", t("休眠")],
    ["offline", t("未连接")],
  ]
  if (counts.hidden || filter === "hidden") tabs.push(["hidden", t("已隐藏")])
  return (
    <>
      <section className="filters" data-retain={query || filter !== "all" ? "" : undefined}>
        <div className="states">
          {tabs.map(([key, label]) => (
            <button key={key} aria-pressed={filter === key} onClick={() => setFilter(key)}>
              {label}
              <span>{counts[key]}</span>
            </button>
          ))}
        </div>
        <label className="find">
          <Search size={16} aria-hidden />
          <input
            type="search"
            aria-label={t("搜索设备")}
            placeholder={t("搜索设备")}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
        </label>
      </section>
      {shown.length ? (
        <div className="devices">
          {shown.map((d) => (
            <Tile d={d} settings={settings} key={d.key} open={inspect} />
          ))}
        </div>
      ) : (
        <div className="grid place-content-center justify-items-center gap-3 pt-24 text-center">
          {polling ? (
            <CircleDashed className="animate-spin text-accent" size={36} />
          ) : (
            <WifiOff className="text-muted" size={36} />
          )}
          <strong className="text-lg">{polling ? t("正在扫描设备…") : t("未找到设备")}</strong>
          <p className="text-muted text-sm">
            {filter === "all" && !query ? t("唤醒设备，检查连接后刷新。") : t("试试其他筛选条件。")}
          </p>
          {!polling && filter === "all" && !query && (
            <Button variant="secondary" onPress={() => void action("support")}>{t("申请设备支持")}</Button>
          )}
          {(filter !== "all" || query) && (
            <Button
              variant="secondary"
              onPress={() => {
                setFilter("all")
                setQuery("")
              }}
            >
              {t("清除筛选")}
            </Button>
          )}
        </div>
      )}
    </>
  )
})
