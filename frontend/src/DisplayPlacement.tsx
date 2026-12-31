import {
  useId, useLayoutEffect, useRef, useState, useSyncExternalStore, type KeyboardEvent, type PointerEvent,
} from "react"
import { Button, ListBox, Select } from "@heroui/react"
import { Monitor, RefreshCw, RotateCcw } from "lucide-react"
import { t } from "./i18n"
import { call, type Device, type Preference } from "./model"
import { deviceIcon } from "./Devices"
import { useDesignDrag } from "./useDesignDrag"
import { desktopLayout, dockAt, dropAt, inset, matches, nudge, rail, vertical, type Display, type Spot } from "./displayLayout"
import "./DisplayPlacement.css"

// All expanded device panels share one read. Disconnecting a display must
// update every open selector, without changing any device's stored anchor.
const observers = new Set<() => void>()
let list: Display[] | undefined
let interval: number | undefined
let reading = false
let invalidated = false
async function refresh() {
  if (!observers.size || document.hidden) return
  if (reading) {
    invalidated = true
    return
  }
  invalidated = false
  reading = true
  try {
    const result = await call<Display[]>("taskbars").catch(() => undefined)
    // Display enumeration may have started before a hot-plug, or failed
    // while Explorer was recreating its taskbars. Keep the last good layout.
    if (invalidated || !observers.size || !result) return
    const next = result.filter(s => s.width > 0 && s.height > 0)
    if (!next.length && list?.length) return
    if (JSON.stringify(next) === JSON.stringify(list)) return
    list = next
    observers.forEach(notify => notify())
  } finally {
    reading = false
    if (invalidated) void refresh()
  }
}
function subscribe(notify: () => void) {
  observers.add(notify)
  if (observers.size === 1) {
    void refresh()
    window.addEventListener("focus", refresh)
    window.addEventListener("batteryhub-display-layout", refresh)
    document.addEventListener("visibilitychange", refresh)
    interval = window.setInterval(() => { if (!reading) void refresh() }, 5000)
  }
  return () => {
    observers.delete(notify)
    if (!observers.size) {
      window.clearInterval(interval)
      window.removeEventListener("focus", refresh)
      window.removeEventListener("batteryhub-display-layout", refresh)
      document.removeEventListener("visibilitychange", refresh)
      list = undefined
    }
  }
}
const screens = () => list
export function useDisplays() {
  return useSyncExternalStore(subscribe, screens)
}
export const describe = (m: Display) => [
  t("显示器") + " " + m.number, m.primary && t("主屏"), m.width + " × " + m.height,
  Math.round(m.dpi * 100 / 96) + "%",
].filter(Boolean).join(" · ")

type PositionProps = {
  auto?: boolean
  d: Device
  patch: (changes: Partial<Preference>) => void
  disabled?: boolean
  positionDraft?: boolean
}

