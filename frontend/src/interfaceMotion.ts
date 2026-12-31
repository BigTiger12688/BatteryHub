import { animateMini, stagger } from "motion/react"
import type { MotionMode } from "./motionPolicy"

// One lifetime per visible WebView, including HeroUI portals. Only animate
// presentation properties, never the coordinates of draggable workspaces.
type Frames = { opacity?: number[], scale?: string[], translate?: string[], rotate?: string[] }
const active = new Map<Element, () => void>()
const ease = [.2, .78, .23, 1] as const

export function effect(target: Element | null, frames: Frames, duration: number, delay = 0, times?: number[], easing: "linear" | typeof ease = ease) {
  if (!(target instanceof HTMLElement || target instanceof SVGElement)) return
  const element = target
  active.get(element)?.()
  const properties = Object.keys(frames)
  // Leave user-authored layer styles and SVG presentation attributes alone.
  if (properties.some(property => element.style.getPropertyValue(property))) return
  const control = animateMini(element, frames, {
    duration, delay, times, ease: document.documentElement.hasAttribute("data-pixel") ? "linear" : easing,
  })
  // The browser does not fire finish after cancellation. Also settle callers
  // waiting for a whole group when a new interaction replaces this effect.
  let settle!: () => void
  const finished = new Promise<void>(resolve => { settle = resolve })
  // Mini commits the last frame inline. Give control back to the theme after
  // playback, including interrupted gestures and a mid-transition mode change.
  function clear() {
    settle()
    if (active.get(element) !== stop) return
    active.delete(element)
    for (const property of properties) element.style.removeProperty(property)
  }
  function stop() {
    if (active.get(element) !== stop) return
    // stop() commits an intermediate frame and can throw on hidden SVGs.
    try { control.cancel() } finally { clear() }
  }
  active.set(element, stop)
  void control.finished.then(clear, clear)
  return { stop, finished }
}

const cascade = stagger(.05, { startDelay: .025 })
export function revealGroup(scope: ParentNode, selector: string, limit = 8) {
  const rows = scope.querySelectorAll(selector)
  const count = Math.min(limit, rows.length)
  for (let i = 0; i < count; ++i) {
    // Custom artwork and hover popups use measured, physical-pixel hit areas.
    const frames: Frames = { opacity: [.25, 1] }
    if (!rows[i].matches(".studio-tile, .peek")) frames.translate = ["0 16px", "0 0"]
    effect(rows[i], frames, .39,
      cascade(Math.min(i, 5), count))
  }
  return count
}

export function enterPage(container: HTMLElement, mode: MotionMode, header: boolean) {
  if (mode === "off") return
  const body = container.querySelector(".page-body")
  if (mode === "reduced") {
    effect(body, { opacity: [.86, 1] }, .08)
    return
  }
  if (header) {
    effect(container.querySelector(".heading h1"), { opacity: [.35, 1], translate: ["-15px 0", "0 0"] }, .36)
    revealGroup(container, ".heading .button", 5)
  }
  if (!body) return
  if (body.querySelector(".devices")) {
    effect(body.querySelector(".filters"), { opacity: [.65, 1] }, .18)
    revealGroup(body, ".devices > :is(.tile,.studio-tile)")
  } else {
    // The capture session lives outside .page-body and stays mounted while
    // hidden. Never touch its packet stream or remount an editor to animate.
    effect(body, { opacity: [.32, 1], translate: ["0 10px", "0 0"] }, .34)
    revealGroup(body, ":scope > .card, :scope > .settings-page > .card, :scope > .grid > .card, :scope > .bh-stack > .card", 6)
  }
}

const choices = ".switch, .checkbox, .radio"
const pressable = [
  choices, ".button", ".tabs__tab", ".select__trigger", ".accordion__trigger",
  ".disclosure__trigger", ".tile-inner", "button.studio-tile", ".bh-context [role=menuitem]", ".peek",
  ".list-box-item", ".close-button", ".slider__thumb",
].join(",")
const skip = "[data-disabled], [aria-disabled=true], :disabled, [inert], [hidden], [draggable=true], .window-controls"
const overlay = ".modal__dialog, .alert-dialog__dialog, .bh-context, .select__popover, .popover__dialog, .dropdown__popover, .toast"

