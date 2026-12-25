// Only poll while visible, with at most one request in flight. Long-running
// actions (capture, saving, updates) deliberately do not use this scheduler.
export function pollVisible(refresh: () => Promise<void>, delay: number) {
  let timer: number | undefined
  let active = true
  let running = false
  async function update() {
    window.clearTimeout(timer)
    if (!active || running || document.hidden) return
    running = true
    try {
      await refresh()
    } finally {
      running = false
      if (active && !document.hidden) timer = window.setTimeout(update, delay)
    }
  }
  document.addEventListener("visibilitychange", update)
  void update()
  return () => {
    active = false
    window.clearTimeout(timer)
    document.removeEventListener("visibilitychange", update)
  }
}
