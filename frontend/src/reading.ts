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
  return !d.live && d.readingReason === "radioSilent"
}

export function iconReading(d: Device): string {
  if (waitingForSignal(d) && !d.holding) return t("等待无线信号")
  if (!d.connected) return t("未连接")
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

export function formatCellStatus(cell: Cell) {
  const unavailable = cellUnavailable(cell)
  if (unavailable) return t(unavailable)
  if (cell.full) return t("已充满")
  if (cell.inferred_full) return t("可能已充满")
  if (cell.charging || cell.level === "Charging") return t("充电中")
  return t("在线")
}

export function cellReading(cell: Cell, showValue = true) {
  if (!showValue) return formatCellStatus(cell)
  if (cellReporting(cell)) return formatReading(cell)
  if (cellUnavailable(cell) || cell.full || cell.inferred_full || cell.charging || cell.level === "Charging")
    return formatCellStatus(cell)
  return t("暂无读数")
}

export function cellSummary(cell: Cell) {
  const reading = cellReading(cell)
  const status = formatCellStatus(cell)
  return [reading, status !== reading && status, !cellUnavailable(cell) && cell.muted && t("已静音")]
    .filter(Boolean).join(" ")
}
