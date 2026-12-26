import { useEffect, useLayoutEffect, useRef, useState } from "react"
import { Button, Card, SearchField } from "@heroui/react"
import { ChevronRight, Monitor, PencilRuler } from "lucide-react"
import { t } from "./i18n"
import { call, hasDockDesign, type Device, type Settings, type Snapshot } from "./model"
import { deviceIcon } from "./Devices"
import { deviceLevels } from "./thresholds"
import { useDarkMode } from "./useAppTheme"
import { sameDesignData } from "./StudioLayers"
import { IconStudio } from "./IconStudio"
import { deviceId, useSavedDesigns } from "./useIconDesigns"
import type { DeviceFocus } from "./DeviceDisplay"

// Only draw badges on screen. Monitor snapshots also carry transport data,
// so compare just the fields that can change this device's appearance.
function BadgePreview({ d, settings, light }: { d: Device; settings: Settings; light: boolean }) {
  const ref = useRef<HTMLCanvasElement>(null)
  const [failed, fail] = useState(false)
  const p = d.pref
  const floating = d.taskbar?.floating ?? !!p.dock_floating
  const deps = [d.title,d.name,d.kind,d.icon,d.percent,d.charging,d.level,d.inferredFull,d.full,d.hardwareLow,
    d.connected,d.live,d.asleep,d.holding,p.display_icon,p.dock_size ?? settings.dock_size,p.dock_label,
    p.dock_icon,p.dock_color,p.dock_style,p.dock_layout,p.dock_image,deviceLevels(d,settings),
    p.dock_layout?.items.some(l => l.kind === "history") && d.historyAt]
  const previous = useRef(deps)
  const refresh = useRef<() => void>(() => {})
  useLayoutEffect(() => {
    if (!sameDesignData(previous.current, deps)) {
      previous.current = deps
      refresh.current()
    }
  })
  useEffect(() => {
    const canvas = ref.current!
    let closed = false, busy = false, dirty = true, visible = false, lastDpi = 0
    const dpi = () => Math.max(96, Math.min(768, Math.round(devicePixelRatio * 96)))
    async function paint() {
      if (closed || !visible || !dirty || busy) return
      busy = true
      dirty = false
      lastDpi = dpi()
      try {
        const payload = await call<ArrayBuffer>("preview_taskbar_icon", { key: d.key, dpi: lastDpi, light, floating })
        if (closed || dirty) return
        const header = new DataView(payload)
        const width = header.getUint16(0,true), height = header.getUint16(2,true)
        const pixels = new ImageData(new Uint8ClampedArray(payload,4), width, height)
        canvas.width = width
        canvas.height = height
        canvas.style.width = width * 96 / lastDpi + "px"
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
      if (lastDpi !== dpi()) request()
    }
    const observer = new IntersectionObserver(([entry]) => {
      visible = entry.isIntersecting
      if (visible) void paint()
    })
    observer.observe(canvas)
    window.addEventListener("resize",resize)
    return () => {
      closed = true
      observer.disconnect()
      window.removeEventListener("resize",resize)
    }
  }, [d.key, light, floating])
  return <span className="taskbar-preview" data-light={light} aria-hidden>
    <canvas ref={ref} width={28} height={28} style={{ opacity: failed ? 0 : 1 }} />
    {failed && <span>{t("图标预览失败")}</span>}
  </span>
}

export function TaskbarDevices({ snap, names, open }: {
  snap: Snapshot; names: Map<string,string>; open: (target: DeviceFocus) => void
}) {
  const { devices, settings, saveDevice } = useSavedDesigns(snap, true)
  const dark = useDarkMode(settings.dark)
  const available = devices.filter(d => !d.pref.hidden)
  const [query, search] = useState("")
  const term = query.trim().toLowerCase()
  const shown = term ? available.filter(d =>
    [names.get(d.key), d.name, d.via, d.kind].join(" ").toLowerCase().includes(term)) : available
  const [editing, edit] = useState<Device>()
  const live = editing && (available.find(d => d.key === editing.key) ?? editing)
  const choices = available.map(d => ({ id: deviceId(d), label: t("任务栏图标") + " · " + names.get(d.key) }))
  if (live && !choices.some(c => c.id === deviceId(live))) {
    choices.push({ id: deviceId(live), label: t("任务栏图标") + " · " + live.title })
  }
  return <Card className="personal-panel tray-device-links taskbar-devices">
    <div className="taskbar-device-tools">
      <Card.Title className="settings-title flex items-center gap-2">
        <Monitor size={17} aria-hidden />{t("设备外观与位置")}
      </Card.Title>
      {(available.length > 4 || query) && <SearchField aria-label={t("搜索设备")} value={query} onChange={search}>
        <SearchField.Group>
          <SearchField.SearchIcon />
          <SearchField.Input placeholder={t("搜索设备")} />
          <SearchField.ClearButton />
        </SearchField.Group>
      </SearchField>}
    </div>
    <p className="display-caption">{shown.length
      ? t("点击预览设计任务栏图标。保存只修改这台设备的外观，显示位置保持不变。") : t("未找到设备")}</p>
    <div>
      {shown.map(d => {
        const Icon = deviceIcon(d)
        const label = names.get(d.key) ?? d.title
        const location = d.taskbar
          ? t(d.taskbar.floating ? "桌面悬浮" : "任务栏") + " · " + t("显示器") + " " + d.taskbar.display
          : t("当前未显示在任务栏。")
        return <div className="tray-device-link taskbar-device" key={d.key}>
          <Icon size={18} aria-hidden />
          <div className="min-w-0">
            <strong className="block truncate" title={label}>{label}</strong>
            <p className="display-caption">{location}</p>
          </div>
          <Button variant="ghost" className="taskbar-design" data-taskbar-design={d.key}
            aria-label={t("设计任务栏图标") + " · " + label} onPress={() => edit(d)}>
            <BadgePreview d={d} settings={settings} light={!dark} />
            <span><PencilRuler size={14} aria-hidden />{t("设计图标")}</span>
          </Button>
          <Button variant="secondary" size="sm" aria-label={label + " · " + t("位置与大小")}
            onPress={() => open({ key: d.key, panel: "position" })}>
            {t("调整位置")}<ChevronRight size={14} />
          </Button>
        </div>
      })}
    </div>
    {!!shown.length && <p className="display-caption">{t("拖动单个图标可跨屏移动。松开在任务栏上可嵌入，松开在桌面上可悬浮。")}</p>}
    {live && <IconStudio key={live.key} d={live} dock settings={settings} deferred={false}
      targets={{ value: deviceId(live), choices, select: id => {
        const d = available.find(d => deviceId(d) === id)
        if (d) edit(d)
      }, follow: hasDockDesign(live.pref) ? () => saveDevice(deviceId(live), { layout:null, image:null }) : undefined }}
      sources={available.filter(d => d.key !== live.key)}
      names={names}
      onClose={() => edit(undefined)}
      onSave={(layout,image) => saveDevice(deviceId(live), { layout, image })} />}
  </Card>
}
