import { useEffect, useEffectEvent, useRef, type KeyboardEvent, type PointerEvent, type RefObject } from "react"

// Capture on a stable surface. A resize handle or an overlap grip can
// disappear mid-drag, sending lostpointercapture to document instead.
export function useDesignDrag<T>(reset: () => void) {
  const drag = useRef<(T & { id: number; handle: Element }) | null>(null)
  const frame = useRef(0)
  const redraw = useRef<() => void>(undefined)
  function begin(event: PointerEvent, gesture: T, handle: Element = event.currentTarget) {
    if (event.button || !event.isPrimary || drag.current) return false
    event.preventDefault()
    event.stopPropagation()
    handle.setPointerCapture(event.pointerId)
    drag.current = { ...gesture, id: event.pointerId, handle }
    return true
  }
  // Wheel scrolling and edge panning can both move the surface under a
  // stationary pointer. Replay its last position on the next scroll event.
  function followScroll(refresh: () => void, pan?: () => void) {
    cancelAnimationFrame(frame.current)
    redraw.current = refresh
    if (pan) frame.current = requestAnimationFrame(pan)
  }
  function cancel(event?: PointerEvent) {
    const active = drag.current
    if (!active || (event && event.pointerId !== active.id)) return
    drag.current = null
    cancelAnimationFrame(frame.current)
    redraw.current = undefined
    if (active.handle.hasPointerCapture(active.id)) active.handle.releasePointerCapture(active.id)
    reset()
  }
  const interrupt = useEffectEvent(() => cancel())
  useEffect(() => {
    function scroll(event: Event) {
      const surface = drag.current?.handle
      if (surface && event.target instanceof Node && event.target.contains(surface)) redraw.current?.()
    }
    function hidden() {
      if (document.hidden) interrupt()
    }
    window.addEventListener("blur", interrupt)
    document.addEventListener("scroll", scroll, true)
    document.addEventListener("visibilitychange", hidden)
    return () => {
      cancelAnimationFrame(frame.current)
      document.removeEventListener("scroll", scroll, true)
      window.removeEventListener("blur", interrupt)
      document.removeEventListener("visibilitychange", hidden)
    }
  }, [])
  return { drag, begin, cancel, followScroll }
}

export function edgeStep(point: number, start: number, end: number) {
  const distance = Math.min(0, point - start - 28) + Math.max(0, point - end + 28)
  return Math.round(Math.min(15, Math.max(-15, distance / 2)))
}

export function revealLayer(stage: RefObject<HTMLElement | null>) {
  // Selection/geometry is rendered on the next React commit. Only follow
  // explicit list/keyboard actions, never re-center a pointer drag.
  requestAnimationFrame(() => {
    const art = stage.current
    const layer = art?.querySelector('[data-layer-kind][aria-pressed="true"]')
    if (!art || !layer) return
    art.focus({ preventScroll: true })
    layer.scrollIntoView({ behavior: "instant", block: "nearest", inline: "nearest" })
  })
}

// Numeric fields may commit or clamp on blur. Use the button from the next
// render so keyboard saves include the final digit and respect validation.
export function saveShortcut(e: KeyboardEvent, button: RefObject<HTMLButtonElement | null>, blocked: boolean) {
  if (!(e.ctrlKey || e.metaKey) || e.key.toLowerCase() !== "s") return false
  e.preventDefault()
  e.stopPropagation()
  if (!blocked && !e.repeat) {
    if (e.target instanceof HTMLInputElement && (e.target.type === "number" || e.target.closest(".studio-fonts"))) e.target.blur()
    requestAnimationFrame(() => {
      const target = button.current
      if (target && !target.matches(":disabled, [aria-disabled=true]")) target.click()
    })
  }
  return true
}
