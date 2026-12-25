import { useRef, type PointerEvent } from "react"
import { GripVertical, Zap, Battery } from "lucide-react"
import { deviceIcon, status } from "./Devices"
import { usePopupSnapshot } from "./TrayPreview"
import { action, call } from "./model"
import { t } from "./i18n"
import { deviceLevels } from "./thresholds"
import { formatReading, lowReading } from "./reading"
import "./desk-bar.css"

export function DeskBar() {
  const snap = usePopupSnapshot("desk-bar")
  const drag = useRef<{x: number; y: number; id: number; frame: number} | null>(null)
  if (!snap) return null
  // The native snapshot uses the same device routing as the window size.
  const devices = snap.devices
  function move(event: PointerEvent, finish = false) {
    const point = drag.current
    if (!point || point.id !== event.pointerId) return
    const send = () => {
      point.frame = 0
      void call("move_bar", { x: point.x, y: point.y, finish })
    }
    if (finish) {
      cancelAnimationFrame(point.frame)
      drag.current = null
      send()
    } else if (!point.frame) point.frame = requestAnimationFrame(send)
  }
  return (
    <div className="desk-bar" data-size={snap.settings.dock_size}
      onContextMenu={() => void action("settings")}>
      <div className="desk-grip" title={t("拖动到任务栏或其他屏幕")}
        onPointerDown={e => {
          if (e.button !== 0 || drag.current) return
          e.currentTarget.setPointerCapture(e.pointerId)
          drag.current = { x: e.clientX, y: e.clientY, id: e.pointerId, frame: 0 }
        }}
        onPointerMove={e => move(e)} onPointerUp={e => move(e, true)}
        onPointerCancel={e => move(e, true)} onLostPointerCapture={e => move(e, true)}>
        <GripVertical size={15} />
      </div>
      <div className="desk-devices" onWheel={e => { e.currentTarget.scrollLeft += e.deltaY }}>
        {devices.map(d => {
          const Icon = deviceIcon(d)
          const levels = deviceLevels(d, snap.settings)
          const label = d.live ? formatReading(d) : status(d, levels, true)
          const low = d.live && !d.charging && (d.hardwareLow || lowReading(d, levels[0]))
          return <button key={d.key} title={d.title + " · " + label} aria-label={d.title + " · " + label}
            data-status={!d.live || !!d.level || undefined}
            className={low ? "text-danger" : d.live ? "" : "text-muted"}
            onClick={() => void action("inspect", { key: d.key })}>
            <span className="desk-symbol">
              <Icon size="1.2em" className={low || !d.live ? "" : "text-accent"} />
              {d.charging && d.live && <Zap size="0.83em" fill="currentColor" />}
            </span>
            <span>{label}</span>
          </button>
        })}
        {!devices.length && <button title={t("没有在线设备")} onClick={() => void action("open")}><Battery size={16} /> —</button>}
      </div>
    </div>
  )
}
