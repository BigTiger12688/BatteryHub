import type { Snapshot } from "./model"

// IPC always allocates a fresh tree. Keep unchanged devices and settings stable
// so an update to one tile does not make the rest of the dashboard render.
function same(a: unknown, b: unknown): boolean {
  if (a === b) return true
  if (!a || !b || typeof a !== "object" || typeof b !== "object") return false
  if (Array.isArray(a) !== Array.isArray(b)) return false
  const keys = Object.keys(a)
  return keys.length === Object.keys(b).length &&
    keys.every(k => Object.hasOwn(b, k) && same(Reflect.get(a, k), Reflect.get(b, k)))
}

export function shareSnapshot(old: Snapshot | undefined, next: Snapshot): Snapshot {
  if (!old || old.locale !== next.locale) return next
  const devices = next.devices.map((device, i) => same(device, old.devices[i]) ? old.devices[i] : device)
  if (devices.length === old.devices.length && devices.every((d, i) => d === old.devices[i])) {
    next.devices = old.devices
  } else {
    next.devices = devices
  }
  if (same(old.settings, next.settings)) next.settings = old.settings
  // "updated" is the monitor clock, not a value rendered by this UI.
  if (next.devices === old.devices && same(old, { ...next, updated: old.updated })) return old
  return next
}
