import type { Device } from "./model"

// Also used by the native tray renderer and popup bounds in battery_rules.rs.
export const batteryStates = ["charging", "full", "low", "medium", "high", "sleep", "offline", "unknown"] as const
export type State = typeof batteryStates[number]
export type Band = { kind: "range"; min: number; max: number }
export type Condition = Band | { kind: State }
export type Rule<T> = { condition: Condition; design: T; image?: string | null }
type Reading = Pick<Device, "level" | "connected" | "asleep" | "holding" | "live" | "percent" |
  "charging" | "hardwareLow" | "full" | "reportedFull">

function status(d: Reading): State | undefined {
  if (!d.connected) return "offline"
  if (d.asleep && !d.holding) return "sleep"
  if (!d.live && !d.holding) return "unknown"
  if ((d.reportedFull ?? d.full) || d.level === "Full") return "full"
  if (d.charging || d.level === "Charging") return "charging"
  if (d.hardwareLow) return "low"
  switch (d.level || "") {
    case "Empty": case "Critical": case "Low": return "low"
    case "Medium": case "Normal": return "medium"
    case "High": case "Good": return "high"
    case "": return
    default: return "unknown"
  }
}

export function activeRule<T>(rules: Rule<T>[] | undefined, d: Reading) {
  if (!rules?.length) return
  const state = status(d)
  const match = state && rules.find(r => r.condition.kind === state)
  if (match) return match
  if (d.level || !d.connected || !(d.live || d.holding) || !Number.isInteger(d.percent)) return
  return rules.find(({ condition: c }) => c.kind === "range" && d.percent >= c.min && d.percent <= c.max)
}

export function accepts(rules: Rule<unknown>[], c: Condition, except = -1) {
  if (c.kind !== "range") return batteryStates.includes(c.kind) &&
    rules.every((r, i) => i === except || r.condition.kind !== c.kind)
  return Number.isInteger(c.min) && Number.isInteger(c.max) && c.min >= 0 && c.max <= 100 &&
    c.max >= c.min && rules.every(({ condition: r }, i) =>
      i === except || r.kind !== "range" || r.min > c.max || r.max < c.min)
}

export function nextBand(rules: Rule<unknown>[]): Band | undefined {
  const bands = rules.map(r => r.condition).filter(c => c.kind === "range").sort((a, b) => a.min - b.min)
  let min = 0
  for (const band of bands) {
    if (band.min > min) break
    min = band.max + 1
  }
  if (min > 100) return
  const gap = bands.find(b => b.min > min)?.min ?? 101
  return { kind: "range", min, max: Math.min(gap - 1, min <= 10 ? 10 : min <= 30 ? 30 : 100) }
}

// Editing the base or copying it to a new rule must never nest other rules.
export function baseOnly<T extends { rules?: Rule<T>[] }>(design: T): T {
  if (!design.rules) return design
  const base = { ...design }
  delete base.rules
  return base
}

export function withRules<T extends { rules?: Rule<T>[] }>(design: T, rules: Rule<T>[] | undefined): T {
  return rules?.length ? { ...design, rules } : baseOnly(design)
}

export function editVariant<T extends { rules?: Rule<T>[] }>(
  root: T, index: number, next: T, image?: string | null,
) {
  if (!root.rules?.[index]) return withRules(next, root.rules)
  return withRules(root, root.rules.map((r, i) => i !== index ? r : {
    condition: r.condition, design: baseOnly(next), ...(image ? { image } : {}),
  }))
}

// Only the studio's example changes. In particular, never combine a simulated
// percentage with real battery cells or a runtime estimate for another level.
export function example(d: Device, condition: Condition, percent?: number): Device {
  const { kind } = condition
  const asleep = kind === "sleep"
  const connected = kind !== "offline"
  const live = connected && !asleep && kind !== "unknown"
  const full = kind === "full"
  const level = kind === "low" ? "Low" : kind === "medium" ? "Medium" : kind === "high" ? "High" : ""
  const pct = kind === "range" ? Math.max(condition.min, Math.min(condition.max,
    percent ?? (d.live && !d.level && d.percent >= condition.min && d.percent <= condition.max
      ? d.percent : Math.round((condition.min + condition.max) / 2)))) : full ? 100 : 56
  return {
    ...d, holding: false, hardwareLow: false, pendingReading: false, charging: kind === "charging",
    inferredFull: false, reportedFull: full, full, asleep, connected, live, percent: live ? pct : -1, level,
    forecast: undefined, batteries: undefined, cachedAt: undefined, millivolts: 0,
  }
}
