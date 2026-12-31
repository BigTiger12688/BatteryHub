import { RuntimeHint } from "./RuntimeGuidance"
import { QuickFrame, type QuickBox } from "./QuickFrame"
import { pendingEstimate, recentRuntime, RuntimeEstimate, runtimeValue } from "./RuntimeEstimate"
import { StudioShape } from "./StudioShape"
import { StudioGauge } from "./StudioGauge"
import { StudioHistory, period as chartPeriod } from "./StudioHistory"
import { cellCaptions, CellLine } from "./StudioCells"
import { baseChart } from "./StudioLayers"
import { type Design, type Layer, type Target, displayDesign, resolveDesign, position, readLayouts, ringLabels, width } from "./CardStudioLayout"
import "./CardStudioFace.css"
import { MotionContext, useCharge, useDeviceEffects } from "./useMotion"
import { revealGroup } from "./interfaceMotion"
import { memo, useContext, useLayoutEffect, useMemo, useRef, useState, type CSSProperties } from "react"
import { PixelContext, PixelDevice } from "./PixelMark"
import { cellName, cellReading, cellReporting, cellUnavailable, formatReading, formatCellStatus, lowReading, presentation, stateLabel, waitingForSignal } from "./reading"
import { Button, Card, Meter } from "@heroui/react"
import {
  AppWindow, Battery, CircleAlert, Bluetooth, History as HistoryIcon, Check, ChevronRight, CircleDashed,
  Gamepad2, Headphones, Keyboard, Laptop, Mic, MicOff, Tablet, Moon, Mouse, Radio, SquareMousePointer,
  Pin, PinOff, RefreshCw, Settings2, Search, Smartphone, Speaker, Unplug, Usb, WifiOff, Zap, type LucideIcon,
} from "lucide-react"
import { action, iconsVisible, type Device, type Snapshot } from "./model"
import { t, dateLocale } from "./i18n"
import { deviceLevels, warningLabel } from "./thresholds"
import { deviceSymbol, type DeviceSymbol } from "./deviceSymbols"
import { deviceMatcher } from "./deviceMatcher"
import { fontStyle, needsFontInfo } from "./StudioFonts"
import { useStudioFonts } from "./useStudioFonts"
import { StudioMedia, useSurfaceImage } from "./StudioMedia"
import { StudioDecoration } from "./StudioDecorations"
import type { Levels } from "./model"

