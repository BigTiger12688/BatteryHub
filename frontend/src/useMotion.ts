import { createContext, useContext, useLayoutEffect, useRef, useState, useSyncExternalStore, type RefObject } from "react"
import { animate, animateMini, inView } from "motion/react"
import type { Device } from "./model"
import { chargeDuration, chargeFrame, currentCharge, motionMode, type MotionMode, type MotionPreference } from "./motionPolicy"
import { effect, installMotion } from "./interfaceMotion"
import { installWindowEffects } from "./windowEffects"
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
  return mode === "full" ? plotEntry : undefined
}

function watchVisibility(fn: () => void) {
  document.addEventListener("visibilitychange", fn)
  return () => document.removeEventListener("visibilitychange", fn)
}
const hiddenWindow = () => document.hidden

export function useAppMotion(preference?: MotionPreference, game = false, prepared = true) {
  const system = useSyncExternalStore(subscribe, prefersLess)
  const hidden = useSyncExternalStore(watchVisibility, hiddenWindow)
  const mode = hidden ? "off" : motionMode(preference, system, game)
  useLayoutEffect(() => {
    const root = document.documentElement
    root.dataset.motion = mode
    root.toggleAttribute("data-gaming", game)
    root.toggleAttribute("data-hidden", hidden)
  }, [mode, game, hidden])
  useLayoutEffect(() => installMotion(mode), [mode])
  const effects = useRef<ReturnType<typeof installWindowEffects>>(undefined)
  useLayoutEffect(() => {
    effects.current = installWindowEffects()
    return () => effects.current?.dispose()
  }, [])
  useLayoutEffect(() => {
    effects.current?.commit(prepared && !hidden)
  }, [prepared, hidden, mode])
  return mode
}

// Interpolate only the artwork. Thresholds, status text, condition selection
// and accessibility labels use the actual sample throughout the transition.
function visible(ref: RefObject<HTMLElement | null>) {
  const rect = ref.current?.getBoundingClientRect()
  return !!rect && rect.width > 0 && rect.height > 0 && rect.top < innerHeight && rect.bottom > 0 &&
    rect.left < innerWidth && rect.right > 0
}

export function useCharge(d: Device, enabled = true, host?: RefObject<HTMLElement | null>) {
  const mode = useContext(MotionContext)
  const pct = enabled && mode === "full" ? currentCharge(d) : undefined
  const last = useRef({ key: d.key, value: pct })
  const [frame, setFrame] = useState<number>()
  useLayoutEffect(() => {
    const prev = last.current
    last.current = { key: d.key, value: pct }
    const from = prev.value
    if (prev.key !== d.key || from == null || pct == null || from === pct || document.hidden || (host && !visible(host))) {
      setFrame(undefined)
      return
    }
    const pixel = !!document.documentElement.dataset.pixel
    const duration = chargeDuration(from, pct)
    setFrame(from)
    const transition = animate(0, duration, {
      duration: duration / 1000, ease: "linear",
      onUpdate: ms => {
        const v = chargeFrame(from, pct, ms, pixel)
        last.current.value = v
        setFrame(v)
      },
      onComplete: () => {
        last.current.value = pct
        setFrame(undefined)
      },
    })
    return () => transition.stop()
  }, [d.key, pct, host])
  return pct != null && frame != null ? frame : d.percent
}

function eventState(d: Device, low: boolean) {
  if (!d.connected) return "offline"
  if (d.asleep) return "sleep"
  if (!d.live || d.holding || d.pendingReading || d.cachedAt != null) return "waiting"
  if (d.hardwareLow) return "low"
  if (d.reportedFull ?? d.full) return "full"
  if (d.inferredFull) return "ready"
  if (d.charging || d.level === "Charging") return "charging"
  return low ? "low" : "ready"
}

