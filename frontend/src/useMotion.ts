import { createContext, useContext, useLayoutEffect, useRef, useState, useSyncExternalStore, type RefObject } from "react"
import type { Device } from "./model"
import { chargeFrame, currentCharge, motionMode, type MotionMode, type MotionPreference } from "./motionPolicy"
import "./motion.css"

const reduced = globalThis.matchMedia?.("(prefers-reduced-motion: reduce)")
const prefersLess = () => reduced?.matches ?? true
function subscribe(fn: () => void) {
  reduced?.addEventListener("change", fn)
  return () => reduced?.removeEventListener("change", fn)
}

export const MotionContext = createContext<MotionMode>("off")

const plotEntry = {
  initial: { opacity: .65 }, animate: { opacity: 1 },
  transition: { duration: .16, ease: "easeOut" },
} as const

export function usePlotEntry() {
  const mode = useContext(MotionContext)
  return mode === "full" && !prefersLess() && !document.hidden ? plotEntry : undefined
}

export function useAppMotion(preference?: MotionPreference, game = false) {
  const system = useSyncExternalStore(subscribe, prefersLess)
  const mode = motionMode(preference, system, game)
  useLayoutEffect(() => {
    const root = document.documentElement
    root.dataset.motion = mode
    root.toggleAttribute("data-gaming", game)
    const visibility = () => root.toggleAttribute("data-hidden", document.hidden)
    visibility()
    document.addEventListener("visibilitychange", visibility)
    return () => document.removeEventListener("visibilitychange", visibility)
  }, [mode, game])
  return mode
}

// Interpolate only the artwork. Thresholds, status text, condition selection
// and accessibility labels use the actual sample throughout the transition.
export function useCharge(d: Device, enabled = true) {
  const mode = useContext(MotionContext)
  const pct = enabled && mode === "full" ? currentCharge(d) : undefined
  const last = useRef({ key: d.key, value: pct })
  const [frame, setFrame] = useState<number>()
  useLayoutEffect(() => {
    const prev = last.current
    last.current = { key: d.key, value: pct }
    const from = prev.value
    if (prev.key !== d.key || from == null || pct == null || from === pct || document.hidden) {
      setFrame(undefined)
      return
    }
    const pixel = !!document.documentElement.dataset.pixel
    let id = 0
    const start = performance.now()
    function stop() {
      cancelAnimationFrame(id)
      document.removeEventListener("visibilitychange", finish)
    }
    function finish() {
      stop()
      last.current.value = pct
      setFrame(undefined)
    }
    const tick = (at: number) => {
      const v = chargeFrame(from, pct, at - start, pixel)
      if (v === pct) return finish()
      last.current.value = v
      setFrame(v)
      id = requestAnimationFrame(tick)
    }
    document.addEventListener("visibilitychange", finish)
    tick(start)
    return stop
  }, [d.key, pct])
  return pct != null && frame != null ? frame : d.percent
}

function eventState(d: Device, low: boolean) {
  if (!d.connected) return "offline"
  if (d.asleep && !d.holding) return "sleep"
  if (!d.live || d.holding || d.pendingReading || d.cachedAt != null) return "waiting"
  if (d.reportedFull ?? d.full) return "full"
  if (d.charging) return "charging"
  return low ? "low" : "ready"
}

// Keep one-shot effects local to the device. Updating another device, polling
// at the same level or switching a preview target must not replay an event.
export function useDeviceEffects(ref: RefObject<HTMLElement | null>, d: Device, low: boolean, enabled = true) {
  const mode = useContext(MotionContext)
  const state = eventState(d, low)
  const pct = currentCharge(d)
  const last = useRef({ state, key: d.key, pct, mode, enabled })
  useLayoutEffect(() => {
    const previous = last.current
    last.current = { state, key: d.key, pct, mode, enabled }
    const el = ref.current
    if (!el || !enabled || !previous.enabled || previous.key !== d.key ||
      mode !== "full" || previous.mode !== mode || document.hidden) return
    const delta = pct != null && previous.pct != null ? pct - previous.pct : 0
    const change = previous.state !== state
    if (!change && !delta) return
    const rect = el.getBoundingClientRect()
    if (!rect.width || rect.top > innerHeight || rect.bottom < 0) return
    const animations: Animation[] = []
    const stepped = !!document.documentElement.dataset.pixel
    const play = (target: Element | null, frames: Keyframe[], duration: number) => {
      if (!target) return
      animations.push(target.animate(frames, {
        duration, easing: stepped ? "steps(6,end)" : "cubic-bezier(.25,.74,.3,1)",
      }))
    }
    const badge = delta ? el.querySelector<HTMLElement>(".charge-delta") : null
    if (delta) {
      if (badge) {
        badge.textContent = (delta > 0 ? "+" : "−") + Math.abs(delta) + "%"
        badge.dataset.direction = delta > 0 ? "up" : "down"
        play(badge, [
          { opacity: 0, transform: "translateY(" + (delta > 0 ? 4 : -4) + "px)" },
          { opacity: 1, transform: "translateY(0)", offset: .18 },
          { opacity: 1, transform: "translateY(0)", offset: .82 },
          { opacity: 0, transform: "translateY(-3px)" },
        ], 1700)
      }
      for (const reading of el.querySelectorAll(".runtime-reading strong, .gauge > span, [data-kind=reading] > span")) {
        play(reading, [
          { opacity: .55, transform: "translateY(" + (delta > 0 ? 5 : -5) + "px)" },
          { opacity: 1, transform: "none" },
        ], 310)
      }
    }
    if (change && state !== "waiting") {
      const reconnected = previous.state === "offline" || previous.state === "sleep"
      const symbol = el.querySelector(".device-symbol, [data-kind=icon] > svg")
      if (state === "low") {
        play(symbol, [{ opacity: .58 }, { opacity: 1 }, { opacity: .68 }, { opacity: 1 }], 900)
      } else if (reconnected || state === "charging" || state === "full") {
        play(symbol, [
          { transform: "scale(.87)", opacity: .68 }, { transform: "scale(1.07)", opacity: 1 }, { transform: "none" },
        ], 420)
      }
      play(el.querySelector(".state, [data-kind=status]"), [{ opacity: .4 }, { opacity: 1 }], 380)
    }
    if (!animations.length) return
    let done = false
    const cancel = () => {
      if (done) return
      done = true
      if (badge) {
        badge.textContent = ""
        delete badge.dataset.direction
      }
      for (const a of animations) a.cancel()
      document.removeEventListener("visibilitychange", cancel)
    }
    document.addEventListener("visibilitychange", cancel)
    void Promise.allSettled(animations.map(a => a.finished)).then(cancel)
    return cancel
  }, [ref, d.key, state, pct, mode, enabled])
}
