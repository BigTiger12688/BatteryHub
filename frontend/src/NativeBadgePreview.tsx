import { useEffect, useLayoutEffect, useRef, useState } from "react"
import { t } from "./i18n"
import { call, type Device, type Settings } from "./model"
import { deviceLevels } from "./thresholds"
import { sameDesignData } from "./StudioLayers"
import { activeRule } from "./batteryRules"
import { observePixelRatio, useTrayVersion } from "./pixelRatio"

// Only draw badges on screen. Track the fields that affect the native renderer.
export function badgeData(d: Device, settings: Settings) {
  const p = d.pref
  const layout = activeRule(p.dock_layout?.rules, d)?.design ?? p.dock_layout
  return [d.dockTag,p.dock_tag,settings.dock_distinguish,d.title,d.name,d.kind,d.icon,d.percent,d.charging,d.level,d.inferredFull,d.full,d.hardwareLow,
    d.connected,d.live,d.asleep,d.holding,p.display_icon,p.dock_size ?? settings.dock_size,p.dock_label,
    p.tray_style,p.tray_icon,p.tray_color,p.tray_symbol_color,p.tray_digit_color,p.dock_symbol_color,p.dock_digit_color,
    settings.dock_default_symbol_color,settings.dock_default_digit_color,settings.device_tray_symbol_color,settings.device_tray_digit_color,
    p.dock_icon,p.dock_color,p.dock_style,p.dock_layout,p.dock_image,deviceLevels(d,settings),
    settings.dock_default_style,settings.dock_default_color,settings.dock_default_label,
    settings.dock_halo,settings.dock_icon_size,settings.dock_symbol_weight,settings.tray_rounded_icons, settings.dock_rounded_icons, settings.tray_symbol_weight,settings.tray_ring_width,settings.dock_ring_width, settings.dock_ring_weight,settings.dock_ring_symbol,settings.dock_ring_track,
    d.reportedFull,settings.language,settings.dark,settings.theme_dark,settings.theme_light,
    layout?.items.some(l => l.kind === "history") && d.historyAt]
}

type Props = {
  command: "preview_taskbar_icon" | "preview_game_overlay" | "preview_island"
  args?: Record<string, unknown>
  data: unknown[]
}

export function InlineSample({kind,percent,light,color,symbolColor,digitColor,metrics}: {
  kind:string; percent:number; light:boolean; color?:string | null; symbolColor?:string | null; digitColor?:string | null; metrics:unknown[]
}) {
  return <NativeBadgePreview command="preview_taskbar_icon" data={metrics}
    args={{ key:"", light, floating:false, sample:[kind,percent], draft:{dock_style:"inline",dock_label:"value",
      dock_color:color, dock_symbol_color:symbolColor, dock_digit_color:digitColor} }} />
}

export function NativeBadgePreview({ command, args, data }: Props) {
  const ref = useRef<HTMLCanvasElement>(null)
  const [failed, fail] = useState(false)
  const trayVersion = useTrayVersion(command === "preview_taskbar_icon" && args?.tray === true)
  const deps = [data, args, trayVersion]
  const params = useRef(args)
  const previous = useRef(deps)
  const refresh = useRef<() => void>(() => {})
  useLayoutEffect(() => {
    params.current = args
    if (!sameDesignData(previous.current, deps)) {
      previous.current = deps
      refresh.current()
    }
  })
  useEffect(() => {
    const canvas = ref.current!
    const host = command === "preview_game_overlay" ? canvas.closest<HTMLElement>(".game-stage") : null
    let lastWidth = 0
    const available = () => {
      if (!host) return 0
      const css = getComputedStyle(host)
      return Math.max(128, Math.floor((host.clientWidth - parseFloat(css.paddingLeft) - parseFloat(css.paddingRight)) * dpi() / 96))
    }
    let closed = false, busy = false, dirty = true, visible = false, lastDpi = 0
    const dpi = () => Math.max(96, Math.min(768, Math.round(devicePixelRatio * 96)))
    async function paint() {
      if (closed || !visible || !dirty || busy) return
      busy = true
      dirty = false
      lastDpi = dpi()
      lastWidth = available()
      try {
        const payload = await call<ArrayBuffer>(command,
          { ...params.current, dpi: lastDpi, ...(host && { width: lastWidth }) })
        if (closed || dirty) return
        const header = new DataView(payload)
        const width = header.getUint16(0,true), height = header.getUint16(2,true)
        const pixels = new ImageData(new Uint8ClampedArray(payload,4), width, height)
        canvas.width = width
        canvas.height = height
        // Native bytes are physical pixels. Scale both axes via the canvas
        // aspect ratio even when the surrounding preview limits its width.
        const logicalWidth = width / devicePixelRatio
        canvas.style.width = logicalWidth + "px"
        canvas.style.setProperty("--preview-width", logicalWidth + "px")
        canvas.style.height = "auto"
        canvas.style.aspectRatio = width + " / " + height
        // A capped height alone leaves a wide invisible box on tall lists.
        // The position picker must anchor the visible pixels, including at 0% and 100%.
        canvas.style.setProperty("--preview-ratio", String(width / height))
        canvas.getContext("2d")!.putImageData(pixels,0,0)
        fail(false)
      } catch {
        if (!closed && !dirty) fail(true)
      } finally {
        busy = false
        if (dirty) void paint()
      }
    }
    const request = () => { dirty = true; void paint() }
    refresh.current = request
    function resize() {
      if (lastDpi !== dpi() || lastWidth !== available()) request()
    }
    const bounds = host && new ResizeObserver(resize)
    if (host) bounds?.observe(host)
    const observer = new IntersectionObserver(([entry]) => {
      visible = entry.isIntersecting
      if (visible) void paint()
    })
    observer.observe(canvas)
    const unwatch = observePixelRatio(resize)
    return () => {
      closed = true
      bounds?.disconnect()
      observer.disconnect()
      unwatch()
    }
  }, [command])
  return <>
    <canvas ref={ref} width={28} height={28} style={{ opacity: failed ? 0 : 1 }} />
    {failed && <span>{t("图标预览失败")}</span>}
  </>
}
