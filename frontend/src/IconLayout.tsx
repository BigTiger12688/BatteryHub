import { useLayoutEffect, useRef, useState } from "react"
import { t } from "./i18n"
import { call, type Device, type Settings } from "./model"
import { deviceLevels } from "./thresholds"
import { observePixelRatio, useTrayVersion } from "./pixelRatio"
import type { ChartStyle, GaugeStyle, Geometry } from "./StudioLayers"
import type { Rule, State } from "./batteryRules"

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
  iconWeight?: number
  roundedIcon?: boolean
  iconFit?: "wide" | "stretch"
  text: string
  warning: boolean
}
export type IconLayout = { version: 1; width: number; height: number; items: IconLayer[]; rules?: Rule<IconLayout>[] }

export type IconReading = PreviewReading | State
export type PreviewReading = "sample" | "device" | "offline" | "unknown"
type Raster = { width: number; height: number; ratio: number }

export function useIconRaster() {
  const [raster, setRaster] = useState<Raster>()
  const resize = (width: number, height: number, ratio: number) =>
    setRaster(old => old?.width === width && old.height === height && old.ratio === ratio ? old : { width, height, ratio })
  return [raster, resize] as const
}

type PreviewProps = {
  settings?: Settings
  native?: boolean
  onRaster?: (width: number, height: number, ratio: number) => void
  d: Device
  dock: boolean
  layout: IconLayout
  image?: string | null
  percent: number
  reading?: IconReading
  light?: boolean
}

// Use exactly the same glyphs, Windows fonts, alpha and battery colors as
// the installed icon. Keep only the latest pending drag frame per canvas.
export function IconPreview({ d, dock, layout, image, percent, reading = "sample", light = false,
  settings, native = false, onRaster }: PreviewProps) {
  const ref = useRef<HTMLCanvasElement>(null)
  const repaint = useRef<() => void>(() => {})
  const [failed, fail] = useState(false)
  const kind = (dock ? d.pref.dock_icon : d.pref.tray_icon) ?? d.pref.display_icon ?? d.icon ?? d.kind
  const name = d.pref.alias?.trim() || d.name || d.title
  const surface = native && dock ? d.taskbar?.surface : undefined
  const levels = settings && deviceLevels(d, settings)
  const request = { key: d.key, kind, name, dock, layout, percent, light, reading, surface, levels,
    image: layout.items.some(item => item.kind === "image") ? image : null }
  const trayVersion = useTrayVersion(native && !dock)
  const live = reading === "device" ? d : undefined
  const latest = useRef(request)
  const notify = useRef(onRaster)
  useLayoutEffect(() => { notify.current = onRaster })
  useLayoutEffect(() => {
    latest.current = request
    repaint.current()
  }, [kind, name, d.key, dock, layout, percent, light, request.image, d.historyAt, reading, trayVersion,
    live?.connected, live?.live, live?.holding, live?.level, live?.percent, live?.charging, live?.full, live?.hardwareLow,
    live?.reportedFull, live?.asleep, settings?.language, surface?.dpi, surface?.width, surface?.height,
    levels?.[0], levels?.[1], levels?.[2]])

  useLayoutEffect(() => {
    const canvas = ref.current!
    const context = canvas.getContext("2d")
    let closed = false, busy = false, frame = 0, pending = false
    let physical: ResizeObserverSize | undefined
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
      // Keep the zoomed editing canvas independent of the real raster. The
      // latter can live on a monitor with a different DPI or a narrow taskbar.
      const ratio = devicePixelRatio
      // Use the browser's snapped pixel bounds, including fractional DPI and flex/grid sizing.
      const w = physical?.inlineSize ?? Math.round(canvas.clientWidth * ratio)
      const h = physical?.blockSize ?? Math.round(canvas.clientHeight * ratio)
      const scale = Math.min(1, 2048 / w, 1024 / h)
      const args = { ...sample, width: Math.max(1, Math.round(w * scale)), height: Math.max(1, Math.round(h * scale)),
        nativeDpi: native ? Math.round(96 * ratio) : undefined }
      try {
        const pixels = await call<ArrayBuffer>("preview_icon_layout", { sample: args })
        if (closed || pending) return
        const header = native ? new DataView(pixels) : undefined
        const width = header?.getUint16(0, true) ?? args.width
        const height = header?.getUint16(2, true) ?? args.height
        const bitmap = new ImageData(new Uint8ClampedArray(pixels, native ? 4 : 0), width, height)
        notify.current?.(width, height, ratio)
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
    const observer = new ResizeObserver(([entry]) => {
      physical = entry.devicePixelContentBoxSize?.[0]
      schedule()
    })
    observer.observe(canvas, { box: "device-pixel-content-box" })
    const unwatch = observePixelRatio(() => { physical = undefined; schedule() })
    schedule()
    return () => {
      closed = true
      observer.disconnect()
      unwatch()
      cancelAnimationFrame(frame)
    }
  }, [native])
  return <>
    <canvas ref={ref} aria-hidden className="icon-layout-preview"
      style={{ width: "100%", height: "100%", display: "block", pointerEvents: "none", opacity: failed ? 0 : 1 }} />
    {failed && <span className="icon-layout-error" role="alert">{t("图标预览失败")}</span>}
  </>
}
