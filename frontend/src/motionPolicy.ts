import type { Device } from "./model"

export type MotionPreference = "auto" | "full" | "reduced" | "off"
export type MotionMode = Exclude<MotionPreference, "auto">

export function motionMode(preference: MotionPreference | undefined, reduce: boolean, game: boolean): MotionMode {
  if (preference === "off") return "off"
  if (game || preference === "reduced" || (preference !== "full" && reduce)) return "reduced"
  return "full"
}

type Reading = Pick<Device, "connected" | "live" | "level" | "holding" | "cachedAt" | "pendingReading" | "asleep" | "percent">

export function currentCharge(d: Reading) {
  if (d.connected && d.live && !d.asleep && !d.holding && d.cachedAt == null && !d.pendingReading &&
      !d.level && Number.isInteger(d.percent) && d.percent >= 0 && d.percent <= 100) return d.percent
}

export function chargeDuration(from: number, to: number) {
  return Math.min(540, 275 + Math.abs(from - to) * 9)
}
export function chargeFrame(from: number, to: number, elapsed: number, pixel: boolean) {
  const duration = chargeDuration(from, to)
  const t = Math.max(0, Math.min(1, elapsed / duration))
  if (t === 1) return to
  const step = pixel ? Math.floor(t * 8) / 8 : t
  return from + (to - from) * (step * step * (3 - 2 * step))
}
