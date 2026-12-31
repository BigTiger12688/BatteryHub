import { animate } from "motion/react"

type Variant = "window" | "panel" | "island"
type Options = { duration?: number; variant?: Variant; onComplete?: () => void; rememberPortal?: boolean }
type Grain = {
  x: number; y: number; start: number; life: number; drift: number; lift: number
  size: number; angle: number; color: string
}

const active = new WeakMap<HTMLElement, { cancel: () => void; progress: number; entering: boolean }>()
const portals = new WeakMap<HTMLElement, { box: DOMRect; area: DOMRect; current: DOMRect; grains: Grain[]; progress: number }>()
const durationByVariant = { window: .66, panel: .46, island: .39 }
const thresholdSpeed = 1.055
const thresholdBase = .045
const slope = 38
const blend = 1 / (slope * thresholdSpeed)
const maskBleed = 10
const seed = () => {
  let n = 42
  return () => ((n = (Math.imul(n, 1664525) + 1013904223) >>> 0) / 4294967296)
}
let sequence = 0

function svg<K extends keyof SVGElementTagNameMap>(name: K, attributes: Record<string, string | number> = {}) {
  const element = document.createElementNS("http://www.w3.org/2000/svg", name)
  for (const [key, value] of Object.entries(attributes)) element.setAttribute(key, String(value))
  return element
}

// A small, local colour map. Sample line boxes, surfaces and gauges, never
// copy text, field values or external images into a snapshot of the window.
function trace(target: HTMLElement, area: DOMRect, ctx: CanvasRenderingContext2D, sampleCanvas: boolean) {
  const { width, height } = ctx.canvas
  ctx.setTransform(width / area.width, 0, 0, height / area.height, 0, 0)
  ctx.translate(-area.x, -area.y)
  const range = document.createRange()
  const theme = getComputedStyle(target)
  const pending = theme.visibility === "hidden"
  const walker = document.createTreeWalker(target, NodeFilter.SHOW_ELEMENT | NodeFilter.SHOW_TEXT)
  let node: Node | null = target
  for (let i = 0; node && i < 350; ++i, node = walker.nextNode()) {
    const element = node instanceof Element ? node : node.parentElement
    if (!element || (element instanceof SVGElement && !(element instanceof SVGSVGElement))) continue
    if (node instanceof Text) range.selectNodeContents(node)
    const rect = node instanceof Text ? range.getBoundingClientRect() : element.getBoundingClientRect()
    const { x, y, width: w, height: h } = rect
    if (w < 1 || h < 1 || rect.right <= area.left || x >= area.right || rect.bottom <= area.top || y >= area.bottom) continue
    const style = getComputedStyle(element)
    if ((!pending && style.visibility !== "visible") || (element !== target && style.opacity === "0")) continue
    if (node instanceof Text) {
      ctx.fillStyle = style.color
      ctx.fillRect(x, y + h * .25, w, h * .5)
    } else if (sampleCanvas && element instanceof HTMLCanvasElement && element.width && element.height) {
      ctx.drawImage(element, x, y, w, h)
    } else {
      const icon = element instanceof SVGSVGElement || element instanceof HTMLImageElement
      ctx.beginPath()
      ctx.roundRect(x, y, w, h, icon ? Math.min(w, h) / 2 : parseFloat(style.borderTopLeftRadius) || 0)
      ctx.fillStyle = style.backgroundColor
      ctx.globalAlpha = .45
      ctx.fill()
      ctx.globalAlpha = 1
      if (icon || parseFloat(style.borderTopWidth) > 0) {
        ctx.strokeStyle = icon ? style.color : style.borderTopColor
        ctx.lineWidth = icon ? 3 : 1.5
        ctx.stroke()
      }
    }
  }
  ctx.globalCompositeOperation = "source-atop"
  ctx.fillStyle = theme.getPropertyValue("--signal").trim() || theme.getPropertyValue("--accent").trim() || theme.color
  ctx.globalAlpha = .16
  ctx.fillRect(area.x, area.y, area.width, area.height)
  return ctx.getImageData(0, 0, width, height).data
}

