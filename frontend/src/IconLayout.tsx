import { useLayoutEffect, useRef, useState } from "react"
import { t } from "./i18n"
import { call, type Device } from "./model"
import type { ChartStyle, GaugeStyle, Geometry } from "./StudioLayers"
import type { Rule } from "./batteryRules"

export type IconKind = "icon" | "reading" | "bar" | "ring" | "text" | "name" | "image" | "shape" | "history"
export type IconLayer = {
  id: string
  kind: IconKind
  geometry?: Geometry
  chart?: ChartStyle
  gauge?: GaugeStyle
  x: number
  y: number
  w: number
  h: number
  color: string
  tone?: "foreground" | "adaptive" | "contrast"
  track: string
  trackAuto?: boolean
  trackOpacity?: number
  font: string
  fitText?: boolean
  size: number
  bold: boolean
  percent: boolean
  align: "left" | "center" | "right"
  radius: number
  opacity: number
  icon: string | null
  pixel?: boolean
  iconFit?: "wide" | "stretch"
  text: string
  warning: boolean
}
export type IconLayout = { version: 1; width: number; height: number; items: IconLayer[]; rules?: Rule<IconLayout>[] }

export type PreviewReading = "sample" | "device" | "offline" | "unknown"
type PreviewProps = {
  d: Device
  dock: boolean
  layout: IconLayout
  image?: string | null
  percent: number
  reading?: PreviewReading | "low" | "medium" | "high"
  light?: boolean
}

// Use exactly the same glyphs, Windows fonts, alpha and battery colors as
// the installed icon. Keep only the latest pending drag frame per canvas.
export function IconPreview({ d, dock, layout, image, percent, reading = "sample", light = false }: PreviewProps) {
  const ref = useRef<HTMLCanvasElement>(null)
  const repaint = useRef<() => void>(() => {})
  const [failed, fail] = useState(false)
  const kind = (dock ? d.pref.dock_icon : d.pref.tray_icon) ?? d.pref.display_icon ?? d.icon ?? d.kind
  const name = d.pref.alias?.trim() || d.name || d.title
  const request = { key: d.key, kind, name, dock, layout, percent, light, reading,
    image: layout.items.some(item => item.kind === "image") ? image : null }
  const live = reading === "device" ? d : undefined
  const latest = useRef(request)
  useLayoutEffect(() => {
    latest.current = request
    repaint.current()
  }, [kind, name, d.key, dock, layout, percent, light, request.image, d.historyAt, reading,
    live?.connected, live?.live, live?.holding, live?.level, live?.percent, live?.charging, live?.full, live?.hardwareLow,
    live?.reportedFull, live?.asleep])

  useLayoutEffect(() => {
    const canvas = ref.current!
    const context = canvas.getContext("2d")
    let closed = false, busy = false, frame = 0, pending = false
    function schedule() {
      if (closed) return
      pending = true
      if (!busy && !frame) frame = requestAnimationFrame(paint)
    }
    async function paint() {
      frame = 0
      if (!context || closed || !canvas.clientWidth || !canvas.clientHeight) return
      pending = false
      busy = true
      const sample = latest.current
      // Explorer scales its 64px source even at 100% Windows scaling.
      const { width: w, height: h } = sample.layout
      const scale = Math.min(1024 / w, 512 / h, Math.max(sample.dock ? 0 : 1,
        devicePixelRatio * Math.min(canvas.clientWidth / w, canvas.clientHeight / h)))
      const width = Math.max(1, Math.round(w * scale))
      const height = Math.max(1, Math.round(h * scale))
      try {
        const pixels = await call<ArrayBuffer>("preview_icon_layout", { sample: { ...sample, width, height } })
        if (closed) return
        const bitmap = new ImageData(new Uint8ClampedArray(pixels), width, height)
        if (canvas.width !== width) canvas.width = width
        if (canvas.height !== height) canvas.height = height
        context.putImageData(bitmap, 0, 0)
        fail(false)
      } catch {
        if (!closed && !pending) fail(true)
      } finally {
        busy = false
        if (pending) schedule()
      }
    }
    repaint.current = schedule
    const observer = new ResizeObserver(schedule)
    observer.observe(canvas, { box: "device-pixel-content-box" })
    window.addEventListener("resize", schedule)
    schedule()
    return () => {
      closed = true
      observer.disconnect()
      window.removeEventListener("resize", schedule)
      cancelAnimationFrame(frame)
    }
  }, [])
  return <>
    <canvas ref={ref} aria-hidden className="icon-layout-preview"
      style={{ width: "100%", height: "100%", display: "block", pointerEvents: "none", opacity: failed ? 0 : 1 }} />
    {failed && <span className="icon-layout-error" role="alert">{t("图标预览失败")}</span>}
  </>
}
