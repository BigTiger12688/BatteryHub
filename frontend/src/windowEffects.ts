import { invoke } from "@tauri-apps/api/core"
import { playParticles } from "./particleTransition"

// Keep WebView2's last composited frame transparent between uses. The native
// "show" notification and React's snapshot can arrive in either order.
export function installWindowEffects() {
  if (location.hash === "#island") return
  const body = document.body
  const main = !body.classList.contains("popup")
  const quick = location.hash === "#quick"
  const surface = () => document.querySelector<HTMLElement>(main ? ".shell" : ".ba-desktop, .panel")
  const full = () => document.documentElement.dataset.motion === "full" && !document.hidden
  let phase: "waiting" | "entering" | "shown" | "exiting" | "exited" = "waiting"
  let prepared = false
  let stop: (() => void) | undefined
  let generation = 0, timer = 0, raf = 0
  let node: HTMLElement | undefined

  function clear() {
    ++generation
    clearTimeout(timer)
    cancelAnimationFrame(raf)
    stop?.()
    stop = undefined
    if (node) delete node.dataset.departing
    delete body.dataset.nativeMask
    node = undefined
  }
  function shown() {
    phase = "shown"
    clear()
    if (!main) return
    // Let Chromium present the complete surface before DWM adds its shadow.
    // clear() cancels this if the user closes or minimizes mid-transition.
    raf = requestAnimationFrame(() => {
      raf = requestAnimationFrame(() => {
        if (phase === "shown" && !document.hidden)
          void invoke("main_surface_painted").catch(() => {})
      })
    })
  }
  function waitForContent() {
    body.dataset.nativePending = ""
    clear()
    phase = "waiting"
    if (!document.hidden) {
      // A slow/failed IPC must leave the loading screen and reload button usable.
      timer = window.setTimeout(() => {
        if (phase !== "waiting" || document.hidden) return
        delete body.dataset.nativePending
        if (surface()) shown()
      }, 650)
    }
  }
  function reveal() {
    if (phase !== "waiting" || !prepared || document.hidden) return
    const el = surface()
    if (!el || el.hasAttribute("data-local-exit")) return
    clear()
    if (full()) {
      phase = "entering"
      node = el
      body.dataset.nativeMask = ""
      const tag = generation
      const finish = () => {
        if (tag !== generation) return
        shown()
      }
      try {
        stop = playParticles(el, "enter", {
          variant: "window", duration: main ? .95 : quick ? .22 : .4, onComplete: finish,
        })
      } catch { finish() }
    } else shown()
    // The first mask is already attached in the same layout effect, before
    // paint. A later native "enter" must not replay this entrance.
    delete body.dataset.nativePending
  }
  function enter() {
    if (phase === "exiting" || phase === "exited") waitForContent()
    // A fast restore through the taskbar can skip visibilitychange. The
    // existing content is complete in this case, only its frame is missing.
    if (main && phase === "shown" && !document.hidden) return shown()
    reveal()
  }
  function exit(event: Event) {
    const ticket = (event as CustomEvent<{ ticket: number }>).detail?.ticket
    if (!Number.isInteger(ticket)) return
    const el = surface()
    if (el?.hasAttribute("data-local-exit")) return
    const immediate = !el || !full() || phase === "waiting" || phase === "exited"
    // Let the particle renderer sample the incomplete left-to-right reveal
    // before it cancels the previous animation.
    if (phase === "entering" && !immediate && node === el) stop = undefined
    clear()
    phase = "exiting"
    const tag = generation
    function finish() {
      if (tag !== generation || phase !== "exiting") return
      phase = "exited"
      body.dataset.nativePending = ""
      function ack() {
        if (tag !== generation) return
        clearTimeout(timer)
        cancelAnimationFrame(raf)
        void invoke("finish_window_exit", { ticket }).catch(() => {})
      }
      // Commit a transparent buffer before native hide freezes the webview.
      if (immediate || document.hidden || quick) return ack()
      timer = window.setTimeout(ack, 54)
      raf = requestAnimationFrame(() => { raf = requestAnimationFrame(ack) })
    }
    if (immediate || !el) return finish()
    node = el
    body.dataset.nativeMask = ""
    el.dataset.departing = "true"
    try {
      stop = playParticles(el, "exit", {
        variant: "window", duration: main ? 1.46 : quick ? .12 : .4, onComplete: finish,
      })
    } catch { finish() }
  }
  function visibility() {
    if (document.hidden) {
      prepared = false
      waitForContent()
    } else if (phase === "waiting") {
      waitForContent()
      reveal()
    }
  }
  waitForContent()
  window.addEventListener("bh-window-enter", enter)
  window.addEventListener("bh-window-exit", exit)
  document.addEventListener("visibilitychange", visibility)
  return {
    commit(ready: boolean) {
      prepared = ready
      reveal()
    },
    dispose() {
      window.removeEventListener("bh-window-enter", enter)
      window.removeEventListener("bh-window-exit", exit)
      document.removeEventListener("visibilitychange", visibility)
      clear()
      delete body.dataset.nativePending
    },
  }
}
