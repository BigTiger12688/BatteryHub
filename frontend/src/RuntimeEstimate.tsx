import { Clock3 } from "lucide-react"
import { t, dateLocale } from "./i18n"
import type { Device, Forecast } from "./model"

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

export function RuntimeEstimate({ d, part }: { d: Device; part?: string }) {
  const f = d.forecast
  if (!d.live || d.holding || !f || f.toFull === 0) return null
  const value = runtimeValue(f)
  if (!value) return null
  const text = (f.toFull != null ? t("约 %s 充满") : t("约剩 %s")).replace("%s", value)
  return (
    <span className="runtime-estimate" title={[part, text].filter(Boolean).join(" · ")}>
      <Clock3 size={13} aria-hidden />
      {part && <bdi>{part}</bdi>}
      <span>{text}</span>
    </span>
  )
}
