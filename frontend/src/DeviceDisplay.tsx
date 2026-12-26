import { useEffect, useId, useRef, useState } from "react"
import { Button, ListBox, Select, Switch } from "@heroui/react"
import {
  Battery, Check, ChevronDown, CircleGauge, Layers, Monitor, Moon, MousePointer2, PanelBottom, PencilRuler, RefreshCw, RotateCcw, Unplug,
} from "lucide-react"
import { localizeMessage, t } from "./i18n"
import { CustomIcon, ImageImport } from "./IconImage"
import { IconPreview } from "./IconLayout"
import { IconStudio } from "./IconStudio"
import { ConfirmAction } from "./Feedback"
import { Meter } from "./Levels"
import { call, iconsVisible, type Device, type Preference, type Settings } from "./model"
import { IconPicker } from "./ProfileEditor"
import { deviceIcon } from "./Devices"
import { useDarkMode } from "./useAppTheme"
import "./personalization.css"

type PanelProps = {
  d: Device
  settings: Settings
  patch: (changes: Partial<Preference>) => void
  applyDesign?: (changes: Partial<Preference>) => Promise<void>
  disabled?: boolean
}
type Face = Settings["tray_style"]
type Display = { monitor: string; primary: boolean; available: boolean; width: number; height: number }
export const iconColors = ["#22c55e", "#34d4cf", "#58a6ff", "#9470ff", "#f472b6", "#ffb74d", "#f7f7f7"]
const faces = [
  ["classic", "经典"], ["battery", "彩色电池"], ["ring", "圆环"],
  ["number", "数字"], ["device", "设备图标"], ["glyph", "彩色线稿"],
] as const
const destinations = [
  ["tray", "仅系统托盘"], ["taskbar", "仅任务栏"], ["both", "两处显示"], ["default", "跟随全局"],
] as const
const visibilityRules = [
  { id: "offline", field: "show_offline_icons", icon: Unplug, label: "未连接时", title: "未连接时显示图标" },
  { id: "sleeping", field: "show_sleeping_icons", icon: Moon, label: "休眠时", title: "休眠时显示图标" },
] as const
const visibilityChoices = [["default", "跟随全局"], ["show", "显示"], ["hide", "隐藏"]] as const

export function Options<T extends string>({ value, choices, label, select, disabled }: {
  value: T; choices: readonly (readonly [T, string])[]; label: string; select: (key: T) => void; disabled?: boolean
}) {
  return <div className="mode-buttons" role="group" aria-label={label}>
    {choices.map(([id, text]) => <Button key={id} variant="ghost" size="sm" isDisabled={disabled}
      aria-pressed={id === value} onPress={() => select(id)}>{t(text)}</Button>)}
  </div>
}

export function Placement({ d, disabled, patch }: Pick<PanelProps, "d" | "disabled" | "patch">) {
  return <div className="display-location">
    <Options label={d.title + " · " + t("显示位置")} value={d.pref.display_location ?? "default"}
      choices={destinations} disabled={disabled} select={display_location => patch({ display_location })} />
  </div>
}

export function IconVisibilityDefaults({ settings, change }: {
  settings: Settings; change: (patch: Partial<Settings>) => void
}) {
  return <div className="icon-visibility-defaults">
    {visibilityRules.map(({ id, field, title, icon: Icon }) => (
      <Switch key={field} data-global-icons={id} aria-label={t(title)}
        isSelected={settings[field] ?? true} onChange={value => change({ [field]: value })}>
        <Switch.Content className="w-full">
          <Icon size={16} aria-hidden />
          <span className="flex-1">{t(title)}</span>
          <Switch.Control><Switch.Thumb /></Switch.Control>
        </Switch.Content>
      </Switch>
    ))}
    <p className="display-caption">
      {t("适用于系统托盘、任务栏和桌面悬浮图标。隐藏图标不影响监控，设备重新连接或唤醒后会自动恢复显示。")}
    </p>
  </div>
}