function controlFace(root: Element) {
  if (root.matches(".switch")) return root.querySelector(".switch__control")
  if (root.matches(".radio")) return root.querySelector(".radio__content, .radio__control")
  if (root.matches(".checkbox")) return root.querySelector(".checkbox__control")
  return root
}

function anchor(el: HTMLElement) {
  if (getComputedStyle(el).position === "static") el.classList.add("motion-ink-anchor")
}
function clearAnchor(el: HTMLElement) {
  if (!el.querySelector(":scope > :is(.motion-light,.motion-ink)")) el.classList.remove("motion-ink-anchor")
}

// Transient, pointer-transparent ink. Never reparent the control, take
// focus, replace the label or clip its focus ring.
function ripple(el: Element, event: KeyboardEvent | PointerEvent) {
  if (!(el instanceof HTMLElement) || !el.closest(".shell, .modal__dialog, .alert-dialog__dialog") ||
    el.matches(".tile-inner, .studio-control, .studio-tile") || el.closest(".studio-art")) return
  const rect = el.getBoundingClientRect()
  const x = event instanceof PointerEvent ? event.clientX - rect.left : rect.width / 2
  const y = event instanceof PointerEvent ? event.clientY - rect.top : rect.height / 2
  const size = 2 * Math.hypot(Math.max(x, rect.width - x), Math.max(y, rect.height - y))
  const clip = document.createElement("span")
  clip.className = "motion-ink"
  clip.ariaHidden = "true"
  const wave = document.createElement("span")
  wave.className = "motion-wave"
  Object.assign(wave.style, { left: x+"px", top: y+"px", width: size+"px", height: size+"px" })
  clip.append(wave)
  anchor(el)
  el.append(clip)
  const animation = effect(wave, { scale: [".02","1"], opacity: [.24,0] }, .52, 0, undefined, "linear")
  const remove = () => {
    clip.remove()
    clearAnchor(el)
  }
  if (animation) void animation.finished.then(remove)
  else remove()
}

// Only the hovered overview card owns a light. One composite per animation
// frame, with no pointer listener or frame loop while the pointer is away.
function cardLight() {
  let tile: HTMLElement | null = null
  const light = document.createElement("span")
  light.className = "motion-light"
  light.ariaHidden = "true"
  let frame = 0, x = 0, y = 0
  function draw() {
    frame = 0
    if (!tile?.isConnected) return
    const rect = tile.getBoundingClientRect()
    light.style.setProperty("--px", (x - rect.left)+"px")
    light.style.setProperty("--py", (y - rect.top)+"px")
  }
  function move(e: PointerEvent) {
    x = e.clientX
    y = e.clientY
    if (!frame) frame = requestAnimationFrame(draw)
  }
  function leave() {
    tile?.removeEventListener("pointermove", move)
    tile?.removeEventListener("pointerleave", leave)
    cancelAnimationFrame(frame)
    frame = 0
    const old = tile
    tile = null
    const fade = effect(light, { opacity: [1,0] }, .22)
    void fade?.finished.then(() => {
      if (!tile) light.remove()
      if (old) clearAnchor(old)
    })
  }
  function over(e: PointerEvent) {
    if (e.pointerType === "touch" || !(e.target instanceof Element)) return
    const next = e.target.closest<HTMLElement>(".devices .tile-inner")
    if (next === tile) return
    if (tile) leave()
    if (!next) return
    tile = next
    anchor(next)
    next.append(light)
    next.addEventListener("pointermove", move)
    next.addEventListener("pointerleave", leave)
    move(e)
    effect(light, { opacity: [0,1] }, .22)
  }
  document.addEventListener("pointerover", over, true)
  return () => {
    document.removeEventListener("pointerover", over, true)
    if (tile) leave()
    light.remove()
  }
}