// Neighbours should break away together. Interpolate a small, repeatable
// field at several scales instead of dissolving every pixel independently.
function fractureNoise() {
  const random = seed()
  const lattice = Float32Array.from({ length: 128 * 128 }, () => random() - .5)
  return (x: number, y: number) => {
    const i = Math.floor(x), j = Math.floor(y)
    const u = x - i, v = y - j
    const tx = u * u * (3 - 2 * u), ty = v * v * (3 - 2 * v)
    const a = (j & 127) * 128, b = ((j + 1) & 127) * 128
    const l = i & 127, r = (i + 1) & 127
    return (lattice[a + l] * (1 - tx) + lattice[a + r] * tx) * (1 - ty) +
      (lattice[b + l] * (1 - tx) + lattice[b + r] * tx) * ty
  }
}

// Cache only the last procedural texture. Its alpha encodes each grain's
// release time, so a single moving threshold erodes the live DOM.
let lastField: { field: ImageData; texture: string; entering: boolean } | undefined
function releaseField(ctx: CanvasRenderingContext2D, entering: boolean) {
  const { width, height } = ctx.canvas
  if (lastField?.field.width === width && lastField.field.height === height &&
    lastField.entering === entering) return lastField
  const field = ctx.createImageData(width, height)
  const random = seed()
  const noise = entering ? undefined : fractureNoise()
  const unit = Math.max(16, Math.min(68, Math.sqrt(width * height) / 5))
  for (let y = 0; y < height; ++y) {
    const v = y / height
    const front = .132 + .496 * v
    // The threshold falls during assembly. A higher alpha at the left
    // reveals that side first. Keep the irregular edge narrow enough that
    // the assembled area is solid and the far side is still transparent.
    const sweep = .962 + .022 * Math.sin(14 * v) + .011 * Math.sin(37 * v)
    for (let x = 0; x < width; ++x) {
      const u = x / width
      if (!noise) {
        const onset = sweep - .876 * u + .014 * Math.sin(32 * u + 23 * v) + .164 * (random() - .5)
        field.data[4 * (y * width + x) + 3] = 255 * Math.max(.074, Math.min(.998, onset))
        continue
      }
      const a = x / unit, b = y / unit
      const curl = noise(a * 1.8 + 15, b * 1.4)
      const p = a + .45 * curl, q = b - .33 * curl
      const release = front + .115 * noise(p, q) + .066 * noise(3*p, 2*q) +
        .034 * noise(10*p, 8*q) + .022 * noise(24*p, 20*q) + .063 * (random() - .5)
      field.data[4 * (y * width + x) + 3] = 255 * Math.max(.079, Math.min(.714, release))
    }
  }
  ctx.putImageData(field, 0, 0)
  lastField = { field, texture: ctx.canvas.toDataURL(), entering }
  ctx.clearRect(0, 0, width, height)
  return lastField
}