function DeviceVisibility({ d, settings, patch, disabled }: PanelProps) {
  return <div className="device-visibility">
    {visibilityRules.map(({ id, field, label, icon: Icon }) => {
      const value = d.pref[field]
      return <div key={field} data-icon-visibility={id}>
        <div className="visibility-label">
          <Icon size={15} aria-hidden />
          <span>{t(label)}</span>
          <span className="display-caption">{t(settings[field] === false ? "全局隐藏" : "全局显示")}</span>
        </div>
        <Options label={t(label)} value={value == null ? "default" : value ? "show" : "hide"}
          choices={visibilityChoices} disabled={disabled}
          select={mode => patch({ [field]: mode === "default" ? null : mode === "show" })} />
      </div>
    })}
  </div>
}

function Position({ d, patch, disabled }: PanelProps) {
  const [displays, show] = useState<Display[]>([])
  const [retry, refresh] = useState(0)
  const [failed, fail] = useState(false)
  useEffect(() => {
    let closed = false
    fail(false)
    void call<Display[]>("taskbars").then(result => {
      if (closed) return
      show(result || [])
      fail(!result?.length)
    }).catch(() => { if (!closed) fail(true) })
    return () => { closed = true }
  }, [retry])
  const { dock_position, dock_floating } = d.pref
  const current = displays.find(m => dock_position ? m.monitor === dock_position.monitor : m.primary)
  return <div className="display-position">
    <div className="display-field">
      <span>{t("任务栏位置")}</span>
      <Button variant="ghost" size="sm" isDisabled={disabled}
        onPress={() => patch({ dock_position: null, dock_floating: false })}>
        <RotateCcw size={14} />{t("重置到主屏")}
      </Button>
    </div>
    <div className="flex items-center gap-2">
      <Select className="min-w-0 flex-1" aria-label={t("显示器")} isDisabled={disabled || !displays.length}
        value={dock_floating ? null : current?.monitor ?? null} placeholder={t("显示器")}
        onChange={monitor => {
          if (typeof monitor === "string") patch({ dock_position: { monitor, x: 7500, y: 10000 }, dock_floating: false })
        }}>
        <Select.Trigger className="w-full"><Monitor size={15} /><Select.Value /><Select.Indicator /></Select.Trigger>
        <Select.Popover><ListBox>
          {displays.map((m, index) => {
            const text = [t("显示器") + " " + (index + 1), m.primary && t("主屏"), m.width + " × " + m.height].filter(Boolean).join(" · ")
            return <ListBox.Item key={m.monitor} id={m.monitor} textValue={text}>
              <span title={m.monitor}>{text}</span><ListBox.ItemIndicator />
            </ListBox.Item>
          })}
        </ListBox></Select.Popover>
      </Select>
      <Button size="sm" isIconOnly variant="secondary" aria-label={t("刷新显示器")} onPress={() => refresh(v => v + 1)}>
        <RefreshCw size={15} />
      </Button>
    </div>
    <p className="display-caption">
      {failed ? t("无法读取显示器。") :
       dock_position && !current && displays.length ? t("已保存的显示器未连接。") :
       dock_floating ? t("桌面悬浮") : current?.available === false ? t("此屏幕没有可用任务栏，图标将悬浮显示。") :
       d.taskbar?.temporary && d.taskbar.floating ? t("任务栏位置暂不可用，已临时悬浮。") :
       current ? t("任务栏停靠") : null}
    </p>
  </div>
}

// Render from the same native rasterizer as the Windows notification area.
// Use one reference level so a low-battery alert never masks a color choice.
function useSamples(kind: string, color: string, dark: boolean, enabled: boolean) {
  const [samples, setSamples] = useState<Partial<Record<Face, number[]>>>({})
  useEffect(() => {
    if (!enabled) return
    let stopped = false
    const timer = setTimeout(() => {
      void Promise.all(faces.map(async ([style]) => {
        const [pixels] = await call<number[][]>("preview_meters", {
          levels: [20, 10, 5], kind, color, style, percent: 76, light: !dark,
        })
        return [style, pixels] as const
      })).then(data => {
        if (!stopped) setSamples(Object.fromEntries(data))
      }).catch(() => { if (!stopped) setSamples({}) })
    }, 60)
    return () => { stopped = true; clearTimeout(timer) }
  }, [kind, color, dark, enabled])
  return samples
}

