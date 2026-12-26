import { useEffect, useRef, useState } from "react"

// WebView2 can send a stream of intermediate palette colors while the native
// picker is open. Keep the preview fluid and flush to the original channel.
export function useSwatch(committed: string, setColor: (value: string) => void) {
  const [swatch, setSwatch] = useState<string>()
  const pending = useRef<{ timer: number; save: () => void } | undefined>(undefined)
  function flush() {
    const job = pending.current
    if (!job) return
    pending.current = undefined
    clearTimeout(job.timer)
    setSwatch(undefined)
    job.save()
  }
  useEffect(() => () => flush(), [])
  function paint(next: string, now = false) {
    clearTimeout(pending.current?.timer)
    setSwatch(next)
    pending.current = { timer: window.setTimeout(flush, 200), save: () => setColor(next) }
    if (now) flush()
  }
  return [swatch ?? committed, paint, flush] as const
}

// The command returns before the next monitor snapshot. Keep choices made in
// that gap visible to the designer, even when several writes are coalesced.
// Scalar preferences and explicitly opted-in lists of device IDs only.
// Saved canvases have separate reconciliation rules.
type Choice<T> = { key: keyof T; value: T[keyof T] | undefined; source: Partial<T> }

export function usePendingAppearance<T extends object>(current: T, includeIds = false) {
  const [writes, setWrites] = useState<Choice<T>[]>([])
  useEffect(() => {
    setWrites(previous => {
      if (!previous.length) return previous
      // A snapshot may skip intermediate colors. Acknowledge every write
      // up to the newest matching choice, independently for each field.
      const matched = new Map<keyof T, number>()
      previous.forEach(({key,value}, index) => {
        const latest = current[key]
        if ((latest ?? null) === (value ?? null) ||
            (includeIds && Array.isArray(latest) && Array.isArray(value) &&
              latest.length === value.length && latest.every((v,i) => v === value[i]))) matched.set(key, index)
      })
      return matched.size ? previous.filter(({key}, i) => i > (matched.get(key) ?? -1)) : previous
    })
  }, [current, includeIds])

  function stage(source: Partial<T>) {
    const keys = (Object.keys(source) as Array<keyof T>).filter(key =>
      source[key] == null || typeof source[key] !== "object" || (includeIds && Array.isArray(source[key])))
    if (!keys.length) return () => {}
    setWrites(previous => {
      const next = keys.filter(key => (current[key] ?? null) !== (source[key] ?? null)
        || previous.some(write => write.key === key))
      return next.length ? [...previous, ...next.map(key => ({key, value: source[key], source}))] : previous
    })
    return () => setWrites(previous => previous.filter(write => write.source !== source))
  }

  const view = writes.length ? { ...current } : current
  for (const { key, value } of writes) view[key] = value as T[keyof T]
  return [view, stage] as const
}