function prepare(target: HTMLElement, area: DOMRect, entering: boolean, sampleCanvas: boolean, partial?: number) {
  // Use exactly the same sampling grid (including the shadow margin) as
  // the SVG image, so the last grain and the revealed pixel coincide.
  const raster = new DOMRect(area.x - maskBleed, area.y - maskBleed, area.width + 2 * maskBleed, area.height + 2 * maskBleed)
  const surface = document.createElement("canvas")
  const density = Math.min(.57, Math.sqrt(100_000 / (raster.width * raster.height)))
  const width = surface.width = Math.ceil(raster.width * density)
  const height = surface.height = Math.ceil(raster.height * density)
  const ctx = surface.getContext("2d", { willReadFrequently: true })
  if (!ctx) return
  const prior = partial != null ? releaseField(ctx, true).field : undefined
  let { field, texture } = releaseField(ctx, entering)
  if (prior && partial != null) {
    // Closing midway must never reveal the unassembled half of the window.
    const cut = thresholdBase + partial * thresholdSpeed
    const clipped = ctx.createImageData(width, height)
    for (let i = 3; i < field.data.length; i += 4) {
      const coverage = (prior.data[i] / 255 - cut) * slope
      if (coverage > 0) clipped.data[i] = coverage >= 1 ? field.data[i] :
        Math.min(field.data[i], (thresholdBase + coverage / slope) * 255)
    }
    field = clipped
    ctx.putImageData(field, 0, 0)
    texture = ctx.canvas.toDataURL()
    ctx.clearRect(0, 0, width, height)
  }
  const ink = trace(target, raster, ctx, sampleCanvas)
  const grains: Grain[] = []
  const random = seed()
  const rate = Math.min(.62, Math.max(entering ? .14 : .225, 1500 / (width * height)))
  const reach = entering ? Math.min(34, Math.sqrt(area.width * area.height) * .48) : Math.min(480, area.height * .63)
  const scale = Math.max(.42, Math.min(1.2, Math.sqrt(area.width * area.height) / 680))
  for (let offset = 0; offset < width * height; ++offset) {
    const index = offset * 4
    const alpha = ink[index + 3]
    if (!alpha || !field.data[index+3]) continue
    // Put more grains along actual strokes, text runs and surface boundaries.
    const edge = alpha > 225 || Math.abs(alpha - ink[index - 1]) > 25 || Math.abs(alpha - ink[index + 3 - width * 4]) > 25
    if (random() > rate * (edge ? 2.5 : .55) * (entering ? .68 : 1)) continue
    const x = (offset % width + .5) * raster.width / width - maskBleed
    const y = (Math.floor(offset / width) + .5) * raster.height / height - maskBleed
    const start = (field.data[index + 3] / 255 - thresholdBase) / thresholdSpeed - blend
    if (!entering) {
      // Keep a crisp, theme-coloured edge. Subpixel dust travels further
      // than the denser grains, without introducing a grey fog layer.
      const angle = x / (65 * scale) + .78 * Math.sin(y / (92 * scale)) + .38 * Math.sin(x / (29 * scale))
      const weight = random() ** 1.5
      const size = (.82 + 1.42 * weight) * Math.min(1, .6 + scale * .4)
      const shade = .72 + .28 * random()
      const tone = (v: number) => Math.round(v * shade + 96 * (1 - shade))
      grains.push({
        x, y, start, angle, size,
        life: Math.min(1 - start, .43 + .21 * random()),
        drift: reach * (.16 * Math.sin(angle) + .065 * Math.cos(2.1 * angle) + .085 * (random() - .5)),
        lift: reach * (.91 - .21 * weight + .17 * Math.cos(angle * 1.6) + .24 * random()),
        color: `rgb(${tone(ink[index])},${tone(ink[index + 1])},${tone(ink[index + 2])})`,
      })
      continue
    }
    const travel = reach * (.38 + .89 * random())
    grains.push({
      x, y, start, life: Math.min(1 - start, .075 + .08 * random()),
      drift: travel, lift: (random() - .5) * reach,
      size: .7 + random() ** 2 * 1.8, angle: x * .026 + y * .042 + random() * 1.7,
      color: `rgb(${ink[index]},${ink[index + 1]},${ink[index + 2]})`,
    })
  }
  return { grains, texture }
}

function draw(ctx: CanvasRenderingContext2D, grains: Grain[], progress: number, detached: boolean, entering: boolean) {
  if (entering) ctx.beginPath()
  for (const grain of grains) {
    // A React portal may have gone away in one commit, with no exit phase.
    // Its last geometry survives briefly as a cloud, never as a DOM clone.
    const age = progress - grain.start
    if ((!detached && age <= 0) || age >= grain.life) continue
    const t = Math.max(0, (age - blend) / (grain.life - blend))
    const spin = grain.angle + t * 5
    const travel = t * (.52 + .48 * t)
    if (entering) {
      // Curve into place along the tangent. Batch the slender light trails
      // in a single path, so the animation never needs per-particle filters.
      const curve = travel * (.35 + .1 * Math.sin(spin))
      const x = grain.x + grain.drift * travel + grain.lift * curve
      const y = grain.y - grain.lift * travel + grain.drift * curve
      const size = grain.size * (1 - .5 * t)
      ctx.globalAlpha = Math.min(1, age / blend) * (1 - t * t)
      ctx.fillStyle = grain.color
      ctx.fillRect(x - size / 2, y - size / 2, size, size)
      if (grain.size > 1.42 && t > .02) {
        const tail = .12 * t * (1 - t)
        ctx.moveTo(x, y)
        ctx.lineTo(x + (grain.drift + grain.lift * .42) * tail, y + (grain.drift * .42 - grain.lift) * tail)
      }
      continue
    }
    // Only fine grains. Nearby samples follow the same curling current;
    // a lightly diverging pair keeps the trail airy as it rises.
    const wind = (Math.sin(spin) + .31 * Math.sin(2.4 * spin)) * grain.lift * .11
    const x = grain.x + (grain.drift + wind) * t
    const y = grain.y - grain.lift * t * (.61 + .39 * t)
    if (y < -96) continue
    const size = grain.size * (1 - t * .48)
    const fade = (1 - t * t) ** 2
    ctx.fillStyle = grain.color
    ctx.globalAlpha = Math.min(1, Math.max(detached ? .58 : 0, age / blend)) * fade * .88
    ctx.fillRect(x - size * .5, y - size * .5, size * .88, size)
    if (grain.size > 1.65 && t < .78) {
      const shift = .6 + 6 * t
      ctx.globalAlpha *= .64
      ctx.fillRect(x + Math.cos(spin * 1.8) * shift, y - 1.7 * shift, size * .49, size * .56)
    }
  }
  if (entering) {
    ctx.globalAlpha = .54
    ctx.stroke()
  }
}

