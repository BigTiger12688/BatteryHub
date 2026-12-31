import { Clock3 } from "lucide-react"
import { motion } from "motion/react"
import { t, dateLocale } from "./i18n"
import type { Device, Forecast } from "./model"
import { usePlotEntry } from "./useMotion"

// Round only at the display boundary. The number of digits reflects the
// observation window, never a ticking stopwatch between device reports.
export function runtimeDuration(hours: number) {
  const [unit, amount] = hours >= 48 ? ["day", Math.round(hours / 24)] as const
    : hours >= 0.96 ? ["hour", hours < 10 ? Math.round(hours * 2) / 2 : Math.round(hours)] as const
    : ["minute", Math.max(5, Math.round(hours * 12) * 5)] as const
  return (hours < 5 / 60 ? "<" : "") + new Intl.NumberFormat(dateLocale(), {
    style: "unit", unit, unitDisplay: "short", maximumFractionDigits: 1,
  }).format(amount)
}

// A reading can be pending even when there is ample history.
export function pendingEstimate(state?: NonNullable<Forecast["guidance"]>["state"]) {
  switch (state) {
    case "fullSignal": return t("等待充满确认")
    case "gap": return t("等待读数")
    case "backtest": case "changed": case "inconsistent": case "curve": case "chargeRate":
      return t("重新评估中")
    default: return t("样本不足")
  }
}

export function runtimeValue(f?: Forecast) {
  if (f?.toFull != null) return f.toFull === 0 ? t("已充满") : runtimeDuration(f.toFull / 60)
  if (f?.hours == null) return ""
  if (f.lowHours != null && f.highHours != null) {
    const low = runtimeDuration(f.lowHours)
    const high = runtimeDuration(f.highHours)
    if (low !== high) return low + "–" + high
  }
  return runtimeDuration(f.hours)
}

function nextCharge(f: Forecast) {
  const next = f.learning?.next
  if (!next || f.learning?.partOnly || f.charging || f.toFull != null) return ""
  const [low, high] = next.map(runtimeDuration)
  return low === high ? low : low + "–" + high
}

// Always keep the destination visible. A milestone is neither a shutdown
// deadline nor the user's usual recharge point.
export function recentRuntime(f?: Forecast) {
  const m = f?.recent?.estimate
  if (!m || !f || f.charging || f.toFull != null || f.hours != null || f.reason !== "samples") return
  const target = new Intl.NumberFormat(dateLocale(), { style: "percent" }).format(m.target / 100)
  const rtl = ["ar", "fa", "he"].includes(dateLocale())
  const label = t("预计降至 %s").replace("%s", rtl ? "\u2066" + target + "\u2069" : target)
  const low = runtimeDuration(m.lowHours)
  const high = runtimeDuration(m.highHours)
  const value = low === high ? low : rtl ? "\u2067" + low + "–" + high + "\u2069" : low + "–" + high
  return { label, value, text: label + " · " + value }
}

// Current-session ETA and the historical full-charge benchmark are
// independent. Never substitute one for the other when a session restarts.
export function runtimeMetrics(f: Forecast, component?: string) {
  const part = component ? " · " + component : ""
  const current = runtimeValue(f)
  const recent = recentRuntime(f)
  const missing = f.reason === "externalPower" ? t("已接通电源") : f.reason === "unknownPower" ? t("电源状态未知")
    : f.guidance && f.guidance.state !== "cycles" ? pendingEstimate(f.guidance.state)
    : f.reason === "samples" && !f.charging && f.observedHours > 0 ? t("学习中") + " · " + t("样本不足")
    : ["samples", "gap", "changed"].includes(f.reason) ? t("样本不足") : "—"
  const low = f.fullLowHours == null ? "" : runtimeDuration(f.fullLowHours)
  const high = f.fullHighHours == null ? "" : runtimeDuration(f.fullHighHours)
  const full = f.fullHours == null ? (f.guidance ? pendingEstimate(f.guidance.cycleState) : "—")
    : low && high && low !== high ? low + "–" + high : runtimeDuration(f.fullHours)
  const endpoint = f.endpoint > 0 ? " · " + f.endpoint + "%" : ""
  const projection = f.trend?.projection
  const drain = projection && !f.charging && f.toFull == null
    ? [[t("预计耗电") + " · " + runtimeDuration(24 * projection[0]) + part, projection[1] + "–" + projection[2] + "%"]] : []
  const habit = f.learning && !f.learning.partOnly && f.toFull == null && !f.charging
    ? [[t("预计下次充电") + part, nextCharge(f) || t("样本不足")]] : []
  return [
    ...(recent ? [[recent.label + part, recent.value]] : []),
    ...drain,
    ...habit,
    [(f.charging || f.toFull != null ? t("预计充满") : t("预计剩余") + endpoint) + part, current || missing],
    [(f.endpoint > 0 ? t("满电至断开") : t("预计满电续航")) + endpoint + part, full],
  ]
}

export function RuntimeEstimate({ d, part }: { d: Device; part?: string }) {
  const entry = usePlotEntry()
  const f = d.forecast
  if (!d.live || d.holding || d.pendingReading || d.cachedAt != null || !f || f.toFull === 0) return null
  const value = runtimeValue(f)
  const next = nextCharge(f)
  const recent = recentRuntime(f)
  if (!value && !next && !recent) return null
  const text = recent ? recent.text : next ? t("约 %s 后充电").replace("%s", next)
    : f.endpoint > 0 && f.toFull == null ? "→ " + f.endpoint + "% · " + value
    : (f.toFull != null ? t("约 %s 充满") : t("约剩 %s")).replace("%s", value)
  return (
    <motion.span {...entry} key={text} className="runtime-estimate" title={[part, text].filter(Boolean).join(" · ")}>
      <Clock3 size={13} aria-hidden />
      {part && <bdi>{part}</bdi>}
      <span>{text}</span>
    </motion.span>
  )
}