function Channel({ dock, ...props }: PanelProps & { dock: boolean }) {
  const { settings, d, patch, disabled } = props
  const [editing, edit] = useState(false)
  const p = d.pref
  const layout = dock ? p.dock_layout : p.tray_layout
  const dark = useDarkMode(settings.dark)
  const base = p.display_icon ?? d.icon ?? d.kind
  const icon = dock ? p.dock_icon : p.tray_icon
  const image = dock ? p.dock_image : p.tray_image
  const kind = icon ?? base
  const style = (dock ? p.dock_style ?? "glyph" : p.tray_style ?? settings.tray_style) || "classic"
  const color = (dock ? p.dock_color ?? "#58a6ff" : p.tray_color ?? settings.tray_color) || iconColors[0]
  const size = p.dock_size ?? settings.dock_size ?? "normal"
  const label = p.dock_label ?? "value"
  const location = p.display_location ?? "default"
  const active = dock ? location === "both" || location === "taskbar" || (location === "default" && settings.dock_enabled)
    : location !== "taskbar"
  const custom = image || (dock ? p.dock_color || p.dock_style || p.dock_icon || p.dock_size || p.dock_label
    : p.tray_color || p.tray_style || p.tray_icon)
  const samples = useSamples(kind, color, dark, !layout)
  const DeviceIcon = deviceIcon({ ...d, pref: { ...p, display_icon: kind } })
  const title = t(dock ? "任务栏图标" : "系统托盘图标")
  const SectionIcon = dock ? PanelBottom : Battery
  function preview(face: Face, side: number) {
    const pixels = samples[face]
    if (pixels) return <Meter pixels={pixels} size={side} />
    if (face === "number") return <b style={{ color }}>76</b>
    const Icon = face === "device" || face === "glyph" ? DeviceIcon : face === "ring" ? CircleGauge : Battery
    return <Icon aria-hidden size={side} color={face === "classic" ? undefined : color} />
  }
  function builtIn(changes: Partial<Preference>) {
    patch(dock ? { ...changes, dock_image: null } : { ...changes, tray_image: null })
  }
  function pickIcon(next?: string) {
    const face = style === "device" || style === "glyph" ? {} :
      dock ? { dock_style: "glyph" as const } : { tray_style: "glyph" as const }
    builtIn(dock ? { ...face, dock_icon: next ?? null } : { ...face, tray_icon: next ?? null })
  }
  function paint(next: string) {
    const face = style !== "classic" ? {} :
      dock ? { dock_style: "battery" as const } : { tray_style: "battery" as const }
    builtIn(dock ? { ...face, dock_color: next } : { ...face, tray_color: next })
  }
  const iconSize = dock ? { compact: 16, normal: 20, large: 24 }[size] : 21
  const reset = () => builtIn(dock ?
    { dock_layout: null, dock_icon: null, dock_style: null, dock_color: null, dock_size: null, dock_label: null } :
    { tray_layout: null, tray_icon: null, tray_style: null, tray_color: null })
  const resetLabel = <><RotateCcw size={14} />{t("恢复默认外观")}</>
  const openLabel = t(dock ? "设计任务栏图标" : "设计托盘图标")
  return <section className="channel-design" data-icon-channel={dock ? "taskbar" : "tray"} aria-label={title}>
    <div className="display-field">
      <strong className="flex items-center gap-2"><SectionIcon size={16} />{title}</strong>
      {layout ? <ConfirmAction title={t("清除这份图层设计？")} accept={t("恢复默认外观")}
        description={d.title + " · " + title} onConfirm={reset} disabled={disabled}>
        <Button variant="ghost" size="sm" isDisabled={disabled}>{resetLabel}</Button>
      </ConfirmAction> : <Button variant="ghost" size="sm" isDisabled={disabled || !custom} onPress={reset}>{resetLabel}</Button>}
    </div>
    {layout ? <div className="channel-result">
      <div className="display-field display-caption">
        <span className="flex items-center gap-1"><Layers size={13} />{t("图层")} · {layout.items.length}</span>
        <span>{t("预览")} · 76%</span>
        <span>{layout.width} × {layout.height}</span>
      </div>
      {[true, false].map(onDark => <div className="channel-backdrop" key={String(onDark)} data-dark={onDark}>
        <div style={{ width: dock ? layout.width : 48, aspectRatio: layout.width / layout.height }}>
          <IconPreview d={d} dock={dock} image={image} layout={layout} percent={76} />
        </div>
      </div>)}
    </div> : <div className="channel-preview" data-size={dock ? size : "normal"}>
      <span className="display-caption">{t("预览")} · 76%</span>
      <div>{image ? <CustomIcon image={image} size={iconSize} /> : preview(style, iconSize)}
        {dock && label === "name" && <span className="truncate">{d.title}</span>}
        {dock && label !== "icon" && <b>76%</b>}
      </div>
    </div>}
    <Button className="channel-open-studio" variant="secondary" isDisabled={disabled} onPress={() => edit(true)}>
      <PencilRuler size={16} />{openLabel}
    </Button>
    {editing && <IconStudio d={d} settings={settings} dock={dock} deferred={!props.applyDesign} onClose={() => edit(false)}
        onSave={async (next, artwork) => {
          const changes = dock ? { dock_layout: next, dock_image: artwork } : { tray_layout: next, tray_image: artwork }
          await (props.applyDesign ?? patch)(changes)
          edit(false)
        }} />}
    {!active && <p className="display-caption">{t(dock ? "当前未显示在任务栏。" : "当前未显示在系统托盘。")}</p>}
    {!layout && <>
    <ImageImport key={[style, kind, color, !!image].join("/")} image={image} disabled={disabled}
      change={value => patch(dock ? { dock_image: value } : { tray_image: value })} />
    <div className="channel-faces" role="group" aria-label={t("图标样式")}>
      {faces.map(([face, name]) => <button key={face} type="button" disabled={disabled}
        aria-pressed={!image && style === face} onClick={() => builtIn(dock ? { dock_style: face } : { tray_style: face })}>
        {preview(face, 23)}<span>{t(name)}</span>
      </button>)}
    </div>
    <div>
      <IconPicker value={image ? "image" : icon ?? undefined} kind={base} change={pickIcon} disabled={!!disabled} />
      {!image && style !== "device" && style !== "glyph" && <p className="display-caption mt-2">
        {t("选择图案时，不支持图案的样式会切换到彩色线稿。")}
      </p>}
    </div>
    <div>
      <div className="display-field">
        <span>{t("图标颜色")}</span>
        <span className="font-mono text-xs text-muted">{color.toUpperCase()}</span>
      </div>
      <div className="tray-swatches mt-1" role="group" aria-label={t("图标颜色")}>
        {iconColors.map(c => <button key={c} type="button" disabled={disabled} aria-label={c}
          aria-pressed={!image && style !== "classic" && color.toLowerCase() === c}
          style={{ background: c }} onClick={() => paint(c)}>
          {!image && style !== "classic" && color.toLowerCase() === c && <Check size={14} color="#14181b" strokeWidth={3} />}
        </button>)}
        <input type="color" disabled={disabled} value={color} aria-label={t("自定义颜色")} title={t("自定义颜色")}
          onChange={e => paint(e.target.value)} />
      </div>
      <p className="display-caption mt-1">{t(style === "classic" ? "为经典样式选色会切换到彩色电池。" : "低电量时使用警示色。")}</p>
    </div>
    </>}
  </section>
}

