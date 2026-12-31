import type { Cell, Device } from "./model"
import { t } from "./i18n"

type Reading = { level?: string; percent: number; charging?: boolean; full?: boolean; reportedFull?: boolean; batteries?: Cell[] }

export function cellName(name: string, kind?: string) {
  if (kind !== "headset") return name
  return name === "Left" ? t("左耳") : name === "Right" ? t("右耳") : name === "Case" ? t("充电盒") : name
}

// Translations are applied at render time so language changes also update cached readings.
export function stateLabel(level?: string): string | undefined {
  switch (level) {
    case "Empty": return t("电量耗尽")
    case "Critical": return t("电量极低")
    case "Low": return t("电量低")
    case "Normal": return t("正常")
    case "Medium": return t("电量适中")
    case "High": return t("电量较高")
    case "Good": return t("电量充足")
    case "Full": return t("满格")
    case "Charging": return t("充电中")
  }
}

export function formatReading({ level, percent, charging, full, reportedFull, batteries }: Reading) {
  if (level === "Full") {
    // A receiver may report the top level before the separate charge status
    // changes. Prefer the native aggregate decision for multi-part devices;
    // individual cells and older snapshots still use their existing signals.
    const selected = batteries?.find((cell) =>
      cellReporting(cell) && cell.level === level && cell.percent === percent && cell.charging === charging,
    )
    if (reportedFull ?? full ?? selected?.full) return t("已充满")
  }
  if (level) return stateLabel(level) ?? level
  return percent >= 0 && percent <= 100 ? percent + "%" : t("暂无读数")
}

export function waitingForSignal(d: Device): boolean {
  // The receiver's raw reason survives the short confirmation window
  // and a subsequent sleep classification. Neither is a first connection.
  return !d.live && !d.asleep && !d.holding && d.readingReason === "radioSilent"
}

// Rendering only. Do not replace the snapshot used by diagnostics, history
// or notifications. A cached percentage alone cannot authorize this view.
export function presentation(d: Device): Device {
  const frame = d.retainedDisplay
  if (!frame || d.live || d.asleep || !d.connected || d.holding ||
      d.readingState !== "lastKnown" || d.readingReason !== "deferred" ||
      d.cachedAt == null || d.cachedAt <= 0 || d.percent < 0 || d.percent > 100 ||
      frame.percent !== d.percent || frame.level !== d.level) return d
  return { ...d, ...frame, retainedDisplay: undefined, live: true,
    lastReadingAt: d.lastReadingAt ?? d.cachedAt, cachedAt: undefined }
}

export function iconReading(device: Device): string {
  const d = presentation(device)
  if (waitingForSignal(d)) return t("等待设备连接")
  if (!d.connected) return t("未连接")
  if (!d.live && !d.holding && !d.asleep && d.readingReason === "deferred") {
    return d.cachedAt != null && d.percent >= 0 && d.percent <= 100
      ? t("上次电量") + " " + formatReading(d) : t("等待读数")
  }
  if (!d.live && !d.holding) return d.asleep ? t("休眠") : t("暂无读数")
  return (d.holding && !d.level ? "≈" : "") + formatReading(d)
}

export function lowReading({ level, percent }: Reading, threshold: number) {
  if (threshold <= 0 || percent < 0) return false
  if (stateLabel(level)) return level === "Empty" || level === "Critical" || level === "Low"
  return percent <= threshold
}

// Match Component::reporting in Rust. A receiver may retain the last
// percentage and charge flags while reporting an unavailable component.
export function cellUnavailable(cell: Pick<Cell, "online" | "status">) {
  if (cell.status === "sleeping") return "休眠"
  if (!cell.online || cell.status === "offline") return "离线"
  if (cell.status === "error") return "设备异常"
  if (cell.status === "unknown") return "未知"
}

export function cellReporting(cell: Pick<Cell, "online" | "status" | "percent">) {
  return !cellUnavailable(cell) && Number.isInteger(cell.percent) && cell.percent >= 0 && cell.percent <= 100
}

function chargeStatus(reading: Reading & Partial<Cell>) {
  if (reading.full || reading.reportedFull) return t("已充满")
  if (reading.inferred_full) return t("可能已充满")
  if (reading.charging || reading.level === "Charging") return t("充电中")
}

export function formatCellStatus(cell: Cell) {
  const unavailable = cellUnavailable(cell)
  return unavailable ? t(unavailable) : chargeStatus(cell) ?? t("在线")
}

export function cellReading(cell: Cell, showValue = true) {
  if (!showValue) return formatCellStatus(cell)
  if (cellReporting(cell)) return formatReading(cell)
  if (cellUnavailable(cell) || cell.full || cell.inferred_full || cell.charging || cell.level === "Charging")
    return formatCellStatus(cell)
  return t("暂无读数")
}

type TrialField = {
  charge?: { offset: number | string; mask: number | string } | boolean
  status?: { states: { label: string }[] }
}

// A false charging flag is also the decoder's default for a percentage-only
// profile. Only a configured charge bit or an explicit normal/charging pair
// makes the negative observation meaningful.
export function trialChargeLabel(reading: Reading & Partial<Cell>, field?: TrialField) {
  const { online = true, status, percent, charging } = reading
  if (!cellReporting({ online, status, percent })) return
  const label = chargeStatus(reading)
  if (label || charging !== false) return label
  if (field?.charge && (!status || status === "normal")) return t("未充电")
  const states = field?.status?.states
  if (status === "normal" && states?.some(s => s.label === "normal") && states.some(s => s.label === "charging"))
    return t("未充电")
}

export function cellSummary(cell: Cell, field?: TrialField, compact = false) {
  const reading = cellReading(cell)
  const charge = trialChargeLabel(cell, field)
  const status = charge ?? formatCellStatus(cell)
  const showStatus = !compact || charge || (cell.status && cell.status !== "normal")
  return [reading, showStatus && status !== reading && status, !cellUnavailable(cell) && cell.muted && t("已静音")]
    .filter(Boolean).join(compact ? " · " : " ")
}