type MapProps = PositionProps & { displays: Display[]; saved?: Spot }
function DisplayMap({ displays, d, saved, patch, disabled }: MapProps) {
  const bounds = desktopLayout(displays)
  const hint = useId()
  const area = useRef<HTMLDivElement>(null)
  const [preview, show] = useState<Spot>()
  const { drag, begin, cancel } = useDesignDrag<{ x: number; y: number; onIcon: boolean }>(() => show(undefined))
  const active = preview ?? saved
  const selectedDisplay = active && displays.find(s => matches(s, active.dock_position.monitor))
  const Icon = deviceIcon(d)
  useLayoutEffect(() => {
    // Both pointer drags and held arrow keys preview physical coordinates.
    // Never commit an old preview after a DPI, edge or display change.
    if (drag.current) cancel()
    else show(undefined)
  }, [displays, disabled])
  function start(e: PointerEvent<HTMLButtonElement>) {
    if (disabled || !begin(e, {
      x: e.clientX, y: e.clientY, onIcon: !!(e.target as HTMLElement).closest(".placement-marker"),
    })) return
    e.currentTarget.focus({ preventScroll: true })
  }
  function move(e: PointerEvent, finish: boolean) {
    const held = drag.current
    if (!held || held.id !== e.pointerId || !area.current) return
    let target: Spot | undefined
    const tap = Math.hypot(held.x - e.clientX, held.y - e.clientY) < 3
    if (!held.onIcon || !tap) {
      for (let i = 0; i < displays.length; i++) {
        const box = area.current.children[i].getBoundingClientRect()
        const screen = displays[i]
        target = dropAt(screen, e.clientX - box.left, e.clientY - box.top, box.width, box.height)
        if (!target) continue
        // WebView2 UI Automation also activates a button by clicking its
        // centre. Select the taskbar on a tap and only float on a drag.
        if (tap && target.dock_floating) {
          const { x, y } = target.dock_position
          target = dockAt(screen, vertical(screen) ? y : x)
        }
        break
      }
    }
    if (finish) {
      cancel()
      if (target && !disabled) {
        const monitor = target.dock_position.monitor
        const index = displays.findIndex(s => s.monitor === monitor)
        const screen = area.current.children[index]
        if (screen instanceof HTMLElement) screen.focus({ preventScroll: true })
        // Choosing a monitor keeps the arrangement preference. Dragging a
        // floating badge to a precise rail position is a manual drop.
        patch(!tap && d.pref.dock_floating && !target.dock_floating
          ? { ...target, dock_auto: false } : target)
      }
    } else show(target)
  }
  function keys(e: KeyboardEvent, screen: Display) {
    if (e.key === "Escape" && (drag.current || preview)) {
      e.stopPropagation()
      e.preventDefault()
      cancel()
      show(undefined)
      return
    }
    if (disabled || drag.current || !active || !matches(screen, active.dock_position.monitor) ||
        !e.key.startsWith("Arrow")) return
    e.preventDefault()
    e.stopPropagation()
    show(nudge(screen, active, e.key, e.shiftKey ? 500 : 100))
  }
  function releaseKey(e: KeyboardEvent) {
    // Holding an arrow previews every repeat but writes to disk only once.
    if (!preview || drag.current || !e.key.startsWith("Arrow")) return
    if (!disabled) patch(preview)
    show(undefined)
  }
  const center = (fraction: number) => "calc(" + inset + "px + (100% - " + inset * 2 + "px) * " + fraction / 10000 + ")"
  const percent = (fraction: number) => Math.round(fraction / 10) / 10 + "%"
  return <div className="placement-map" role="group" aria-label={t("屏幕布局")}>
    <div className="placement-summary">
      <span className="placement-name"><Icon size={15} /><strong className="truncate">{d.title}</strong></span>
      {selectedDisplay && active && <span className="placement-coords">
        {t("显示器")} {selectedDisplay.number}
        {(active.dock_floating || !vertical(selectedDisplay)) && " · X " + percent(active.dock_position.x)}
        {(active.dock_floating || vertical(selectedDisplay)) && " · Y " + percent(active.dock_position.y)}
      </span>}
    </div>
    <div className="placement-scroll">
      <div className="placement-desktop" ref={area} style={bounds.frame}
        onPointerMove={e => move(e, false)} onPointerUp={e => move(e, true)}
        onPointerCancel={cancel} onLostPointerCapture={cancel}>
        {displays.map((s, i) => {
          const selected = active && s === selectedDisplay
          const current = selected && active.dock_position
          const docked = selected && !active.dock_floating && s.available
          const name = describe(s)
          return <button type="button" className="placement-screen" key={s.monitor}
            data-screen={s.number} data-edge={s.edge} style={bounds.boxes[i]} aria-pressed={!!selected}
            disabled={disabled} title={name} aria-label={name} aria-describedby={hint}
            onPointerDown={start} onKeyDown={e => keys(e, s)} onKeyUp={releaseKey}
            onBlur={() => { if (!drag.current) show(undefined) }} onClick={e => {
              // A pointer was handled on release. Enter and Space have no pointer coordinates.
              if (e.detail === 0) patch(dockAt(s, 5000))
            }}>
            <span className="placement-frame" data-label={current && !docked ? (current.y < 5000 ? "bottom" : "top") : ""}>
              <span className="placement-number">{s.number}{s.primary && <small>{t("主屏")}</small>}</span>
              {s.available && <span className="placement-rail" style={vertical(s) ? { width: rail } : { height: rail }} />}
            </span>
            {current && <span className="placement-marker" data-floating={!docked}
              style={{ left: center(current.x), top: center(current.y) }}><Icon size={15} strokeWidth={2.2} /></span>}
          </button>
        })}
      </div>
    </div>
    <p className="display-caption" id={hint}>{t("单击屏幕切换任务栏。拖到色带停靠，拖到屏幕内悬浮。方向键微调，Esc 取消。")}</p>
  </div>
}