function DockControls(props: PanelProps) {
  const { d: { pref: p }, patch, disabled } = props
  const label = p.dock_label ?? "value"
  return <div className="dock-controls" data-custom={!!p.dock_layout}>
      {!p.dock_layout && <>
      <div className="display-controls">
        <span>{t("显示内容")}</span>
        <Options label={t("显示内容")} value={label} disabled={disabled}
          choices={[["icon", "仅图标"], ["value", "图标和读数"], ["name", "图标、名称和读数"]]}
          select={dock_label => patch({ dock_label })} />
      </div>
      <div className="display-controls">
        <span>{t("任务栏图标大小")}</span>
        <Options label={t("任务栏图标大小")} value={p.dock_size ?? "default"} disabled={disabled}
          choices={[["default", "默认大小"], ["compact", "紧凑"], ["normal", "标准"], ["large", "大号"]]}
          select={v => patch({ dock_size: v === "default" ? null : v })} />
      </div>
      </>}
      <Position {...props} />
  </div>
}

export function DeviceAppearance({ taskbarFirst, ...props }: PanelProps & { taskbarFirst?: boolean }) {
  return <div className="device-appearance" data-taskbar-first={taskbarFirst}>
    <DeviceVisibility {...props} />
    <div className="display-channels">
      <Channel {...props} dock={false} />
      <Channel {...props} dock />
      <DockControls {...props} />
    </div>
    <p className="display-caption">{t("拖动单个图标可跨屏移动。松开在任务栏上可嵌入，松开在桌面上可悬浮。")}</p>
  </div>
}