export function installMotion(mode: MotionMode) {
  const cancelEffects = () => {
    for (const stop of active.values()) stop()
  }
  if (mode !== "full") return cancelEffects
  const stopLight = document.body.classList.contains("popup") ? undefined : cardLight()
  const onPress = (event: PointerEvent | KeyboardEvent) => {
    if (event instanceof KeyboardEvent) {
      if (event.repeat || !["Enter", " "].includes(event.key)) return
    } else if (event.button !== 0 || !event.isPrimary) return
    const el = event.target instanceof Element && event.target.closest(pressable)
    if (!el || el.closest(skip)) return
    if (el.matches(".studio-tile, .peek")) {
      effect(el, { opacity: [1, .76, 1] }, .18)
      return
    }
    const inset = el.matches(".tile-inner, .ba-body") ? ".988" : ".955"
    effect(controlFace(el), { scale: ["1", inset, "1"] }, .3, 0, [0, .28, 1])
    if (el.matches(".button, .tabs__tab, .select__trigger, .accordion__trigger, .disclosure__trigger")) {
      ripple(el, event)
    }
  }
  const onSelection = (el: Element) => {
    if (el.closest(skip)) return
    if (el.matches(choices)) {
      effect(controlFace(el), { scale: [".94", "1.035", "1"] }, .24)
      if (el.matches(".switch")) effect(el.querySelector(".switch__thumb"), { scale: [".85", "1.06", "1"] }, .26)
      if (el.matches(".radio[data-selected]")) {
        effect(el.querySelector(".radio__indicator"), { scale: [".65", "1.12", "1"] }, .28)
      }
    } else if (el.matches('.tabs__tab[aria-selected=true]')) {
      effect(el, { opacity: [.64, 1] }, .18)
      const panel = document.getElementById(el.getAttribute("aria-controls") ?? "")
      if (panel) {
        effect(panel, { opacity: [.3, 1], translate: ["0 14px", "0 0"] }, .36)
        revealGroup(panel, ":scope > .card, :scope > .grid > .card", 5)
      }
    } else if (el.matches('.button[aria-pressed=true], .sidebar [aria-current=page]')) {
      effect(el, { scale: [".965", "1.01", "1"] }, .23)
      effect(el.querySelector("svg:not(.animate-spin)"), { rotate: ["-8deg", "3deg", "0deg"] }, .29)
    } else if (el.matches('[aria-expanded=true]')) {
      effect(el, { opacity: [.7, 1] }, .16)
    }
  }
  // Attribute filtering deliberately excludes values, styles, text and live
  // telemetry. This also catches keyboard selection and controlled switches.
  const states = new MutationObserver(records => {
    for (const el of new Set(records.map(r => r.target))) if (el instanceof Element) onSelection(el)
  })
  states.observe(document.body, { subtree: true, attributes: true,
    attributeFilter: ["aria-selected", "aria-current", "aria-pressed", "aria-expanded", "data-selected"] })
  // Portal roots only. Do not observe subtree insertions on a busy USB trace.
  const portals = new MutationObserver(records => {
    for (const record of records) for (const node of record.addedNodes) {
      if (!(node instanceof HTMLElement)) continue
      const item = node.matches(overlay) ? node : node.querySelector(overlay)
      if (!item) continue
      effect(item, { opacity: [.34, 1], translate: ["0 16px", "0 0"], scale: [".965", "1"] }, .34)
      revealGroup(item, ".bh-context button, .list-box-item, .menu-item", 5)
    }
  })
  portals.observe(document.body, { childList: true })
  document.addEventListener("pointerdown", onPress, true)
  document.addEventListener("keydown", onPress, true)
  return () => {
    stopLight?.()
    states.disconnect()
    portals.disconnect()
    document.removeEventListener("pointerdown", onPress, true)
    document.removeEventListener("keydown", onPress, true)
    cancelEffects()
  }
}
