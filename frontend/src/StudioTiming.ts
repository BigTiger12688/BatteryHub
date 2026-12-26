// Absolute instants survive a hidden window, computer sleep and clock corrections.
// Keep the clock UI aligned with local seconds, not with the time of mounting.
export const second = 1_000
export const minute = 60 * second
const hour = 60 * minute
const lastDeadline = 253402300799999 // same upper bound as saved card layouts
const two = (n: number) => String(n).padStart(2, "0")

export function remainingTime(deadline: number, now: number) {
  const s = Math.max(0, Math.ceil((deadline - now) / second))
  return [Math.floor(s / 3600), Math.floor(s / 60) % 60, s % 60].map(two).join(":")
}

function duration(started: number | undefined, deadline: number) {
  return started != null && started < deadline ? deadline - started : hour
}

export function sandRemaining(started: number | undefined, deadline: number, now: number) {
  return Math.min(1, Math.max(0, (deadline - now) / duration(started, deadline)))
}

export function restart(started: number | undefined, deadline: number, now: number) {
  const span = duration(started, deadline)
  const start = Math.floor(now / second) * second
  return { started: start, deadline: Math.min(start + span, lastDeadline) }
}

export function localDateTime(ms: number) {
  const d = new Date(ms)
  if (!Number.isFinite(d.getTime())) return ""
  return [String(d.getFullYear()).padStart(4, "0"), two(d.getMonth() + 1), two(d.getDate())].join("-")
    + "T" + [d.getHours(), d.getMinutes(), d.getSeconds()].map(two).join(":")
}

export function parseDeadline(value: string) {
  if (!/^\d{4}-\d\d-\d\dT\d\d:\d\d(:\d\d)?$/.test(value)) return
  const ms = Date.parse(value)
  // Reject impossible dates and local times skipped at the start of DST.
  if (ms >= 0 && ms <= lastDeadline && localDateTime(ms) === (value.length === 16 ? value + ":00" : value)) return ms
}

type Host = {
  now: () => number
  hidden: () => boolean
  schedule: (fn: () => void, delay: number) => number
  cancel: (id: number) => void
  listen: (fn: () => void) => () => void
}

// One timer per WebView. Only live clocks and unexpired deadlines request ticks.
// Unmounting the last card releases both the timer and visibility listeners.
export function createTicker(host: Host) {
  const listeners = new Map<() => void, { step: number; until: number }>()
  let stamp = host.now()
  let timer: number | undefined
  let scheduled = Infinity
  let unlisten: (() => void) | undefined

  function plan() {
    let next = Infinity
    if (!host.hidden()) {
      for (const { step, until } of listeners.values()) {
        if (until > stamp) next = Math.min(next, (Math.floor(stamp / step) + 1) * step, until)
      }
    }
    if (next === scheduled) return
    if (timer != null) host.cancel(timer)
    scheduled = next
    timer = Number.isFinite(next) ? host.schedule(tick, Math.max(1, next - host.now())) : undefined
  }

  function refresh() {
    stamp = host.now()
    plan()
    if (!host.hidden()) for (const notify of listeners.keys()) notify()
  }

  function tick() {
    timer = undefined
    scheduled = Infinity
    refresh()
  }

  return {
    read: () => stamp,
    subscribe(step: number, until: number, notify: () => void) {
      if (!listeners.size) unlisten = host.listen(refresh)
      listeners.set(notify, { step, until })
      if (scheduled === Infinity) stamp = host.now()
      plan()
      return () => {
        listeners.delete(notify)
        if (!listeners.size) unlisten?.()
        plan()
      }
    },
  }
}
