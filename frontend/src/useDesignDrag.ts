import { useEffect, useEffectEvent, useRef, type KeyboardEvent, type PointerEvent, type RefObject } from "react"

// The capture target may be a palette item, a corner or the selected layer.
// Never let another pointer's cancellation end the active gesture.
export function useDesignDrag<T>(reset: () => void) {
  const drag = useRef<(T & { id: number; handle: Element }) | null>(null)
  function begin(event: PointerEvent, gesture: T) {
    if (event.button || !event.isPrimary || drag.current) return false
    event.preventDefault()
    event.stopPropagation()
    const handle = event.currentTarget
    handle.setPointerCapture(event.pointerId)
    drag.current = { ...gesture, id: event.pointerId, handle }
    return true
  }
  function cancel(event?: PointerEvent) {
    const active = drag.current
    if (!active || (event && event.pointerId !== active.id)) return
    drag.current = null
    if (active.handle.hasPointerCapture(active.id)) active.handle.releasePointerCapture(active.id)
    reset()
  }
  const interrupt = useEffectEvent(() => cancel())
  useEffect(() => {
    function hidden() {
      if (document.hidden) interrupt()
    }
    window.addEventListener("blur", interrupt)
    document.addEventListener("visibilitychange", hidden)
    return () => {
      window.removeEventListener("blur", interrupt)
      document.removeEventListener("visibilitychange", hidden)
    }
  }, [])
  return { drag, begin, cancel }
}

// Numeric fields may commit or clamp on blur. Use the button from the next
// render so keyboard saves include the final digit and respect validation.
export function saveShortcut(e: KeyboardEvent, button: RefObject<HTMLButtonElement | null>, blocked: boolean) {
  if (!(e.ctrlKey || e.metaKey) || e.key.toLowerCase() !== "s") return false
  e.preventDefault()
  e.stopPropagation()
  if (!blocked && !e.repeat) {
    if (e.target instanceof HTMLInputElement && e.target.type === "number") e.target.blur()
    requestAnimationFrame(() => {
      const target = button.current
      if (target && !target.matches(":disabled, [aria-disabled=true]")) target.click()
    })
  }
  return true
}