function makeMask(texture: string, box: DOMRect, area: DOMRect, entering: boolean) {
  const id = "bh-dust-" + ++sequence
  const defs = svg("svg", { width: 0, height: 0, "aria-hidden": "true" })
  defs.style.cssText = "position:fixed;pointer-events:none"
  const filter = svg("filter", { id: id + "-threshold", x: 0, y: 0, width: 1, height: 1 })
  const transfer = svg("feComponentTransfer")
  const threshold = svg("feFuncA", { type: "linear", slope })
  transfer.append(threshold)
  filter.append(transfer)
  const bounds = {
    x: (area.x - box.x - maskBleed) / box.width, y: (area.y - box.y - maskBleed) / box.height,
    width: (area.width + 2 * maskBleed) / box.width, height: (area.height + 2 * maskBleed) / box.height,
  }
  const mask = svg("mask", { ...bounds, id, maskContentUnits: "objectBoundingBox", "mask-type": "alpha" })
  const image = svg("image", { ...bounds, href: texture, preserveAspectRatio: "none", filter: `url(#${id}-threshold)` })
  if (entering) image.style.imageRendering = "pixelated"
  mask.append(image)
  defs.append(filter, mask)
  return { defs, id, threshold }
}

/** Call before paint. Completion and cancellation both release the mask.
 * On exit, the owner should hide or unmount the target in onComplete. */
