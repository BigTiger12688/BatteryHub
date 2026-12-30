import { useSyncExternalStore } from "react"

// WebView2 can move to a differently scaled monitor without a CSS resize.
// Watch one resolution query for the whole window, re-arming it only when
// the scale changes. The native scale event covers moves missed by Chromium.
const subscribers = new Set<() => void>()
const pixelRatio = () => window.devicePixelRatio || 1
let ratio = 0
let media: MediaQueryList | undefined
let frame: number | undefined
let settle: number | undefined

function measure() {
  const next = pixelRatio()
  if (!subscribers.size || next === ratio) return
  ratio = next
  media?.removeEventListener("change", measure)
  media = window.matchMedia("(resolution: " + ratio + "dppx)")
  media.addEventListener("change", measure)
  subscribers.forEach(notify => notify())
}

export function onNativeScaleChange() {
  if (!subscribers.size) return
  // The OS may notify Tauri just before WebView2 updates its backing scale.
  if (frame === undefined) frame = requestAnimationFrame(() => {
    frame = undefined
    measure()
  })
  window.clearTimeout(settle)
  settle = window.setTimeout(measure, 180)
}

export function observePixelRatio(notify: () => void) {
  if (!subscribers.size) {
    window.addEventListener("resize", measure)
    window.addEventListener("focus", measure)
    document.addEventListener("visibilitychange", measure)
  }
  subscribers.add(notify)
  measure()
  return () => {
    subscribers.delete(notify)
    if (subscribers.size) return
    window.removeEventListener("resize", measure)
    window.removeEventListener("focus", measure)
    document.removeEventListener("visibilitychange", measure)
    media?.removeEventListener("change", measure)
    media = undefined
    if (frame !== undefined) cancelAnimationFrame(frame)
    frame = undefined
    window.clearTimeout(settle)
    ratio = 0
  }
}

// The shell and WebView can have different DPIs. Only physical tray
// previews need new pixels when Explorer changes independently.
const trayListeners = new Set<() => void>()
let trayVersion = 0
export function onTrayRasterChange() {
  trayVersion++
  trayListeners.forEach(notify => notify())
}
function observeTray(notify: () => void) {
  trayListeners.add(notify)
  return () => { trayListeners.delete(notify) }
}
export function useTrayVersion(active = true) {
  return useSyncExternalStore(active ? observeTray : ignore, active ? () => trayVersion : fixed)
}

const fixed = () => 1
const ignore = () => () => {}
export function usePixelRatio(track = true) {
  return useSyncExternalStore(track ? observePixelRatio : ignore, track ? pixelRatio : fixed)
}