export function DeviceRow({ d, settings, inspect, focused, designHover }: {
  d: Device; settings: Settings; inspect: (key: string) => void; focused?: { key: string }
  designHover: (key: string) => void
}) {
  const [open, expand] = useState(!!focused)
  // The device command can resolve one frame before the changed snapshot.
  // Reopening during that gap must edit the design that was just accepted.
  const [saved, remember] = useState<{ before: Preference; after: Preference }>()
  const shown = saved?.before === d.pref ? { ...d, pref: saved.after } : d
  const row = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (!focused) return
    expand(true)
    const frame = requestAnimationFrame(() => row.current?.scrollIntoView({ block: "start" }))
    return () => cancelAnimationFrame(frame)
  }, [focused])
  const [error, setError] = useState("")
  const id = useId()
  const Icon = deviceIcon(d)
  function patch(changes: Partial<Preference>) {
    setError("")
    void call("device", { key: d.key, patch: changes }).catch(e => setError(localizeMessage(e)))
  }
  return <div className="display-device" data-device-placement={d.key} ref={row}>
    <div className="display-row">
      <Button size="sm" variant="ghost" className="display-name" aria-label={d.title} onPress={() => inspect(d.key)}>
        <Icon size={18} className="shrink-0" />
        <span className="grid min-w-0 text-left">
          <span className="truncate" title={d.title}>{d.title}</span>
          {!iconsVisible(shown, settings) ? <span className="display-icons-hidden truncate font-normal text-xs text-muted">
            {t(d.connected ? "休眠" : "未连接")} · {t("图标已隐藏")}
          </span> : d.taskbar && <span className="truncate font-normal text-xs text-muted">
            {t(d.taskbar.floating ? "桌面悬浮" : "任务栏")} · {t("显示器")} {d.taskbar.display}
            {d.taskbar.temporary && " · " + t("临时")}
          </span>}
        </span>
      </Button>
      <Placement d={d} patch={patch} />
      <div className="display-designs">
        <Button size="sm" variant="secondary" className="display-design-toggle" aria-expanded={open}
          aria-controls={id} onPress={() => expand(!open)}>
          <PencilRuler size={14} />{t("独立图标设计")}<ChevronDown size={14} />
        </Button>
        <Button size="sm" variant="ghost" onPress={() => designHover(d.key)}>
          <MousePointer2 size={14} />{t("悬停设计")}
        </Button>
      </div>
    </div>
    {error && <p role="alert" className="text-danger">{error}</p>}
    {open && <div id={id}><DeviceAppearance d={shown} settings={settings} patch={patch} taskbarFirst={!!focused}
      applyDesign={async changes => {
        setError("")
        await call("device", { key: d.key, patch: changes })
        remember({ before: d.pref, after: { ...shown.pref, ...changes } })
      }} /></div>}
  </div>
}
