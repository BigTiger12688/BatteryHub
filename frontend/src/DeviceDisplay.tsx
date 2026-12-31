import { StyleFiles } from "./StyleFiles"
import { deviceFile } from "./styleDocument"
import { useEffect, useId, useRef, useState } from "react"
import { Button, Input, Switch } from "@heroui/react"
import {
  Battery, ChevronDown, CircleGauge, Layers, Moon, MousePointer2, PanelBottom, PencilRuler, RotateCcw, Unplug,
} from "lucide-react"
import { localizeMessage, t } from "./i18n"
import { waitingForSignal } from "./reading"
import { PresetPalette } from "./IconPalette"
import { ImageImport } from "./IconImage"
import { badgeData, InlineSample, NativeBadgePreview } from "./NativeBadgePreview"
import { IconPreview, useIconRaster } from "./IconLayout"
import { activeRule } from "./batteryRules"
import { ruleTitle } from "./BatteryRuleEditor"
import { IconStudio } from "./IconStudio"
import { usePendingAppearance, useSwatch } from "./usePendingAppearance"
import { defaultDeviceTrayStyle, dockAppearance, iconColor, inlineFace, meterFaces, symbolFaces } from "./IconPresets"
import { Position } from "./DisplayPlacement"
import { ConfirmAction } from "./Feedback"
import { Meter, presetSize, symbolPresetSize, previewMeters, usePresetSides, type MeterImage } from "./Levels"
import {
  call, defaultDockAppearance, followSharedTray, hasDockDesign, hasTrayDesign, iconsVisible,
  type Device, type Preference, type Settings,
} from "./model"
import { IconPicker } from "./ProfileEditor"
import { deviceIcon } from "./Devices"
import { useDarkMode } from "./useAppTheme"
import "./personalization.css"

type PanelProps = {
  d: Device
  devices: Device[]
  deviceLabel?: string
  taskbarLight?: boolean | null
  settings: Settings
  patch: (changes: Partial<Preference>) => void
  applyDesign?: (changes: Partial<Preference>) => Promise<void>
  disabled?: boolean
  positionDraft?: boolean
}
type Face = Settings["tray_style"]
export { meterFaces, symbolFaces }
const faces = [...meterFaces, ...symbolFaces]
const usesSymbol = (style: Face | "inline") => style === "inline" || symbolFaces.some(([id]) => id === style)
export const faceHint = (face: Face | "inline") => t(face === "device"
  ? "彩色条越长，剩余电量越多。低电时电量条变色。"
  : face === "glyph" ? "不显示电量条。低电时图标变色，悬停可查看电量。"
  : "低电量时自动改用黄、橙、红三档警示色。")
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

