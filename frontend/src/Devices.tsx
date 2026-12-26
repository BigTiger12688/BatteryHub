import { RuntimeEstimate } from "./RuntimeEstimate"
import { motion } from "motion/react"
import { memo, useState } from "react"
import { cellName, formatReading, formatCellStatus, lowReading, stateLabel } from "./reading"
import { Button, Card } from "@heroui/react"
import {
  Battery, CircleAlert, Bluetooth, History as HistoryIcon, Check, ChevronRight, CircleDashed,
  Gamepad2, Headphones, Keyboard, Laptop, Mic, MicOff, MonitorSmartphone, Moon, Mouse, Radio,
  Pin, PinOff, RefreshCw, Settings2, Search, Smartphone, Speaker, Unplug, Usb, WifiOff, Zap, type LucideIcon,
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
export function SymbolIcon({ d, small = false }: { d: Device; small?: boolean }) {
  const Icon = deviceIcon(d)
  return (
    <span className={"device-symbol" + (small ? " compact" : "") + (!d.live && !d.holding ? " quiet" : "")}>
      <Icon size={small ? 19 : 26} strokeWidth={1.75} aria-hidden />
    </span>
  )
}
const phase = (d: Device) => (!d.connected ? "offline" : d.asleep ? "sleep" : "online")
export function status(d: Device, levels: Levels, compact = false) {
  if (!d.connected) return t("未连接")
  if (!d.live) {
    if (d.readingReason === "noResponse") return t("设备未响应")
    if (d.readingReason === "deferred") return t("推迟查询")
    if (d.readingReason === "charging") return t("充电中")
    if (d.readingReason === "pending") return t("等待读数")
    if (d.readingReason === "waiting" && !d.batteries?.some(c => c.online)) return t("等待读数")
  }
  if (d.asleep) return t("休眠")
  if (d.pendingReading) return t("等待读数")
  if (!d.live) {
    const only = d.batteries?.filter((cell) => cell.online)
    if (only?.length === 1 && only[0].status) return formatCellStatus(only[0])
    return compact && d.cachedAt == null ? t("等待读数") : t("已连接")
  }
  if (d.hardwareLow) {
    if (!d.charging && !stateLabel(d.level) && d.percent <= levels[1]) return warningLabel(d.percent, levels)
    return t("硬件低电信号")
  }
  if (d.inferredFull) return t("可能已充满")
  if (d.full) return t("已充满")
  if (d.charging) return t("充电中")
  if (stateLabel(d.level)) return compact ? formatReading(d) : t("已连接")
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
function Cells({ d, percent = true, compact = false }: { d: Device; percent?: boolean; compact?: boolean }) {
  const all = d.batteries ?? []
  const summary = compact && (all.length > 3 || all.some((c) => cellName(c.name, d.kind).length > 9))
  const lowest = all.find((c) => c.online && c.percent === d.percent && (c.level ?? "") === d.level && c.charging === d.charging)
    ?? all.find((c) => c.online)
    ?? all[0]
  const shown = summary ? [lowest] : all
  const title = summary ? all.map((cell) => cellName(cell.name, d.kind) + " " +
    (!cell.online ? t("离线") : percent && cell.percent >= 0 ? formatReading(cell) : formatCellStatus(cell))).join(" · ") : undefined
  return (
    <span className={summary ? "cells cells-summary" : "cells"} title={title}>
      {shown.map((cell, i) => {
        const linked = cell.online && d.connected
        return (
          <span key={i} className={linked ? "" : "cell-off"}>
            <span className="cell-name" title={cellName(cell.name, d.kind)}>{cellName(cell.name, d.kind)}</span>{" "}
            <b>{linked ? (percent && cell.percent >= 0 ? formatReading(cell) : formatCellStatus(cell)) : t("离线")}</b>
            {linked && cell.full && !cell.charging && (!cell.level ? cell.percent !== 100 : cell.level !== "Full") && <Check size={12} aria-label={t("已充满")} />}
            {linked && cell.charging && (
              <Zap size={12} className="text-success" fill="currentColor" aria-label={t("充电中")} />
            )}
            {linked && cell.muted && <MicOff size={13} aria-label={t("已静音")} />}
          </span>
        )
      })}
      {summary && all.length > 1 && <b>+{all.length-1}</b>}
    </span>
  )
}

export function lastReadingTime(d: Device) {
  const time = d.lastReadingAt ?? d.cachedAt
  if (time == null) return undefined
  const ago = age(d)
  return t("上次更新") + " " + new Date(time * 1000).toLocaleString(dateLocale()) + (ago ? " · " + ago : "")
}

function age(d: Device) {
  const sec = d.readingAgeSeconds
  if (sec == null || d.live || sec < 0) return ""
  const format = new Intl.RelativeTimeFormat(dateLocale(), { style: "short" })
  if (sec < 60) return format.format(-sec, "second")
  if (sec < 3600) return format.format(-Math.floor(sec / 60), "minute")
  if (sec < 86400) return format.format(-Math.floor(sec / 3600), "hour")
  return format.format(-Math.floor(sec / 86400), "day")
}

function MiniReading({ d, show }: { d: Device; show: boolean }) {
  const known = d.percent >= 0 && d.percent <= 100
  const value = known ? formatReading(d) : ""
  // Keep the gauge during the bounded sleep transition only.
  if (!d.live && !d.holding) {
    const StateIcon = !d.connected ? Unplug : d.asleep ? Moon : CircleDashed
    const last = value && show
    return (
      <span className="last-reading" title={lastReadingTime(d)}>
        {last ? (
          <>
            <strong>{value}</strong>
            <small>{t("上次电量")}</small>
          </>
        ) : (
          <>
            <StateIcon size={18} strokeWidth={1.7} aria-hidden />
          </>
        )}
      </span>
    )
  }
  // A binary state such as Normal conveys no fill ratio.
  if (show && (stateLabel(d.level) || value.length > 5))
    return <span className="last-reading"><strong>{value}</strong></span>
  const useText = d.level && d.level !== d.percent + "%"
  return (
    <span className={"gauge" + (useText ? " approximate" : "")} title={lastReadingTime(d)} aria-label={show ? value : undefined}>
      <svg viewBox="0 0 80 80" aria-hidden>
        <circle className="gauge-track" cx="40" cy="40" r="35" />
        {d.percent > 0 && (
          <motion.circle
            className="gauge-fill"
            cx="40"
            cy="40"
            r="35"
            initial={false}
            animate={{ pathLength: d.percent / 100 }}
            transition={{ duration: 0.34 }}
          />
        )}
      </svg>
      {show ? (
        <span>
          {useText ? (
            formatReading(d)
          ) : (
            <>
              {d.percent}
              <small>%</small>
            </>
          )}
        </span>
      ) : (
        <Battery size={16} aria-hidden />
      )}
    </span>
  )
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
        {last && age(d) && <span className="truncate">{age(d)}</span>}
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
          <motion.span
            initial={false}
            animate={{ width: d.percent + "%" }}
            transition={{ duration: 0.3 }}
          />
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

export function Hover({ snap }: { snap: Snapshot }) {
  const { pinned, hover_percent } = snap.settings
  const list = snap.devices.filter((d) => !d.pref.hidden)
  return (
    <section className="panel">
      <header className="flex items-center gap-2 pl-4 pr-2" data-tauri-drag-region>
        <img className="mark small" src="./batteryhub.svg" alt="" draggable={false} />
        <strong className="text-sm flex-1" data-tauri-drag-region>
          BatteryHub
        </strong>
        <Button
          size="sm"
          variant="ghost"
          isIconOnly
          aria-label={t("刷新")}
          onPress={() => void action("refresh")}
        >
          <RefreshCw size={15} className={snap.polling ? "animate-spin" : ""} />
        </Button>
        <Button
          size="sm"
          variant={pinned ? "secondary" : "ghost"}
          isIconOnly
          aria-label={pinned ? t("取消固定") : t("固定浮窗")}
          onPress={() => void action("pin")}
        >
          {pinned ? <PinOff size={15} /> : <Pin size={15} />}
        </Button>
      </header>
      <div className="hover-list">
        {list.length ? (
          list.map((d) => (
            <button
              key={d.key}
              className={"peek " + color(d, deviceLevels(d, snap.settings)[0])}
              onClick={() => void action("inspect", { key: d.key })}
            >
              <SymbolIcon d={d} small />
              <span className="min-w-0 flex-1 flex flex-col gap-1">
                <span className="text-sm truncate font-semibold" title={d.title}>{d.title}</span>
                <span className="text-xs text-muted truncate">
                  {d.batteries?.length && d.connected && !d.asleep && !d.pendingReading ? (
                    <>
                      <Cells d={d} percent={hover_percent} compact />
                      {snap.settings.record && snap.settings.hover_runtime &&
                        <RuntimeEstimate d={d} part={cellName(d.forecast?.part ?? "", d.kind)} />}
                    </>
                  ) : (
                    <span className="runtime-line">
                      <span className="truncate" title={lastReadingTime(d)}>
                        {[status(d, deviceLevels(d, snap.settings), true), age(d)].filter(Boolean).join(" · ")}
                      </span>
                      {snap.settings.record && snap.settings.hover_runtime && <RuntimeEstimate d={d} />}
                    </span>
                  )}
                </span>
              </span>
              <MiniReading d={d} show={hover_percent} />
            </button>
          ))
        ) : (
          <div className="text-center text-sm text-muted p-4">
            {snap.polling ? t("正在扫描设备…") : t("未找到设备")}
          </div>
        )}
      </div>
      <footer>
        <Button variant="ghost" size="sm" onPress={() => void action("settings")}>
          <Settings2 size={15} />
          {t("设置")}
        </Button>
        <Button variant="ghost" size="sm" className="text-accent" onPress={() => void action("open")}>
          {t("打开主界面")}
          <ChevronRight size={14} />
        </Button>
      </footer>
    </section>
  )
}