export function playParticles(target: HTMLElement, phase: "enter" | "exit", options: Options = {}): () => void {
  const previous = active.get(target)
  previous?.cancel()
  const end = phase === "enter" ? 0 : 1
  const detached = options.rememberPortal && phase === "exit" && !target.isConnected ? portals.get(target) : undefined
  if (detached) portals.delete(target)
  const variant = options.variant ?? "panel"
  const partial = previous?.entering && phase === "exit" ? previous.progress : undefined
  const entering = phase === "enter"

  const duration = options.duration ?? durationByVariant[variant]
  const media = window.matchMedia("(prefers-reduced-motion: reduce)")
  function enabled() {
    const mode = document.documentElement.dataset.motion
    return (target.isConnected || !!detached) && !document.hidden && (mode ? mode === "full" : !media.matches)
  }
  function skip() {
    options.onComplete?.()
    return () => {}
  }
  const start = partial != null ? 0 : previous?.progress ?? detached?.progress ?? 1 - end
  if (!enabled() || !(duration > 0) || !Number.isFinite(duration) || start === end) return skip()
  const box = detached?.box ?? target.getBoundingClientRect()
  const left = Math.max(0, box.left), top = Math.max(0, box.top)
  // Toasts can start outside the viewport. Keep their full local coordinates
  // while they move in, but cap a long settings page to the visible portion.
  const area = detached?.area ?? (options.rememberPortal ? box :
    new DOMRect(left, top, Math.min(innerWidth, box.right) - left, Math.min(innerHeight, box.bottom) - top))
  if (area.width < 2 || area.height < 2) return skip()
  const canvas = document.createElement("canvas")
  const ctx = canvas.getContext("2d")
  if (!ctx) return skip()
  let sample
  try {
    sample = detached ? { grains: detached.grains, texture: "" } : prepare(target, area, entering, !options.rememberPortal, partial)
  } catch {
    // A non-origin-clean canvas must never prevent a window from closing.
    return skip()
  }
  if (!sample) return skip()
  const { grains, texture } = sample
  if (detached && !previous) {
    // An unmounted popover has only its entrance samples left. Give these
    // points upward velocity instead of reversing their arrival paths.
    const random = seed()
    const reach = Math.min(160, .6 * Math.sqrt(area.width * area.height))
    for (const g of grains) {
      g.start = .36 * g.y / area.height + .14 * random()
      g.life = .47 + .18 * random()
      g.lift = reach * (.5 + random())
      g.drift = reach * (random() - .5) * .26
    }
  }
  const mask = detached ? undefined : makeMask(texture, box, area, entering)
  const pad = 96
  const w = area.width + 2 * pad, h = area.height + 2 * pad
  const ratio = Math.min(devicePixelRatio, 2, Math.sqrt(1_500_000 / (w * h)))
  canvas.width = Math.ceil(w * ratio)
  canvas.height = Math.ceil(h * ratio)
  canvas.dataset.particles = variant
  canvas.setAttribute("aria-hidden", "true")
  canvas.style.cssText = `position:fixed;top:0;left:0;width:${w}px;height:${h}px;pointer-events:none;z-index:2147483647;transform-origin:0 0`
  // The solid portion of a transparent WebView occludes arriving particles.
  // Nothing is painted over already-assembled labels or controls.
  if (variant === "window" || variant === "island" && location.hash === "#island") canvas.style.zIndex = "-1"
  ctx.setTransform(ratio, 0, 0, ratio, pad * ratio, pad * ratio)
  ctx.strokeStyle = getComputedStyle(target).getPropertyValue("--accent").trim() || "#fff"
  ctx.lineCap = "round"
  ctx.lineWidth = .85
  const original = target.style.maskImage
  const priority = target.style.getPropertyPriority("mask-image")
  const state = { progress: start, entering, cancel: () => cleanup(false) }
  const portal = options.rememberPortal && !detached ? { box, area, current: box, grains, progress: start } : undefined
  if (portal) portals.set(target, portal)
  let playback: { stop(): void } | undefined
  function cleanup(completed = true) {
    if (active.get(target) !== state) return
    active.delete(target)
    document.removeEventListener("visibilitychange", finish)
    playback?.stop()
    if (mask) {
      target.style.setProperty("mask-image", original, priority)
      mask.defs.remove()
    }
    canvas.remove()
    if (completed) options.onComplete?.()
  }
  function finish() { cleanup() }
  const render = (progress: number) => {
    // Motion can sample once more in stop(). A reversal must pick up at
    // exactly the last painted frame, even on a busy renderer.
    if (active.get(target) !== state) return
    if (!enabled()) return finish()
    const current = detached?.current ?? target.getBoundingClientRect()
    const sx = current.width / box.width, sy = current.height / box.height
    const x = current.x + (area.x - box.x - pad) * sx
    const y = current.y + (area.y - box.y - pad) * sy
    state.progress = progress
    if (portal) {
      portal.current = current
      portal.progress = progress
    }
    canvas.style.transform = `translate(${x}px,${y}px) scale(${sx},${sy})`
    mask?.threshold.setAttribute("intercept", String(-slope * (thresholdBase + progress * thresholdSpeed)))
    ctx.clearRect(-pad, -pad, w, h)
    draw(ctx, grains, progress, !!detached, entering)
  }
  active.set(target, state)
  render(state.progress)
  if (mask) {
    document.body.append(mask.defs)
    target.style.maskImage = `url(#${mask.id})`
  }
  document.body.append(canvas)
  document.addEventListener("visibilitychange", finish)
  playback = animate(state.progress, end, {
    duration: duration * Math.abs(state.progress - end),
    ease: entering ? [.24, .29, .7, .86] : "linear", onUpdate: render, onComplete: finish,
  })
  return state.cancel
}