export function OutlineChoice({ rounded, set }: { rounded: boolean; set: (value: boolean) => void }) {
  return <Options label={t("设备图案")} value={rounded ? "round" : "classic"}
    choices={[["round", "圆润线框"], ["classic", "经典线框"]]} select={key => set(key === "round")} />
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

// Render from the same native rasterizer as the Windows notification area.
// Use one reference level so a low-battery alert never masks a color choice.
function useSamples(kind: string, color: string, dark: boolean, enabled: boolean, [low, critical, emergency]: Settings["levels"], dock: boolean, settings: Settings, symbolColor?: string | null, digitColor?: string | null) {
  const { side, symbolSide } = usePresetSides()
  const [samples, setSamples] = useState<Partial<Record<Face, MeterImage>>>({})
  useEffect(() => {
    if (!enabled) return
    let stopped = false
    const timer = setTimeout(() => {
      void Promise.all(faces.map(async ([style]) => {
        const [pixels] = await previewMeters({
          levels: [low, critical, emergency], kind, color, style, dock, symbolColor, digitColor, percent: 76, light: !dark,
          side: !dock && usesSymbol(style) ? symbolSide : side,
        })
        return [style, pixels] as const
      })).then(data => {
        if (!stopped) setSamples(Object.fromEntries(data))
      }).catch(() => { if (!stopped) setSamples({}) })
    }, 60)
    return () => { stopped = true; clearTimeout(timer) }
  }, [kind, color, symbolColor, digitColor, dark, enabled, side, symbolSide, low, critical, emergency, dock, settings.tray_ring_width, settings.tray_rounded_icons, settings.dock_rounded_icons, settings.tray_symbol_weight,
    settings.dock_ring_width, settings.dock_ring_weight, settings.dock_symbol_weight, settings.dock_ring_symbol, settings.dock_ring_track])
  return samples
}

function Channel({ dock, ...props }: PanelProps & { dock: boolean }) {
  const { settings, d, patch, disabled } = props
  const [editing, edit] = useState(false)
  const p = d.pref
  const inherited = !dock && !hasTrayDesign(p) && !!settings.device_tray_layout
  const layout = dock ? p.dock_layout : inherited ? settings.device_tray_layout : p.tray_layout
  const rule = activeRule(layout?.rules, d)
  const shown = rule?.design ?? layout
  const dark = useDarkMode(settings.dark)
  const base = p.display_icon ?? d.icon ?? d.kind
  const icon = dock ? p.dock_icon : p.tray_icon
  const image = dock ? p.dock_image : inherited ? settings.device_tray_image : p.tray_image
  const kind = icon ?? base
  const style = (dock ? dockAppearance(settings, p).style : p.tray_style ?? settings.device_tray_style) || defaultDeviceTrayStyle
  const taskbar = dockAppearance(settings, p)
  const symbolColor = dock ? taskbar.symbolColor : p.tray_symbol_color ?? settings.device_tray_symbol_color
  const digitColor = dock ? taskbar.digitColor : p.tray_digit_color ?? settings.device_tray_digit_color
  const light = props.taskbarLight ?? !dark
  const baseColor = dock && style === "inline" && !p.dock_color && (p.dock_style || !settings.dock_default_color)
    ? (light ? "#19212d" : "#f8faff") : iconColor(d, settings, dock) || "#58a6ff"
  const [color, swatch, flush] = useSwatch(baseColor, paint)
  const size = p.dock_size ?? settings.dock_size ?? "normal"
  const [raster, onRaster] = useIconRaster()
  const target = props.positionDraft ? { ...d, taskbar: undefined } : d
  const floating = props.positionDraft ? !!p.dock_floating : d.taskbar?.floating ?? !!p.dock_floating
  // Only the active channel is sent. The editor may have unsaved changes
  // to the other channel, including a large custom image or layered design.
  const draft = {
    alias: p.alias, display_icon: p.display_icon, levels: p.levels,
    ...dock ? {
      dock_symbol_color:p.dock_symbol_color, dock_digit_color:p.dock_digit_color,
      dock_style: p.dock_style, dock_color: color === baseColor ? p.dock_color : color, dock_icon: p.dock_icon,
      dock_image: p.dock_image, dock_size: p.dock_size, dock_label: p.dock_label, dock_tag: p.dock_tag,
    } : {
      tray_symbol_color:p.tray_symbol_color, tray_digit_color:p.tray_digit_color,
      tray_style: p.tray_style, tray_color: color === baseColor ? p.tray_color : color,
      tray_icon: p.tray_icon, tray_image: p.tray_image,
    },
  }
  const colorTitle = t(image || inherited ? "图标颜色"
    : style === "halo" ? "电量环颜色" : style === "device" || style === "inline" ? "电量条颜色" : "图标颜色")
  const location = p.display_location ?? "default"
  const active = dock ? location === "both" || location === "taskbar" || (location === "default" && settings.dock_enabled)
    : location !== "taskbar"
  const custom = dock ? hasDockDesign(p) : hasTrayDesign(p)
  const samples = useSamples(kind, color, !light, !layout || inherited, p.levels ?? settings.levels, dock, settings, symbolColor, digitColor)
  const DeviceIcon = deviceIcon({ ...d, pref: { ...p, display_icon: kind } })
  const title = t(dock ? "任务栏图标" : "系统托盘图标")
  const SectionIcon = dock ? PanelBottom : Battery
  function preview(face: Face, side: number) {
    const pixels = samples[face]
    if (pixels) return <Meter pixels={pixels} size={side} />
    if (face === "number") return <b style={{ color }}>76</b>
    const Icon = usesSymbol(face) ? DeviceIcon : face === "ring" ? CircleGauge : Battery
    return <Icon aria-hidden size={side} color={face === "classic" ? undefined : color} />
  }
  function builtIn(changes: Partial<Preference>) {
    patch(dock ? { ...changes, dock_image: null } : { ...changes, tray_image: null })
  }
  function pickIcon(next?: string) {
    const face = usesSymbol(style) ? {} :
      dock ? { dock_style: "glyph" as const } : { tray_style: "glyph" as const }
    builtIn(dock ? { ...face, dock_icon: next ?? null } : { ...face, tray_icon: next ?? null })
  }
  function paint(next: string) {
    const face = style !== "classic" ? {} :
      dock ? { dock_style: "battery" as const } : { tray_style: "battery" as const }
    builtIn(dock ? { ...face, dock_color: next } : { ...face, tray_color: next })
  }
  const reset = () => patch(dock ? defaultDockAppearance : followSharedTray)
  const resetLabel = <><RotateCcw size={14} />{t("恢复默认外观")}</>
  const openLabel = t(dock ? "设计任务栏图标" : "设计托盘图标")
  return <section className="channel-design" data-icon-channel={dock ? "taskbar" : "tray"} aria-label={title}>
    <div className="display-field">
      <strong className="flex items-center gap-2"><SectionIcon size={16} />{title}</strong>
      {inherited ? <span className="display-caption">{t("跟随通用")}</span>
        : layout ? <ConfirmAction title={t("清除这份图层设计？")} accept={t("恢复默认外观")}
        description={d.title + " · " + title} onConfirm={reset} disabled={disabled}>
        <Button variant="ghost" size="sm" isDisabled={disabled}>{resetLabel}</Button>
      </ConfirmAction> : <Button variant="ghost" size="sm" isDisabled={disabled || !custom} onPress={reset}>{resetLabel}</Button>}
    </div>
    {layout && shown ? <div className="channel-result">
      <div className="display-field display-caption">
        <span className="flex items-center gap-1"><Layers size={13} />{t("图层")} · {shown.items.length}</span>
        <span>{layout.rules?.length ? ruleTitle(rule?.condition) : t("预览") + " · 76%"}</span>
        <span>{shown.width} × {shown.height}</span>
      </div>
      {[true, false].map(onDark => <div className="channel-backdrop" key={String(onDark)} data-dark={onDark}>
        <div style={{ width: dock ? (raster ? raster.width / raster.ratio : shown.width) : 48,
          aspectRatio: raster ? raster.width / raster.height : shown.width / shown.height }}>
          <IconPreview d={target} dock={dock} settings={settings} native={dock} onRaster={dock ? onRaster : undefined}
            image={rule ? rule.image : image} layout={shown} percent={76}
            reading={layout.rules?.length ? "device" : "sample"} light={!onDark} />
        </div>
      </div>)}
    </div> : <div className="channel-preview" data-size={dock ? size : "normal"}>
      <span className="display-caption">{dock ? t("预览") : t("托盘预览")}</span>
      <span className="taskbar-preview max-w-full px-3" data-light={light}
        role="img" aria-label={title + " · " + d.title}>
        <NativeBadgePreview command="preview_taskbar_icon"
          data={[dark, ...badgeData(d, settings), settings.device_tray_style, settings.device_tray_color]}
          args={{ key: d.key, light, floating, tray: !dock, draft,
            surface: dock && !props.positionDraft ? d.taskbar?.surface : undefined }} />
      </span>
    </div>}
    <Button className="channel-open-studio" variant="secondary" isDisabled={disabled} onPress={() => edit(true)}>
      <PencilRuler size={16} />{openLabel}
    </Button>
    {editing && <IconStudio d={inherited ? { ...target, pref: { ...p, tray_layout: layout, tray_image: image } } : target}
        taskbarLight={light}
        sources={props.devices.map(device=>device.key === d.key ? d : device)}
        channelTitle={props.deviceLabel ? title + " · " + props.deviceLabel : undefined}
        settings={settings} dock={dock} deferred={!props.applyDesign} onClose={() => edit(false)}
        onSave={async (next, artwork) => {
          const changes = dock ? { dock_layout: next, dock_image: artwork } : { tray_layout: next, tray_image: artwork }
          await (props.applyDesign ?? patch)(changes)
        }} />}
    {!active && <p className="display-caption">{t(dock ? "当前未显示在任务栏。" : "当前未显示在系统托盘。")}</p>}
    {active && !dock && settings.tray_mode !== "device" && <p className="display-caption">
      {t("当前使用合并图标。这份设计会在切换到每台设备一个图标后生效。")}
    </p>}
    {(!layout || inherited) && <>
    <ImageImport key={[style, kind, color, !!image].join("/")} image={inherited ? null : image} disabled={disabled}
      change={value => patch(dock ? { dock_image: value } : { tray_image: value })} />
    <div className="channel-faces" role="group" aria-label={t("图标样式")}>
      {dock && <Button className="inline-level-face" variant="ghost" isDisabled={disabled}
        aria-pressed={!image && style === "inline"} onPress={() => builtIn({dock_style:"inline",
          ...(taskbar.label === "icon" && {dock_label:"value"})})}>
        <InlineSample kind={kind} percent={76} light={light} color={p.dock_color} symbolColor={symbolColor}
          digitColor={digitColor} metrics={[settings.dock_symbol_weight,settings.dock_rounded_icons,settings.levels]} />
        <span>{t(inlineFace[1])}</span>
      </Button>}
      {faces.map(([face, name]) => <button key={face} type="button" disabled={disabled}
        title={usesSymbol(face) ? faceHint(face) : undefined}
        aria-pressed={!inherited && !image && style === face} onClick={() => builtIn(dock ? { dock_style: face } : { tray_style: face })}>
        {preview(face, !dock && usesSymbol(face) ? symbolPresetSize : presetSize)}<span>{t(name)}</span>
      </button>)}
    </div>
    <div>
      <IconPicker value={image ? "image" : icon ?? undefined} kind={base} change={pickIcon} disabled={!!disabled} />
      {!image && !usesSymbol(style) && <p className="display-caption mt-2">
        {t("选择设备图案后，将自动切换到“仅彩色图标”。")}
      </p>}
    </div>
    <div>
      <PresetPalette key={style} style={image ? "image" : style} light={light} showDigits={dock && taskbar.label !== "icon"}
        symbolColor={symbolColor} digitColor={digitColor}
        inheritedSymbol={!!symbolColor && !(dock ? p.dock_symbol_color : p.tray_symbol_color)}
        inheritedDigits={!!digitColor && !(dock ? p.dock_digit_color : p.tray_digit_color)}
        setSymbol={ink => builtIn(dock ? {dock_symbol_color:ink} : {tray_symbol_color:ink})}
        setDigits={ink => patch(dock ? {dock_digit_color:ink} : {tray_digit_color:ink})}
        label={colorTitle} color={color} paint={swatch} flush={flush} disabled={disabled}
        active={!image && style !== "classic"} immediate={!props.applyDesign} />
      <p className="display-caption mt-1">{!image && !inherited && usesSymbol(style)
        ? faceHint(style) : t(style === "classic" ? "为经典样式选色会切换到彩色电池。" : "低电量时使用警示色。")}</p>
    </div>
    </>}
  </section>
}

function TaskbarTag({ d, disabled, patch }: PanelProps) {
  const id = useId()
  const [invalid, setInvalid] = useState(false)
  const save = (text: string) => {
    const rejected = !/^[a-zA-Z0-9]{0,3}$/.test(text)
    setInvalid(rejected)
    if (!rejected && text !== (d.pref.dock_tag ?? "")) patch({ dock_tag: text || null })
  }
  return <div className="flex flex-wrap items-center justify-between gap-2">
    <label htmlFor={id} className="min-w-0 flex-1">{t("任务栏短标签")}</label>
    <Input id={id} className="w-28 text-center" disabled={disabled} autoComplete="off"
      placeholder={d.pref.dock_tag ? t("自动识别") : d.dockTag || t("自动识别")}
      aria-describedby={id+"-hint"} value={d.pref.dock_tag ?? ""} maxLength={3}
      autoCapitalize="none" spellCheck={false} aria-invalid={invalid}
      onPaste={e => {
        const input=e.currentTarget
        const text=e.clipboardData.getData("text")
        if (!/^[a-zA-Z0-9]+$/.test(text) || input.value.length + text.length -
          ((input.selectionEnd ?? 0) - (input.selectionStart ?? 0)) > 3) {
          e.preventDefault()
          setInvalid(true)
        }
      }}
      onBlur={()=>setInvalid(false)} onChange={e => save(e.currentTarget.value)} />
    <p className={invalid ? "basis-full text-xs text-danger" : "display-caption basis-full"} id={id+"-hint"}>{t("最多 3 个英文字母或数字，留空自动识别。")}</p>
  </div>
}

function DockControls(props: PanelProps) {
  const { d: { pref: p }, patch, disabled } = props
  const label = dockAppearance(props.settings, p).label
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
      {!p.dock_floating && <div className="display-controls">
        <span>{t("自动排列")}</span>
        <Options label={t("自动排列")} disabled={disabled}
          value={p.dock_auto == null ? "default" : p.dock_auto ? "auto" : "manual"}
          choices={[["default", "默认"], ["auto", "已启用"], ["manual", "已停用"]]}
          select={v => patch({ dock_auto: v === "default" ? null : v === "auto" })} />
      </div>}
      <Position {...props} auto={!p.dock_floating && (p.dock_auto ?? !!props.settings.dock_auto)} />
  </div>
}

export type DevicePanel = "tray" | "taskbar" | "position" | "visibility"
export type DeviceFocus = { key: string; panel?: DevicePanel }

export function DeviceAppearance({ focused, ...props }: PanelProps & { focused?: DeviceFocus }) {
  const { d, settings, disabled } = props
  const [panel, setPanel] = useState<DevicePanel>(() => focused?.panel ??
    (d.pref.display_location === "taskbar" ? "taskbar" : "tray"))
  useEffect(() => { if (focused?.panel) setPanel(focused.panel) }, [focused])
  const taskbar = d.pref.display_location ?? "default"
  const previousLocation = useRef(taskbar)
  useEffect(() => {
    if (previousLocation.current !== taskbar) {
      previousLocation.current = taskbar
      setPanel(current => {
        if (current === "tray" && taskbar === "taskbar") return "taskbar"
        if (current === "taskbar" && taskbar === "tray") return "tray"
        return current
      })
    }
  }, [taskbar])
  const inactive = taskbar === "tray" || (taskbar === "default" && !settings.dock_enabled)
  const label = props.deviceLabel ?? d.title
  return <div className="device-appearance" data-device-panel={panel}>
    <div className="device-section-bar">
      <strong title={label} className="truncate">{label}</strong>
      {(panel==="tray" || panel==="taskbar") &&
        <StyleFiles kind={"device-"+panel} key={d.key+":"+panel} data={d.pref} parse={v=>deviceFile(v,panel)}
          compact disabled={disabled} editor={!props.applyDesign}
          apply={async patch=>{ await (props.applyDesign ?? props.patch)(patch) }} />}
      <Options label={label + " · " + t("独立图标设计")} value={panel} disabled={disabled}
        choices={[["tray","托盘外观"],["taskbar","任务栏外观"],["position","位置与大小"],["visibility","休眠与离线"]]}
        select={setPanel} />
    </div>
    {panel === "tray" && <Channel key="tray" {...props} dock={false} />}
    {panel === "taskbar" && <>
      {!d.pref.dock_layout && !d.pref.dock_image && <TaskbarTag key={d.key} {...props} />}
      <Channel key="taskbar" {...props} dock />
    </>}
    {panel === "position" && <>
      {inactive && <p className="display-caption">{t("当前未显示在任务栏。")}</p>}
      <DockControls {...props} />
    </>}
    {panel === "visibility" && <DeviceVisibility {...props} />}
  </div>
}

function positionKey(pref: Partial<Preference>) {
  const point = pref.dock_position
  return JSON.stringify([point?.monitor, point?.x, point?.y, !!pref.dock_floating])
}

export function DeviceRow({ d, devices, label = d.title, settings, taskbarLight, inspect, focused, expand, designHover }: {
  devices: Device[]
  taskbarLight?: boolean | null
  d: Device; label?: string; settings: Settings; inspect: (key: string) => void; focused?: DeviceFocus
  expand: (focus?: DeviceFocus) => void
  designHover: (key: string) => void
}) {
  const open = !!focused
  // The device command can resolve one frame before the changed snapshot.
  // Reopening during that gap must edit the design that was just accepted.
  const [saved, remember] = useState<{ before: Preference; after: Preference }>()
  const [appearance, stage] = usePendingAppearance(d.pref)
  const shown = saved?.before === d.pref ? { ...d, pref: saved.after }
    : appearance === d.pref ? d : { ...d, pref: appearance }
  // Several arrow presses may arrive before the native snapshot catches up.
  // Preserve the latest requested coordinate across intermediate readings.
  const [move, setMove] = useState<{ patch: Partial<Preference>; previous: Set<string> }>()
  const position = move ? positionKey(d.pref) : ""
  const pending = move && position !== positionKey(move.patch) && move.previous.has(position)
  // A new position from a native drag supersedes the map immediately, even
  // if it happened before the renderer saw the previous write acknowledged.
  useEffect(() => { if (move && !pending) setMove(undefined) }, [move, pending])
  const preview = pending ? { ...shown, pref: { ...shown.pref, ...move.patch } } : shown
  const row = useRef<HTMLDivElement>(null)
  useEffect(() => {
    if (!focused) return
    const frame = requestAnimationFrame(() => row.current?.scrollIntoView({ block: "start" }))
    return () => cancelAnimationFrame(frame)
  }, [focused])
  const [error, setError] = useState("")
  const id = useId()
  const Icon = deviceIcon(d)
  const location = d.pref.display_location ?? "default"
  const bar = location === "taskbar" || location === "both" || (location === "default" && settings.dock_enabled)
  const where = [
    location !== "taskbar" && t(settings.tray_mode === "device" ? "系统托盘" : "合并图标"),
    bar && t(d.taskbar?.floating ? "桌面悬浮" : "任务栏"),
    bar && d.taskbar && t("显示器") + " " + d.taskbar.display,
    bar && d.taskbar?.temporary && t("临时"),
  ].filter(Boolean).join(" · ")
  function patch(changes: Partial<Preference>) {
    setError("")
    if ("dock_position" in changes) {
      const previous = new Set(pending ? move.previous : undefined)
      previous.add(positionKey(d.pref))
      if (pending) previous.add(positionKey(move.patch))
      setMove({ patch: changes, previous })
    }
    const rollback = "dock_position" in changes || "dock_floating" in changes ? undefined : stage(changes)
    void call("device", { key: d.key, patch: changes }).catch(e => {
      rollback?.()
      setMove(request => request?.patch === changes ? undefined : request)
      setError(localizeMessage(e))
    })
  }
  return <div className="display-device" data-device-placement={d.key} ref={row}>
    <div className="display-row">
      <Button size="sm" variant="ghost" className="display-name" aria-label={label} onPress={() => inspect(d.key)}>
        <Icon size={18} className="shrink-0" />
        <span className="grid min-w-0 text-left">
          <span className="truncate" title={label}>{label}</span>
          {!iconsVisible(shown, settings) ? <span className="display-icons-hidden truncate font-normal text-xs text-muted">
            {t(waitingForSignal(d) ? "等待设备连接" : d.connected ? "休眠" : "未连接")} · {t("图标已隐藏")}
          </span> : <span className="truncate font-normal text-xs text-muted" title={where}>{where}</span>}
        </span>
      </Button>
      <Button size="sm" variant="secondary" className="display-design-toggle" aria-expanded={open}
        aria-label={label + " · " + t("设置此设备")} aria-controls={id}
        onPress={() => expand(open ? undefined : { key: d.key })}>
        <PencilRuler size={14} />{t("设置此设备")}<ChevronDown size={14} />
      </Button>
    </div>
    {error && <p role="alert" className="text-danger">{error}</p>}
    {open && <div id={id}>
      <div className="device-destination">
        <strong>{t("显示位置")}</strong>
        <Placement d={d} patch={patch} />
        <Button size="sm" variant="ghost" onPress={() => designHover(d.key)}>
          <MousePointer2 size={14} />{t("悬停设计")}
        </Button>
      </div>
      <DeviceAppearance d={preview} devices={devices} deviceLabel={label} settings={settings} patch={patch} focused={focused}
      taskbarLight={taskbarLight} positionDraft={preview !== shown}
      applyDesign={async changes => {
        setError("")
        await call("device", { key: d.key, patch: changes })
        remember({ before: d.pref, after: { ...shown.pref, ...changes } })
      }} /></div>}
  </div>
}