const glyphs: Record<DeviceSymbol, LucideIcon> = {
  mouse: Mouse,
  keyboard: Keyboard,
  headset: Headphones,
  gamepad: Gamepad2,
  microphone: Mic,
  phone: Smartphone,
  speaker: Speaker,
  laptop: Laptop,
  tablet: Tablet,
  battery: Battery,
}
export function deviceIcon(d: Device, override?: string) {
  return glyphs[deviceSymbol(override ?? d.pref.display_icon ?? d.icon ?? d.kind) ?? "battery"]
}
export function SymbolIcon({ d, small = false }: { d: Device; small?: boolean }) {
  const Icon = deviceIcon(d)
  const pixel = useContext(PixelContext)
  const kind = deviceSymbol(d.pref.display_icon ?? d.icon ?? d.kind) ?? "battery"
  return (
    <span className={"device-symbol" + (small ? " compact" : "") + (!d.live && !d.holding ? " quiet" : "")}>
      {pixel ? <PixelDevice kind={kind} size={small ? 22 : 32} /> :
        <Icon size={small ? 19 : 26} strokeWidth={1.75} aria-hidden />}
    </span>
  )
}
const phase = (d: Device) => (!d.connected ? "offline" : d.asleep ? "sleep" : "online")
export function status(d: Device, levels: Levels, compact = false) {
  if (waitingForSignal(d)) return t("等待设备连接")
  if (!d.connected) return t("未连接")
  if (!d.live) {
    if (d.readingReason === "noResponse") return t("设备未响应")
    // Deferral is a scheduling decision. Keep the known link state and
    // let the reading itself show its original age, even across polls.
    if (d.readingReason === "deferred" && !d.asleep && d.cachedAt == null) return t("等待读数")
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
  if (d.reportedFull ?? d.full) return t("已充满")
  if (d.inferredFull) return t("可能已充满")
  if (d.charging || d.level === "Charging") return t("充电中")
  if (d.systemPower && d.percent > levels[0]) {
    if (d.systemPower === "external") return t("已接通电源")
    if (d.systemPower === "battery") return t("电池供电")
    return t("电源状态未知")
  }
  if (stateLabel(d.level)) return compact ? formatReading(d) : t("已连接")
  return d.percent <= levels[0] ? warningLabel(d.percent, levels) : t("已连接")
}
// A named level can already convey the charge status in the value column.
function statusBesideReading(d: Device, limits: Levels, compact = false) {
  const label = status(d, limits, compact)
  return d.live && d.level && label === formatReading(d) ? t("已连接") : label
}
function color(d: Device, low: number) {
  if (!d.live && !d.holding) return "faded"
  if (d.hardwareLow) return "critical"
  if (d.charging) return "charging"
  return lowReading(d, low) ? "critical" : "normal"
}
function Connection({ d }: { d: Device }) {
  const Icon = d.systemPower ? Laptop : /bluetooth|^bt|ble/i.test(d.via) ? Bluetooth : /usb|hid/i.test(d.via) ? Usb : Radio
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
  const lowest = all.find((c) => cellReporting(c) && c.percent === d.percent && (c.level ?? "") === d.level && c.charging === d.charging)
    ?? all.find(cellReporting)
    ?? all.find((c) => c.online)
    ?? all[0]
  const shown = summary ? [lowest] : all
  const title = summary ? all.map((cell) => cellName(cell.name, d.kind) + " " +
    (d.connected ? cellReading(cell, percent) : t("离线"))).join(" · ") : undefined
  return (
    <span className={summary ? "cells cells-summary" : "cells"} title={title}>
      {shown.map((cell, i) => {
        const linked = d.connected && !cellUnavailable(cell)
        return (
          <span key={i} className={linked ? "" : "cell-off"}>
            <span className="cell-name" title={cellName(cell.name, d.kind)}>{cellName(cell.name, d.kind)}</span>{" "}
            <b>{d.connected ? cellReading(cell, percent) : t("离线")}</b>
            {linked && cell.full && !cell.charging && (!cell.level ? cell.percent !== 100 : cell.level !== "Full") && <Check size={12} aria-label={t("已充满")} />}
            {linked && cell.charging && !cell.full && !cell.inferred_full && (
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

function age(d: Device, style: Intl.RelativeTimeFormatStyle = "short") {
  const sec = d.readingAgeSeconds
  if (sec == null || d.live || sec < 0) return ""
  const format = new Intl.RelativeTimeFormat(dateLocale(), { style })
  if (sec < 60) return format.format(-sec, "second")
  if (sec < 3600) return format.format(-Math.floor(sec / 60), "minute")
  if (sec < 86400) return format.format(-Math.floor(sec / 3600), "hour")
  return format.format(-Math.floor(sec / 86400), "day")
}

function MiniReading({ d, show }: { d: Device; show: boolean }) {
  const gauge = useRef<HTMLSpanElement>(null)
  const charge = useCharge(d, true, gauge)
  useDeviceEffects(gauge, d, !!d.hardwareLow)
  const known = d.percent >= 0 && d.percent <= 100
  const value = known ? formatReading(d) : ""
  // Keep the gauge during the bounded sleep transition only.
  if (!d.live && !d.holding) {
    const StateIcon = waitingForSignal(d) ? CircleDashed : !d.connected ? Unplug : d.asleep ? Moon : CircleDashed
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
    <span ref={gauge} className={"gauge" + (useText ? " approximate" : "")} title={lastReadingTime(d)} aria-label={show ? value : undefined}>
      <svg viewBox="0 0 80 80" aria-hidden>
        <circle className="gauge-track" cx="40" cy="40" r="35" />
        {!d.level && charge > 0 && (
          <circle
            className="gauge-fill"
            cx="40"
            cy="40"
            r="35"
            pathLength={100}
            strokeDasharray={charge + " 100"}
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
// Keep the measured value on the meter. Only its artwork interpolates, and
// only the sweep is clipped so the light can follow the end of the fill.
export function ChargeTrack({ value, frame }: { value: number; frame: number }) {
  return (
    <Meter value={value} aria-label={value + "%"} aria-hidden className="charge-meter"
      render={props => <span {...props} />}>
      <Meter.Track<"span"> className="charge-track" render={props => <span {...props} />}>
        <Meter.Fill<"span"> render={props => <span {...props} style={{ ...props.style, width: frame + "%" }} />}>
          <span className="charge-clip"><span className="charge-flow" /><span className="charge-sweep" /></span>
          <span className="charge-point" />
        </Meter.Fill>
      </Meter.Track>
    </Meter>
  )
}

function CardReading({ d, estimate }: { d: Device; estimate: boolean }) {
  const artwork = useRef<HTMLSpanElement>(null)
  const charge = useCharge(d, true, artwork)
  const pending = d.pendingReading && d.percent >= 0 && d.percent <= 100
  if (!pending && !d.live && !d.holding) {
    const last = d.percent >= 0 && d.percent <= 100
    const Icon = last ? HistoryIcon : waitingForSignal(d) ? CircleDashed : !d.connected ? Unplug : d.asleep ? Moon : CircleDashed
    return (
      <span className="previous" title={lastReadingTime(d)}>
        <Icon size={16} strokeWidth={1.7} aria-hidden />
        {last ? t("上次电量") : waitingForSignal(d) ? t("暂无读数") : !d.connected ? t("等待重连") : d.asleep ? t("休眠") : t("等待读数")}
        {last && age(d) && <span className="truncate">{age(d)}</span>}
        {last && <strong>{formatReading(d)}</strong>}
      </span>
    )
  }
  const approximate = d.level && d.level !== d.percent + "%"
  return (
    <span ref={artwork} className="current" title={lastReadingTime(d)}>
      <span className="readout">
        <span className="runtime-reading">
          <strong className={approximate ? "label-value" : undefined} aria-label={formatReading(d)}>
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
      {!d.level && <ChargeTrack value={d.percent} frame={charge} />}
    </span>
  )
}

type FaceProps = {
  d: Device
  design: Design
  target: Target
  settings: Snapshot["settings"]
  updated?: number
  popup?: { polling: boolean; locked?: boolean }
  builtinHover?: boolean
  editing?: boolean
}

const hoverActions: Partial<Record<Layer["kind"], [LucideIcon | null, string]>> = {
  hoverTitle: [null, "设备详情"],
  refresh: [RefreshCw, "刷新"],
  pin: [Pin, "固定浮窗"],
  settings: [Settings2, "设置"],
  inspect: [SquareMousePointer, "查看设备详情"],
  open: [AppWindow, "打开主界面"],
}

function PopupLayer({ item, control, style, deviceKey, popup }: {
  item: Layer
  control: [LucideIcon | null, string]
  style: CSSProperties
  deviceKey: string
  popup: FaceProps["popup"]
}) {
  const [Glyph, fallback] = control
  const title = item.kind === "hoverTitle"
  const text = item.text.trim() || t(fallback)
  const showText = item.showLabel !== false
  const content = (
    <span className="studio-control-inner" style={{ justifyContent: item.align }}>
      {item.showIcon !== false && (Glyph
        ? <Glyph aria-hidden className={item.kind === "refresh" && popup?.polling ? "animate-spin" : undefined} />
        : <img src="./batteryhub.svg" alt="" draggable={false} />)}
      {showText && <span>{text}</span>}
      {title && <span aria-hidden className="year-art" />}
    </span>
  )
  const props = { className: "studio-content studio-control", "data-kind": item.kind, style }
  // The designer owns its own hit targets. The caption is a drag region
  // only in the live, single-device popup.
  if (!popup || title) return (
    <span {...props} data-tauri-drag-region={popup && title && !popup.locked ? true : undefined}
      role={popup && title ? "heading" : undefined} aria-level={popup && title ? 1 : undefined}
      aria-label={popup && title ? text : undefined}>
      {content}
    </span>
  )
  return (
    <Button {...props} variant="ghost" isIconOnly={!showText} aria-label={text}
      onPress={() => void (item.kind === "inspect" ? action("inspect", { key: deviceKey }) : action(item.kind))}>
      {content}
    </Button>
  )
}

function detailLabel(kind: Layer["kind"]) {
  switch (kind) {
    case "connection": return t("连接方式")
    case "batteryInfo": return t("电池信息")
    case "lowAlert": return t("低电提醒")
    case "updated": return t("上次更新")
  }
}

// The editor preview and live surfaces share the same data formatting
// and geometry. Drag handles live outside this clipped drawing.
export function CardFace({ d, design, target, settings, updated, popup, builtinHover, editing }: FaceProps) {
  const limits = deviceLevels(d, settings)
  const face = useRef<HTMLSpanElement>(null)
  const { labels, clocks } = useMemo(() => ringLabels(design.items), [design.items])
  const charge = useCharge(d, !editing && design.items.some(i => i.kind === "bar" || i.kind === "ring"), face)
  useDeviceEffects(face, d, color(d, limits[0]) === "critical", !editing)
  const { faces } = useStudioFonts(design.items.some(item => needsFontInfo(item.font)))
  const known = d.percent >= 0 && d.percent <= 100
  const current = d.live && !d.holding && !d.pendingReading && d.cachedAt == null
  const milestone = current && settings.record ? recentRuntime(d.forecast) : undefined
  const recent = current || (d.holding && !d.pendingReading)
  const reading = !known ? status(d, limits, true) :
    current ? formatReading(d) : t("上次电量") + " " + formatReading(d)
  const fill = recent && known && !d.level ? charge : undefined
  const background = design.background || (target === "overview" || design.width ? "var(--surface)" : "var(--surface-secondary)")
  const unit = (n: number) => n * 100 / (design.width ?? width[target]) + "cqw"
  const mask = useSurfaceImage(design.mask?.media, design.mask?.removeMatte ? "matte" : "alpha", face)
  const asArt = design.mask?.background && mask
  const picture = useSurfaceImage(design.mask?.background ? undefined : design.backgroundImage, false, face)
  const paint = design.gradient ? `linear-gradient(120deg, ${background}, ${design.gradient})` : background
  const outline = design.outline?.map(([x, y]) => x + "% " + y + "%").join(", ")
  const health = d.health != null && t("电池健康度") + " " + d.health + "%"
  const voltage = current && d.millivolts > 0 && (d.millivolts / 1000).toFixed(2) + " V"
  function value(item: Layer) {
    switch (item.kind) {
      case "name": return d.title
      case "status": return status(d, limits)
      case "connection": return d.via
      // Explicit reading layers always show the chosen measurement. A
      // standalone cached reading must be identifiable even without a label.
      case "reading": return !known ? "—" : current || clocks.has(item) ? formatReading(d) : "↺ " + formatReading(d)
      case "health": return health
      case "voltage": return voltage
      case "batteryInfo": {
        const percent = target === "overview" || settings.hover_percent !== false
        let level = known && (percent || stateLabel(d.level)) ? reading : ""
        if (!level && current && known) {
          level = d.systemPower || d.charging || d.full || d.inferredFull || d.hardwareLow || lowReading(d, limits[0])
            ? status(d, limits) : t("正常")
        }
        return [level, health, voltage].filter(Boolean).join(" · ")
      }
      case "lowAlert": return settings.low_alerts === false || d.pref.levels?.[0] === 0
        ? t("已关闭") : limits.map(n => n + "%").join(" / ")
      case "runtime": {
        if (milestone) return target === "hover" && item.showLabel === true ? milestone.value : milestone.text
        if (target === "hover" && item.showLabel === true) {
          if (!current || !settings.record) return "—"
          return runtimeValue(d.forecast) || (d.forecast?.reason === "externalPower" ? t("已接通电源") :
            d.forecast?.reason === "unknownPower" ? t("电源状态未知") :
            d.forecast?.reason === "scale" ? t("仅有电量档位，无法估算时间") :
            d.forecast?.reason === "offline" ? "—" : pendingEstimate(d.forecast?.guidance?.state))
        }
        const text = current && settings.record && runtimeValue(d.forecast)
        return text && (d.forecast?.toFull === 0 ? text :
          t(d.forecast?.toFull != null ? "约 %s 充满" : "约剩 %s").replace("%s", text))
      }
      case "updated": {
        // A refresh cannot give a cached, pending or disconnected device a
        // newer sample. Snapshot timestamps are Unix seconds, as is cachedAt.
        const at = d.lastReadingAt ?? d.cachedAt ?? (current ? updated : undefined)
        if (!at || at < 0) return "—"
        const date = new Date(at * 1000)
        if (!Number.isFinite(date.getTime())) return "—"
        if (target !== "hover") return date.toLocaleTimeString(dateLocale())
        const compact = item.showLabel === false && item.w < item.size * 11
        return (!current ? "↺ " : "") +
          (compact ? date.toLocaleTimeString(dateLocale()) : date.toLocaleString(dateLocale()))
      }
      case "image":
      case "gif":
      case "svg": return <StudioMedia item={item} editing={editing} />
      case "statusLight":
      case "scale":
      case "tag":
      case "corners":
      case "divider": return <StudioDecoration item={item} device={d} label={status(d,limits,true)}
        limits={limits} alerts={settings.low_alerts !== false && d.pref.levels?.[0] !== 0}
        current={current && d.connected && !d.asleep} />
      case "text": return item.text
      case "historyStats":
        if (target === "hover" && item.showLabel === true && item.metric === "period")
          return chartPeriod((item.chart ?? baseChart).hours)
        // fall through
      case "history": return <StudioHistory timeline={target === "hover" && item.showLabel === true} chart={item.chart ?? baseChart}
        metric={item.kind === "historyStats" ? item.metric ?? "range" : undefined}
        d={d} updated={updated} record={settings.record} w={item.w} h={item.h} />
      case "icon": {
        if (item.pixel) return <PixelDevice size="100%" tinted
          kind={deviceSymbol(item.icon ?? d.pref.display_icon ?? d.icon ?? d.kind) ?? "battery"} />
        const Icon = deviceIcon(d, item.icon)
        return <Icon width="100%" height="100%" strokeWidth={item.stroke ?? 1.75} aria-hidden />
      }
      case "bar":
      case "ring": {
        const label = labels.get(item)
        return <StudioGauge item={item} percent={fill} label={reading} hasValueLayer={!!label}
          history={!!label && clocks.has(label) && known && !current} />
      }
      case "shape": return <StudioShape w={item.w} h={item.h} geometry={item.geometry} radius={item.size} />
    }
  }
  return (
    <>
    {/* Keep the original image below the masked content. Masking the artwork
        a second time would square its alpha and darken translucent edges. */}
    {asArt && <span aria-hidden className="studio-contour-fill"
      style={{ backgroundImage: `url("${mask}")` }} />}
    <span ref={face} title={target === "hover" && !popup && !editing ? d.title : undefined}
      className={"studio-face " + color(d, limits[0]) + (builtinHover ? " seasonal-caption" : "")} style={{
      visibility: design.mask && mask === undefined ? "hidden" : undefined,
      background: asArt ? "transparent" : picture ? `url("${picture}") center / cover no-repeat, ${paint}` : paint,
      maskImage: mask ? `url("${mask}")` : undefined,
      maskSize: mask ? "100% 100%" : undefined,
      maskRepeat: mask ? "no-repeat" : undefined,
      maskMode: mask ? "alpha" : undefined,
      borderRadius: outline || mask ? 0 : unit(design.radius), clipPath: outline ? "polygon(" + outline + ")" : undefined,
      color: design.ink || "var(--foreground)",
    }}>
      {popup && (
        <button type="button" className="studio-inspect-area" aria-label={d.title} aria-description={t("查看设备详情")}
          onClick={() => void action("inspect", { key: d.key })} />
      )}
      {design.items.map((item, i) => {
        const control = target === "hover" && hoverActions[item.kind]
        const style: CSSProperties = {
          ...position(item, target, design.height, design.width), opacity: item.opacity / 100,
          fontSize: unit(item.kind === "reading" && !current && !clocks.has(item) ? Math.min(item.size, item.w / 4.5) : item.size),
          ...fontStyle(faces, item.font, item.bold), textAlign: item.align,
        }
        if (control) return <PopupLayer key={i} item={item} control={control} deviceKey={d.key} popup={popup}
          style={{ ...style, color: item.color || design.ink || (item.kind === "inspect" || item.kind === "open"
            ? "var(--accent-ink)" : "var(--foreground)") }} />
        const cells = item.kind === "cells" || item.kind === "batteryInfo"
          ? cellCaptions(d,item,item.kind === "cells" || target === "overview" || settings.hover_percent !== false)
          : undefined
        const result = cells?.full ?? value(item)
        const output = result || "—"
        // Optional layers without content remain selectable in the editor.
        // A user-written dash is real content and must stay visible.
        const empty = item.kind === "tag" ? !item.text : !result && (item.kind === "cells" || item.kind === "runtime" || item.kind === "text")
        const label = target === "hover" && (item.kind === "runtime" && item.showLabel === true
          ? milestone?.label ?? t(d.forecast?.toFull != null || (d.forecast?.charging ?? d.charging) ? "预计充满" : "预计剩余")
          : item.kind === "historyStats" && item.showLabel === true ? t("电量走势") : detailLabel(item.kind))
        const tone = item.kind === "status" || (item.kind === "reading" && (recent ? d.hardwareLow || lowReading(d, limits[0]) : !clocks.has(item))) ? "var(--status)" :
          ["bar", "ring", "icon", "shape", "history"].includes(item.kind) ? "var(--meter)" :
          label || ["name", "text", "reading", "tag", "scale", "statusLight", "corners"].includes(item.kind) ? undefined : "var(--muted)"
        return (
          <span key={i + "-" + item.kind} className="studio-content" data-kind={item.kind} data-empty-layer={empty || undefined} style={{
            ...style, color: item.color || design.ink || tone,
          }}>
            {label && item.showLabel !== false && typeof output === "string" ? (
              <span className="studio-detail" title={item.kind === "runtime" && d.forecast?.guidance ? undefined : label + " · " + output}>
                <span className="studio-detail-label">{label}</span>
                {cells ? <CellLine captions={cells} item={item} detail /> :
                  item.kind === "runtime" && !milestone && builtinHover && current && settings.record &&
                    d.forecast?.guidance && d.forecast.guidance.state !== "ready"
                    ? <RuntimeHint forecast={d.forecast} part={cellName(d.forecast.part, d.kind)}
                        inspect={popup ? () => void action("inspect", { key: d.key }) : undefined} />
                    : <span className="studio-detail-value">{output}</span>}
              </span>
            ) : cells ? <CellLine captions={cells} item={item} /> :
              typeof output === "string" ? <span title={item.kind === "reading" ? reading : output}
                aria-label={item.kind === "reading" && !current ? reading : undefined}>{output}</span> : output}
          </span>
        )
      })}
    </span>
    </>
  )
}

function CustomTile({ open, ...props }: FaceProps & { open: (key: string) => void }) {
  const { d, settings, target, design } = props
  return (
    <Button variant="ghost" className="studio-tile" data-device-key={d.key}
      style={target === "overview" ? { aspectRatio: width[target] + "/" + design.height } : { height: design.height }}
      aria-label={target === "hover" ? d.title :
        [d.title, statusBesideReading(d, deviceLevels(d, settings)), d.live && formatReading(d)].filter(Boolean).join(" · ")}
      onPress={() => open(d.key)}>
      <CardFace {...props} />
    </Button>
  )
}

const Tile = memo(function Tile({ d, settings, open, design, updated }: {
  design?: Design
  updated?: number
  d: Device
  settings: Snapshot["settings"]
  open: (key: string) => void
}) {
  const limits = deviceLevels(d, settings)
  const tile = useRef<HTMLButtonElement>(null)
  useDeviceEffects(tile, d, color(d, limits[0]) === "critical", !design)
  if (design) return <CustomTile d={d} design={design} target="overview" settings={settings} updated={updated} open={open} />
  const low = limits[0]
  return (
    <Card className={"tile " + color(d, low)}>
      <Button variant="ghost" ref={tile} className="tile-inner" data-device-key={d.key} onPress={() => open(d.key)}>
        <span className="device-head">
          <span className="symbol-stack">
            <span className="charge-aura" aria-hidden />
            <SymbolIcon d={d} />
            <span className="charge-delta" aria-hidden />
          </span>
          <span className="title-copy">
            <strong title={d.title}>{d.title}</strong>
            <span className="device-meta">
              <Connection d={d} />
              <span className="state">
                {waitingForSignal(d) ? (
                  <CircleDashed size={13} />
                ) : !d.connected ? (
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
                {statusBesideReading(d, limits)}
              </span>
            </span>
          </span>
          <ChevronRight className="open-detail" size={16} strokeWidth={1.8} aria-hidden />
        </span>
        <CardReading d={d} estimate={settings.record && settings.card_runtime} />
      </Button>
    </Card>
  )
})

export const Overview = memo(function Overview({ devices, polling, settings, inspect, updated, route, save }: {
  route: (page:string)=>void
  save: (patch:Partial<Snapshot["settings"]>)=>Promise<void>
  devices: Device[]
  updated: number
  polling: boolean
  settings: Snapshot["settings"]
  inspect: (key: string) => void
}) {
  const [query, setQuery] = useState("")
  const [filter, setFilter] = useState("all")
  const mode = useContext(MotionContext)
  const grid = useRef<HTMLDivElement>(null)
  const previousFilter = useRef(filter)
  useLayoutEffect(() => {
    if (previousFilter.current !== filter && grid.current && mode === "full")
      revealGroup(grid.current, ":scope > :is(.tile,.studio-tile)")
    previousFilter.current = filter
  }, [filter, mode])
  const layouts = useMemo(() => readLayouts(settings.card_layouts), [settings.card_layouts])
  const counts: Record<string, number> = { all: 0, online: 0, sleep: 0, offline: 0, hidden: 0 }
  const matches = deviceMatcher(query, t)
  const shown = devices.filter(d => {
    const state = d.pref.hidden ? "hidden" : phase(d)
    counts[state]++
    if (!d.pref.hidden) counts.all++
    if (filter === "all" ? d.pref.hidden : filter !== state) return false
    return matches(d)
  }).map(presentation)
  const tabs = [
    ["all", t("全部")],
    ["online", t("已连接")],
    ["sleep", t("休眠")],
    ["offline", t("未连接")],
  ]
  if (counts.hidden || filter === "hidden") tabs.push(["hidden", t("已隐藏")])
  return (
    <>
      {settings.welcome && settings.hover && counts.all > 0 && !query && filter === "all" && (
        <aside className="mb-4 flex min-w-0 flex-wrap items-center gap-2 rounded-xl bg-surface p-3 text-sm">
          <span className="min-w-0 flex-1 basis-52 wrap-anywhere">
            {settings.tray_mode === "device" ? t("悬停在单设备图标上查看该设备详情。合并图标和固定浮窗显示设备列表。") : t("将鼠标移到托盘图标上，查看各设备的电量。")}
          </span>
          <Button size="sm" variant="secondary" onPress={() => route("help")}>{t("使用帮助")}</Button>
          <Button size="sm" variant="ghost" onPress={() => void save({welcome:false})}>{t("关闭提示")}</Button>
        </aside>
      )}
      <section className="filters" data-retain={query || filter !== "all" ? "" : undefined}>
        <div className="states">
          {tabs.map(([key, label]) => (
            <Button variant="ghost" key={key} aria-pressed={filter === key} onPress={() => setFilter(key)}>
              {label}
              <span>{counts[key]}</span>
            </Button>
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
        <div className="devices" ref={grid}>
          {shown.map(d => {
            const design = displayDesign(layouts, "overview", d)
            return <Tile d={d} design={design} settings={settings} key={d.key} open={inspect}
              updated={design?.items.some(item => item.kind === "updated" || item.chart) ? updated : undefined} />
          })}
        </div>
      ) : (
        <div className="grid place-content-center justify-items-center gap-3 py-10 text-center wrap-anywhere">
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
            <>
              <Button onPress={() => void action("refresh")}><RefreshCw size={16}/>{t("刷新设备")}</Button>
              <div className="grid w-full max-w-lg grid-cols-[repeat(auto-fit,minmax(min(100%,12rem),1fr))] gap-2">
                {([["library","浏览设备库"],["import","导入配置"],["profiles","自定义设备"],["support","申请设备支持"]] as const)
                  .map(([id,label]) => <Button key={id} className="h-auto min-h-10 whitespace-normal wrap-anywhere py-2" variant="secondary" onPress={() => route(id)}>{t(label)}</Button>)}
              </div>
            </>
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

export function Hover({ snap, quick }: { snap: Snapshot; quick?: QuickBox }) {
  const { pinned, hover_percent, hover_locked } = snap.settings
  const pixel = useContext(PixelContext)
  const focused = !quick && !pinned && snap.hoverKey
  const layouts = useMemo(() => readLayouts(snap.settings.card_layouts), [snap.settings.card_layouts])
  const list = snap.devices
    .filter(d => quick
      ? !d.pref.hidden && (snap.settings.quick_view?.show_offline !== false || d.connected)
      : iconsVisible(d, snap.settings) && (focused ? d.key === focused : d.pref.display_location !== "taskbar"))
    .map(presentation)
    .map(d => ({ d, design: displayDesign(layouts, focused ? "hover" : "tray", d, snap.settings, pixel) }))
  const first = list[0]
  if (focused && first?.design?.width) {
    const { d, design } = first
    const { width: w, height } = first.design
    // Coordinates and type are relative to this single fitted box. A small
    // work area can constrain either dimension, including across DPI changes.
    return (
      <section className="panel studio-popup" aria-label={d.title}>
        <div className="studio-list" data-hover-key={d.key}
          style={{ width: `min(100%, ${w}px, ${100 * w / height}cqh)` }}>
          <div className="studio-tile" data-device-key={d.key} style={{ aspectRatio: w + "/" + height }}>
            <CardFace d={d} target="hover" settings={snap.settings} design={design}
              updated={snap.updated} popup={{ polling: !!snap.polling, locked: hover_locked }}
              builtinHover={!resolveDesign(layouts, "hover", d.key) && !resolveDesign(layouts, "tray", d.key)} />
          </div>
        </div>
      </section>
    )
  }
  const title = <>
    <img className="mark small" src="./batteryhub.svg" alt="" draggable={false} />
    <strong className="text-sm flex-1 min-w-0 truncate" data-tauri-drag-region={quick || hover_locked ? undefined : true}>
      {focused ? t("设备详情") : "BatteryHub"}
    </strong>
  </>
  const rows = list.map(({ d, design }) => design ? (
    <div className="studio-list" key={d.key} data-hover-key={focused ? d.key : undefined}>
      <CustomTile d={d} target={focused ? "hover" : "tray"} settings={snap.settings} design={design} updated={snap.updated}
        open={key => void action("inspect", { key })} />
    </div>
  ) : (
    <Button variant="ghost"
      key={d.key}
      className={"peek " + color(d, deviceLevels(d, snap.settings)[0])}
      onPress={() => void action("inspect", { key: d.key })}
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
                {[hover_percent ? statusBesideReading(d, deviceLevels(d, snap.settings), true)
                  : status(d, deviceLevels(d, snap.settings), true), age(d, "narrow")].filter(Boolean).join(" · ")}
              </span>
              {snap.settings.record && snap.settings.hover_runtime && <RuntimeEstimate d={d} />}
            </span>
          )}
        </span>
      </span>
      <MiniReading d={d} show={hover_percent} />
    </Button>
  ))
  const empty = (
    <div className="text-center text-sm text-muted p-4">
      {snap.polling ? t("正在扫描设备…") : t("未找到设备")}
    </div>
  )
  if (quick) return <QuickFrame box={quick} scale={snap.settings.quick_view?.scale ?? 100}
    title={title} rows={rows} heights={list.map(({design}) => design ? design.height + 8 : 62)} empty={empty} />
  return (
    <section className="panel">
      <header className="flex items-center gap-2 pl-4 pr-2" data-tauri-drag-region={hover_locked ? undefined : true}>
        {title}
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
      <div className="hover-list"
        key={!pinned ? list[0]?.d.key : undefined}>
        {rows.length ? rows : empty}
      </div>
      <footer>
        <Button variant="ghost" size="sm" onPress={() => void action("settings")}>
          <Settings2 size={15} />
          {t("设置")}
        </Button>
        <Button variant="ghost" size="sm" className="text-accent" onPress={() =>
          void (focused ? action("inspect", { key: focused }) : action("open"))}>
          {focused ? t("查看设备详情") : t("打开主界面")}
          <ChevronRight size={14} />
        </Button>
      </footer>
    </section>
  )
}