// Keep one-shot effects local to the device. Updating another device, polling
// at the same level or switching a preview target must not replay an event.
export function useDeviceEffects(ref: RefObject<HTMLElement | null>, d: Device, low: boolean, enabled = true) {
  const mode = useContext(MotionContext)
  const state = eventState(d, low)
  const pct = currentCharge(d)
  // Independent of sample arrival. Keep the charging cue for a stationary
  // level, but release the compositor animation outside the viewport.
  useLayoutEffect(() => {
    const el = ref.current
    if (!el || !enabled || mode !== "full" || state !== "charging") return
    const stripe = el.querySelector<HTMLElement>(".charge-flow")
    const bolt = el.querySelector<SVGElement>(".state svg")
    if (!stripe && !bolt) return
    let stop = () => {}
    let closed = false
    const unwatch = inView(el, () => {
      if (closed || document.hidden) return
      const options = { repeat: Infinity, duration: 4.2, delay: 1.3, ease: "linear" as const }
      const line = stripe && animateMini(stripe, {
        translate: ["-110% 0", "310% 0", "310% 0"],
      }, { ...options, times: [0, .38, 1] })
      const flash = bolt && animateMini(bolt, { opacity: [1, .5, 1, 1] },
        { ...options, times: [0, .14, .3, 1] })
      stop = () => {
        line?.cancel()
        flash?.cancel()
      }
      return stop
    })
    return () => {
      closed = true
      unwatch()
      stop()
    }
  }, [ref, d.key, mode, enabled, state, !!d.level])
  const last = useRef({ state, key: d.key, pct, mode, enabled, mounted: false })
  useLayoutEffect(() => {
    const previous = last.current
    last.current = { state, key: d.key, pct, mode, enabled, mounted: true }
    const el = ref.current
    if (!el || !enabled || !previous.enabled || previous.key !== d.key ||
      mode !== "full" || previous.mode !== mode || document.hidden) return
    const delta = pct != null && previous.pct != null ? pct - previous.pct : 0
    const change = previous.state !== state
    const pulse = state === "charging" && (change || !previous.mounted) && el.querySelector(".charge-aura")
    if (!change && !delta && !pulse) return
    if (!visible(ref)) return
    const animations: NonNullable<ReturnType<typeof effect>>[] = []
    const play = (...args: Parameters<typeof effect>) => {
      const animation = effect(...args)
      if (animation) animations.push(animation)
    }
    const badge = delta ? el.querySelector<HTMLElement>(".charge-delta") : null
    if ((delta || pulse) && pct != null && pct > 0) {
      // Keep the sweep in step with the meter. A short press easing would
      // run almost the whole sweep before the value reaches its midpoint.
      const sweep = ["-105% 0", "-28% 0", "203% 0", "280% 0"]
      play(el.querySelector(".charge-sweep"), {
        translate: delta < 0 ? sweep.reverse() : sweep, opacity: [0, 1, 1, 0],
      }, .79, .035, [0, .2, .8, 1], "linear")
      play(el.querySelector(".charge-point"), {
        opacity: [0, 1, 1, 0], scale: [".3", "1.4", "1", ".3"],
      }, 1.02, 0, [0, .18, .68, 1], "linear")
    }
    if (pulse) {
      play(pulse, {
        scale: [".85", "1.05", "1.24", "1.46"], opacity: [0, 1, .5, 0],
      }, 1, .08, [0, .18, .5, 1], "linear")
      play(el.querySelector(".state svg"), { scale: [".82", "1.4", "1", "1.2", "1"] }, .85)
    }
    if (delta) {
      if (badge) {
        badge.textContent = (delta > 0 ? "+" : "−") + Math.abs(delta) + "%"
        badge.dataset.direction = delta > 0 ? "up" : "down"
        play(badge, {
          opacity: [0, 1, 1, 1, 0], scale: [".6", "1.13", "1", "1", ".88"],
          translate: [delta > 0 ? "0 9px" : "0 -9px", "0 0", "0 0", "0 0", delta > 0 ? "0 -6px" : "0 6px"],
        }, 1.8, 0, [0, .09, .18, .81, 1], "linear")
      }
      for (const reading of el.querySelectorAll(".runtime-reading strong, .gauge > span, [data-kind=reading] > span")) {
        play(reading, { opacity: [.6, 1], translate: [delta > 0 ? "0 5px" : "0 -5px", "0 0"] }, .31)
      }
    }
    if ((change || pulse) && state !== "waiting") {
      const reconnected = previous.state === "offline" || previous.state === "sleep"
      const symbol = el.querySelector(".device-symbol, [data-kind=icon] > svg")
      if (state === "low") {
        play(symbol, { opacity: [.58, 1, .68, 1] }, .9)
      } else if (reconnected || state === "charging" || state === "full") {
        play(symbol, { scale: [".87", "1.07", "1"], opacity: [.68, 1, 1] }, .42)
      } else if (state === "sleep" || state === "offline") {
        play(symbol, { scale: ["1", ".93", "1"] }, .32)
      }
      play(el.querySelector(".state, [data-kind=status]"), { opacity: [.4, 1] }, .38)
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
      for (const a of animations) a.stop()
      document.removeEventListener("visibilitychange", cancel)
    }
    document.addEventListener("visibilitychange", cancel)
    void Promise.allSettled(animations.map(a => a.finished)).then(cancel)
    return cancel
  }, [ref, d.key, state, pct, mode, enabled])
}