export function Position({ d, patch, disabled, positionDraft, auto }: PositionProps) {
  const displays = useDisplays()
  const { dock_position, dock_floating } = d.pref
  const current = displays?.find(m => dock_position ? matches(m, dock_position.monitor) : m.primary)
  const actual = !positionDraft ? d.taskbar : undefined
  // A temporary fallback belongs to the running window only. Nudging it
  // must not replace the saved display or turn a dock into a floating badge.
  const saved = actual?.position && !actual.temporary ? { dock_position: actual.position, dock_floating: actual.floating } :
    dock_position ? { dock_position, dock_floating: !!dock_floating } :
    current ? dockAt(current, 1000) : undefined
  return <>
    <div className="display-position">
      <div className="display-field">
        <span>{t("任务栏位置")}</span>
        <Button variant="ghost" size="sm" isDisabled={disabled}
          onPress={() => patch({ dock_position: null, dock_floating: false, dock_auto: null })}>
          <RotateCcw size={14} />{t("重置到主屏")}
        </Button>
      </div>
      <div className="flex items-center gap-2">
        <Select className="min-w-0 flex-1" aria-label={t("显示器")} isDisabled={disabled || !displays?.length}
          value={dock_floating ? null : current?.monitor ?? null}
          placeholder={dock_floating && current ? describe(current) : t("显示器")}
          onChange={monitor => {
            const next = displays?.find(s => s.monitor === monitor)
            if (!next) return
            const along = dock_position && !dock_floating && current ?
              (vertical(current) ? dock_position.y : dock_position.x) : 7500
            patch(dockAt(next, along))
          }}>
          <Select.Trigger className="w-full"><Monitor size={15} /><Select.Value /><Select.Indicator /></Select.Trigger>
          <Select.Popover><ListBox>
            {displays?.map(m => {
              const text = describe(m)
              return <ListBox.Item key={m.monitor} id={m.monitor} textValue={text}>
                <span title={text}>{text}</span><ListBox.ItemIndicator />
              </ListBox.Item>
            })}
          </ListBox></Select.Popover>
        </Select>
        <Button size="sm" isIconOnly variant="secondary" isDisabled={disabled}
          aria-label={t("刷新显示器")} onPress={() => void refresh()}>
          <RefreshCw size={15} />
        </Button>
      </div>
      <div className="display-field">
        <p className="display-caption">
          {!displays ? null : !displays.length ? t("无法读取显示器。") :
           dock_position && !current ? t("已保存的显示器未连接。") :
           dock_floating ? t("桌面悬浮") : current?.available === false ? t("此屏幕没有可用任务栏，图标将悬浮显示。") :
           actual?.temporary && actual.floating ? t("任务栏位置暂不可用，已临时悬浮。") :
           current ? t("任务栏停靠") : null}
        </p>
        {current && saved && <Button size="sm" variant="ghost" isDisabled={disabled} onPress={() => {
          const { x, y } = saved.dock_position
          if (dock_floating) patch(dockAt(current, vertical(current) ? y : x))
          else patch({
            dock_position: { monitor: current.monitor, x: vertical(current) ? 5000 : x, y: vertical(current) ? y : 5000 },
            dock_floating: true,
          })
        }}>{t(dock_floating ? "停靠任务栏" : "移到桌面")}</Button>}
      </div>
    </div>
    {!auto && !!displays?.length && <DisplayMap displays={displays} d={d} patch={patch} disabled={disabled} saved={saved} />}
  </>
}
