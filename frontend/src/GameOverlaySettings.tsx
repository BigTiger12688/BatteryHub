import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react"
import { Button, Card, Label, ListBox, Select, Slider, Switch, Tabs } from "@heroui/react"
import {
  BatteryCharging, Download, RefreshCw, Check, CircleDot, Clock3, Eye, Keyboard, Monitor, Move, Scan,
  Palette, RotateCcw, SlidersHorizontal, X, type LucideIcon,
} from "lucide-react"
import { localizeMessage, t } from "./i18n"
import { call, type Device, type GameOverlay, type Settings, type Snapshot } from "./model"
import { Options } from "./DeviceDisplay"
import { DeviceSearch } from "./DeviceSearch"
import { designNames } from "./designNames"
import { deviceMatcher } from "./deviceMatcher"
import { deviceIcon } from "./Devices"
import { useDarkMode } from "./useAppTheme"
import { describe, useDisplays } from "./DisplayPlacement"
import { matches } from "./displayLayout"
import { badgeData, NativeBadgePreview } from "./NativeBadgePreview"
import { cellName, iconReading } from "./reading"
import { stages } from "./thresholds"
import { usePendingAppearance, useSwatch } from "./usePendingAppearance"
import "./game-overlay.css"

const defaults: GameOverlay = {
  backend: "auto", enabled: false, mode: "always", style: "compact", vertical: false, opacity: 92,
  appearance: "theme", background: "#1B1B1B", foreground: "#FFFFFF",
  edge: true, edge_length: 72, edge_thickness: 4, edge_side: "top", edge_offset: 5000,
  edge_monitors: null, edge_devices: null, edge_colors: ["#FFD935", "#FF8C2D", "#FF4C5B"],
  scale: 100, monitor: "", x: 9850, y: 200, devices: null, shortcut: null, seconds: 6,
}
type Patch = (p: Partial<GameOverlay>) => void
type Pane = { c: GameOverlay; patch: Patch }
const severities = ["low", "critical", "emergency"] as const
type Severity = typeof severities[number]
type Action = "preview" | "place" | "cancel" | "retry" | `signal-${Severity}`

export function SliderControl({ label, min, max, value, step = 1, unit = "%", onCommit }: {
  label: string; min: number; max: number; value: number; step?: number; unit?: string
  onCommit: (value: number) => void
}) {
  const [drag, setDrag] = useState<number>()
  return <Slider className="game-slider" value={drag ?? value} minValue={min} maxValue={max}
    step={step} aria-label={label} onChange={n => { if (typeof n === "number") setDrag(n) }}
    onChangeEnd={n => {
      setDrag(undefined)
      if (typeof n === "number" && value !== n) onCommit(n)
    }}>
    <Label>{label}</Label><Slider.Output>{({ state }) => state.values[0] + unit}</Slider.Output>
    <Slider.Track><Slider.Fill /><Slider.Thumb /></Slider.Track>
  </Slider>
}

export function Choose({ label, value, choices, set, icon: Icon }: {
  label: string; value: string; choices: [string, string][]; set: (id: string) => void; icon?: LucideIcon
}) {
  return <Select aria-label={label} value={value} onChange={v => { if (typeof v === "string") set(v) }}>
    <Select.Trigger className="w-full">
      {Icon && <Icon size={16} aria-hidden />}<Select.Value /><Select.Indicator />
    </Select.Trigger>
    <Select.Popover><ListBox>
      {choices.map(([id,text]) => <ListBox.Item key={id} id={id} textValue={text}>
        <span>{text}</span><ListBox.ItemIndicator />
      </ListBox.Item>)}
    </ListBox></Select.Popover>
  </Select>
}

const modifiers = ["Ctrl", "Alt", "Shift"]
const keys = [..."ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789", ...Array.from({length: 11}, (_,i) => "F" + (i + 1))]
type AssignedKeys = (string | null | undefined)[]

// Keep the user's field order, but compare the same modifier sets as Windows.
function shortcutId(value: string) {
  const parts = value.split("+")
  const key = parts.pop()!
  return [...parts.sort(), key].join("+")
}
export function shortcutInUse(value: string, taken: AssignedKeys) {
  const id = shortcutId(value)
  return taken.some(other => other && shortcutId(other) === id)
}
export async function freeShortcut(preferred: string, taken: AssignedKeys) {
  const used = new Set(taken.filter((s): s is string => !!s).map(shortcutId))
  const candidates = [...new Set([preferred, ...keys])]
    .map(key => "Ctrl+Alt+" + key).filter(v => !used.has(shortcutId(v)))
  // Only suggest a key for an unassigned action. Edits must keep the exact
  // chord chosen by the user, even if another application currently owns it.
  const available = await call<string | null>("suggest_shortcut", { candidates }).catch(() => null)
  return available ?? candidates[0]
}

export function ShortcutControl({ value, set }: { value: string; set: (s:string) => void }) {
  const parts = value.split("+")
  const key = parts.pop()!
  const [first, ...rest] = parts
  const remaining = modifiers.filter(m => m !== first)
  // Keep the existing three-modifier bindings editable in the same three fields.
  const pair = (rest.length === 2 ? rest : remaining).join("+")
  const second = rest.join("+") || "none"
  return <>
    <div className="game-key" dir="ltr">
      <Choose label={t("第一个修饰键")} value={first} choices={modifiers.map(m => [m,m])}
        set={v => set([v, ...rest.map(m => m === v ? first : m), key].join("+"))} />
      <span aria-hidden>+</span>
      <Choose label={t("第二个修饰键（可选）")} value={second}
        choices={[["none", t("不限")], ...remaining.map((m): [string, string] => [m,m]), [pair,pair]]}
        set={v => set(v === "none" ? first + "+" + key : first + "+" + v + "+" + key)} />
      <span aria-hidden>+</span>
      <Choose label={t("按键")} value={key} choices={keys.map(v => [v,v])}
        set={v => set([...parts,v].join("+"))} />
    </div>
    {!rest.length && <p><bdi dir="ltr">{first} + {key}</bdi> · {t("全局快捷键可能覆盖其他软件或游戏的按键。")}</p>}
  </>
}

type WidgetState = "ready" | "missing" | "install"
function OverlayOutput({ c, patch, status }: Pane & {status: Snapshot["gameOverlay"]}) {
  const [widget, setWidget] = useState<WidgetState>()
  const [failed, setFailed] = useState(false)
  const [busy, setBusy] = useState(false)
  const request = useRef(0)
  async function run(action: "open" | "check" | "install") {
    const id = ++request.current
    setBusy(true)
    setFailed(false)
    try {
      const next = await call<WidgetState>("game_bar_widget", { action })
      if (id === request.current) setWidget(next)
    } catch {
      if (id === request.current) setFailed(true)
    } finally {
      if (id === request.current) setBusy(false)
    }
  }
  useEffect(() => {
    const check = () => void run("check")
    check()
    window.addEventListener("focus",check)
    return () => { window.removeEventListener("focus",check); request.current++ }
  }, [])
  const desktop = c.backend === "desktop"
  const ready = widget === "ready"
  const name = widget === "missing" ? "Xbox Game Bar" : "BatteryHub"
  return <div className="game-output">
    <div className="game-inline">
      <strong>{t("浮窗显示方式")}</strong>
      <div className="game-output-choice">
        <Choose label={t("浮窗显示方式")} value={c.backend}
          choices={[["auto",t("自动切换")],["desktop",t("桌面浮窗")],["gamebar","Xbox Game Bar"]]}
          set={value => patch({backend:value as GameOverlay["backend"]})} />
      </div>
    </div>
    {!desktop && <div className="game-inline">
      <div className="game-output-help">
        <strong>{ready ? "Xbox Game Bar" : name}</strong>
        {ready && <p>{t("在桌面按 Win+G，拖动小组件并固定。收起后按游戏设置显示。")}</p>}
        {widget === "install" && <p>{t("小组件随商店版 BatteryHub 安装和更新。")}</p>}
        <p>{c.backend === "gamebar" && t("按小组件位置显示")}{c.backend === "gamebar" && " · "}{t("未固定或不可用时，使用桌面浮窗。")}</p>
        {failed && <p role="alert" className="text-danger">{t("无法打开，请重试。")}</p>}
      </div>
      <div className="game-actions">
        {widget && <Button size="sm" variant="secondary" isDisabled={busy}
          onPress={() => void run(ready ? "open" : "install")}>
          {ready ? <Move size={15} aria-hidden /> : <Download size={15} aria-hidden />}
          {ready ? t("打开并定位") : t("安装或更新") + " · " + name}
        </Button>}
        <Button size="sm" isIconOnly variant="ghost" isDisabled={busy} aria-label={t("刷新")} onPress={() => void run("check")}>
          <RefreshCw size={15} aria-hidden />
        </Button>
      </div>
    </div>}
    {status?.positioning && <span className="game-hint" data-active="true" role="status">Xbox Game Bar · {t("正在试显")}</span>}
  </div>
}

function Behaviour({ c, patch, status, action, defaultKey, keysEnabled }: Pane & {
  keysEnabled: boolean
  defaultKey: () => Promise<string>
  status: Snapshot["gameOverlay"]; action: (a: Action) => void
}) {
  const timed = c.mode !== "always"
  return <div className="game-fields">
    <div className="game-field">
      <strong>{t("显示时机")}</strong>
      <Options label={t("显示时机")} value={c.mode}
        choices={[["always","常驻"],["shortcut","按键查看"]]}
        select={mode => {
          if (mode === "shortcut" && !c.shortcut) void defaultKey().then(shortcut => patch({ mode, shortcut }))
          else patch({ mode })
        }} />
      <p>{t(c.mode === "always" ? "持续显示所选设备。设置快捷键后，按一次隐藏，再按一次恢复。"
        : "轻按短暂查看，再按一次收起。长按 0.35 秒后松开也可收起。")}</p>
      {timed && !!c.shortcut && <SliderControl label={t("停留时间")} min={2} max={30}
        value={c.seconds} unit={" " + t("秒")} onCommit={seconds => patch({ seconds })} />}
    </div>
    <div className="game-field">
      <div className="game-inline">
        <strong>{t("浮窗快捷键")}</strong>
        {c.mode !== "shortcut" && <Switch isSelected={!!c.shortcut} aria-label={t("启用浮窗快捷键")}
          onChange={v => {
            if (v) void defaultKey().then(shortcut => patch({ shortcut }))
            else patch({ shortcut: null })
          }}>
          <Switch.Content><Switch.Control><Switch.Thumb /></Switch.Control></Switch.Content>
        </Switch>}
      </div>
      {c.shortcut && <ShortcutControl value={c.shortcut} set={shortcut=>patch({shortcut})} />}
      {!keysEnabled ? <p>{t("快捷键已停用，已保留按键设置。")}</p> : status?.conflict && c.shortcut ? <div className="game-inline">
        <span role="alert" className="text-danger">{t("快捷键不可用，请换一组或重试。")}</span>
        <Button size="sm" variant="secondary" onPress={() => action("retry")}>{t("重试")}</Button>
      </div> : <p>{t(status?.hotkey ? "快捷键已生效，退出游戏模式后自动释放。" : "只在游戏模式生效且开启浮窗时注册快捷键。")}</p>}
    </div>
  </div>
}

function Swatch({ label, value, commit }: { label: string; value: string; commit: (v: string) => void }) {
  // A delayed change to one stage must preserve newer colors in the other two.
  const latest = useRef(commit)
  useLayoutEffect(() => { latest.current = commit }, [commit])
  const [color, paint, flush] = useSwatch(value, next => latest.current(next))
  return <label className="game-swatch">
    <span>{label}</span>
    <span className="game-swatch-value">
      <code>{color.toUpperCase()}</code>
      <i style={{ backgroundColor: color }} />
    </span>
    <input aria-label={label} type="color" value={color}
      onChange={e => paint(e.target.value.toUpperCase())} onBlur={flush} />
  </label>
}

function lowContrast(background: string, foreground: string) {
  function luminance(hex: string) {
    const [r, g, b] = [1, 3, 5].map(i => {
      const v = parseInt(hex.slice(i, i + 2), 16) / 255
      return v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4
    })
    return 0.2126 * r + 0.7152 * g + 0.0722 * b
  }
  const a = luminance(background), b = luminance(foreground)
  return (Math.max(a, b) + 0.05) / (Math.min(a, b) + 0.05) < 4.5
}

const spots = [
  ["左上角","顶部居中","右上角"], ["左侧居中","屏幕中央","右侧居中"], ["左下角","底部居中","右下角"],
]

export function AnchorPicker({ x, y, change, game = false }: {
  x:number; y:number; change:(x:number,y:number)=>void; game?:boolean
}) {
  return <div className="game-spots" role="group" aria-label={t("快捷定位")}>
    {spots.flatMap((row,j) => row.map((name,i) => {
      const left = game ? [150,5000,9850][i] : i*50
      const top = game ? [200,5000,9800][j] : j*50
      return <Button isIconOnly size="sm" key={name} variant="ghost" aria-label={t(name)}
        aria-pressed={left===x && top===y} onPress={() => change(left,top)}>
        <span title={t(name)} aria-hidden />
      </Button>
    }))}
  </div>
}

export function MonitorPicker({ value, change }: {value:string; change:(id:string)=>void}) {
  const displays = useDisplays()
  const screen = value && displays?.find(d => matches(d, value))
  const missing = value && !screen
  const choices: [string, string][] = [["primary",t("主屏")]]
  for (const d of displays ?? []) choices.push([d.monitor,describe(d)])
  if (missing) choices.push([value,t("已保存的显示器暂未连接")])
  return <>
    <Choose icon={Monitor} label={t("显示器")} choices={choices} value={(screen && screen.monitor) || value || "primary"}
      set={monitor => change(monitor === "primary" ? "" : monitor)} />
    {missing && displays && <p role="status">{t("暂时使用主屏，重新连接后恢复原位。")}</p>}
  </>
}

function EdgeDisplays({ c, patch }: Pane) {
  const screens = useDisplays()
  const ids = c.edge_monitors
  const mode = !ids ? "follow" : !ids.length ? "all" : "choose"
  const missing = screens && ids?.filter(id => !screens.some(d => matches(d,id)))
  const visible = screens?.filter(d => ids?.some(id=>matches(d,id))) ?? []
  const change = (next:string[]) => patch({edge_monitors:next.length ? next : null})
  return <div className="game-field game-outputs">
    <Options label={t("指示条显示器")} value={mode}
      choices={[["follow","跟随游戏浮窗"],["all","所有显示器"],["choose","选择显示器"]]}
      select={next=>{
        if (mode === next) return
        const initial = screens?.find(d=>matches(d,c.monitor)) ?? screens?.find(d=>d.primary) ?? screens?.[0]
        if (next!=="choose") patch({edge_monitors:next==="follow" ? null : []})
        else if(initial) change([initial.monitor])
      }} />
    {mode==="choose" && ids && <div className="game-picker">
      {screens?.map(screen=>{
        const selected = visible.includes(screen)
        const title = describe(screen)
        return <Button key={screen.monitor} aria-label={title} aria-pressed={selected} variant="ghost"
          onPress={()=>change(selected ? ids.filter(id=>!matches(screen,id)) : [...ids,screen.monitor])}>
          <Monitor size={16} aria-hidden /><span>{title}</span>{selected && <Check size={15} aria-hidden />}
        </Button>
      })}
      {missing?.map((id,i)=><Button key={id} variant="ghost" aria-pressed="true"
        onPress={()=>change(ids.filter(key=>key!==id))}><Monitor size={16} aria-hidden />
        <span>{t("已保存的显示器暂未连接")} · {i+1}</span><X size={15} aria-hidden /></Button>)}
    </div>}
    {!!missing?.length && !visible.length && <p role="status">{t("已切换到主屏，重新连接后自动恢复。")}</p>}
  </div>
}

function Placement({ c, patch }: Pane) {
  const displays = useDisplays()
  const current = displays?.find(m => matches(m, c.monitor))
  const missing = !!c.monitor && !current
  const choices: [string,string][] = [["follow",t("跟随前台窗口")]]
  displays?.forEach(m => choices.push([m.monitor,describe(m)]))
  if (missing) choices.push([c.monitor,t("已保存的显示器暂未连接")])
  return <div className="game-fields">
    <div className="game-field">
      <strong>{t("浮窗位置")}</strong>
      <Choose icon={Monitor} label={t("浮窗显示器")} value={current?.monitor ?? (c.monitor || "follow")}
        choices={choices} set={monitor => patch({ monitor: monitor === "follow" ? "" : monitor })} />
      <div className="game-placement">
        <AnchorPicker game x={c.x} y={c.y} change={(x,y)=>patch({x,y})} />
        <p>{t("点选位置或拖动真实浮窗。拖到另一块屏幕后会固定在那里。")}</p>
      </div>
      {missing && displays && <p>{t("暂时使用主屏，重新连接后恢复原位。")}</p>}
      <Options label={t("排列方向")} value={c.vertical ? "v" : "h"} choices={[["h","横向排列"],["v","纵向排列"]]}
        select={v => patch({vertical: v === "v"})} />
    </div>
    <div className="game-field">
      <strong>{t("浮窗外观")}</strong>
      <div className="game-looks">
        <Options label={t("浮窗外观")} value={c.style}
          choices={[["compact","图标和电量"],["name","带名称"],["ring","环形仪表"],["bar","横条电量"],
            ["segments","分段电量"],["minimal","极简数字"],["dock","沿用任务栏设计"]]}
          select={style => patch({style})} />
      </div>
      {c.style !== "dock" && <>
        <strong>{t("浮窗配色")}</strong>
        <Options label={t("浮窗配色")} value={c.appearance}
          choices={[["theme","跟随主题"],["dark","深色"],["light","浅色"],["custom","自定义"]]}
          select={appearance => patch({appearance})} />
        {c.appearance === "custom" && <div className="game-swatch-list">
          <Swatch label={t("文字和图标")} value={c.foreground} commit={foreground => patch({foreground})} />
          <Swatch label={t("浮窗底色")} value={c.background} commit={background => patch({background})} />
          {lowContrast(c.background, c.foreground) && <p role="status">{t("文字与底色的对比度较低。")}</p>}
        </div>}
      </>}
      <SliderControl label={t("浮窗大小")} value={c.scale} min={60} max={200} step={5} onCommit={scale => patch({scale})} />
      <SliderControl label={t("不透明度")} value={c.opacity} min={20} max={100} onCommit={opacity => patch({opacity})} />
      {c.style === "dock" && <p>{t("使用每台设备的任务栏图标设计，无需把设备放到任务栏。")}</p>}
    </div>
  </div>
}

function Devices({ c, patch, devices, edge = false }: Pane & { devices: Device[]; edge?: boolean }) {
  return <OverlayDevices devices={devices} edge={edge} list={edge ? c.edge_devices : c.devices}
    update={ids => patch(edge ? {edge_devices:ids} : {devices:ids})} />
}

export function OverlayDevices({ devices, edge = false, list, update, specificHint }: {
  devices: Device[]
  edge?: boolean
  list: string[] | null
  update: (ids: string[] | null) => void
  specificHint?: string
}) {
  const [query, setQuery] = useState("")
  const names = designNames(devices)
  const test = deviceMatcher(query, t)
  const filtered = devices.filter(d => test(d, names.get(d.key)))
  const all = list == null
  return <div className="game-field">
    <div className="game-inline">
      <Options label={t(edge ? "触发设备" : "浮窗设备")} value={all ? "all" : "some"}
        choices={[["all","全部设备"],["some","指定设备"]]} select={v => {
          if (v === "all") update(null)
          else if (all) update(devices.map(d => d.key))
        }} />
      {edge && <Button size="sm" variant="ghost" onPress={() => update([])}
        isDisabled={list?.length === 0}>{t("清空选择")}</Button>}
      {(devices.length > 4 || query) && <DeviceSearch value={query} onChange={setQuery} />}
    </div>
    <p>{t(all ? "新设备也会自动加入。点选任意设备可改为指定设备。"
      : edge ? "只有所选设备会触发指示条。"
      : specificHint ?? "只显示选中的在线设备，休眠和离线时自动收起。")}</p>
    <div className="game-picker">
      {filtered.map(d => {
        const Icon = deviceIcon(d)
        const selected = all || list.includes(d.key)
        const label = names.get(d.key) ?? d.title
        return <Button key={d.key} variant="ghost" aria-label={label} aria-pressed={selected}
          onPress={() => {
            const ids = new Set(list ?? devices.map(d => d.key))
            if (selected) ids.delete(d.key)
            else ids.add(d.key)
            update(Array.from(ids))
          }}>
          <Icon size={19} aria-hidden /><span>{label}</span><small>{iconReading(d)}</small>
          {selected ? <Check size={16} aria-hidden /> : <span />}
        </Button>
      })}
    </div>
    {!filtered.length && <p>{t(devices.length ? "没有匹配的设备" : "暂无设备")}</p>}
    {list?.length === 0 && <p role="status">{t("尚未选择设备")}</p>}
  </div>
}

function statusText(snap: Snapshot, c: GameOverlay, count: number) {
  const s = snap.gameOverlay
  if (s?.failed) return t("无法创建浮窗，请重试。")
  const outputs = s?.edge_displays?.join(", ") || s?.display
  if (s?.edge && s.visible && !s.shown) return (s.game_bar_edge ? "Xbox Game Bar · " : "") + t(s.preview ? "正在试显低电指示条" : "低电指示条已亮起") + " · " + t("显示器") + " " + outputs
  if (!count) return t(c.devices?.length === 0 ? "尚未选择设备" : "所选设备暂无实时读数")
  if (s?.editing) return t("拖动蓝框，松手保存。按 Esc 或右键取消，30 秒后自动退出。")
  if (s?.visible) {
    const totals = s.shown < s.total ? " · " + s.shown + " / " + s.total : ""
    const edge = s.edge ? " · " + (s.game_bar_edge ? "Xbox Game Bar · " : "") + t("低电指示条已亮起") + " · " + t("显示器") + " " + outputs : ""
    return (s.game_bar ? "Xbox Game Bar · " : "") + t(s.preview ? "正在试显" : "正在显示") + " · " + t("显示器") + " " + s.display + totals + edge
  }
  if (!c.enabled) return t("浮窗已关闭，仍可试显和定位。")
  if (!snap.gameActive) return t(snap.settings.game_mode === "auto"
    ? "等待全屏应用，仍可试显和定位。" : "游戏模式已关闭，仍可试显和定位。")
  if (c.mode === "shortcut" && snap.settings.shortcuts_enabled === false) return t("快捷键已停用，已保留按键设置。")
  if (s?.suppressed) return t("已临时隐藏，再按快捷键恢复。")
  if (s?.conflict && c.mode === "shortcut") return t("快捷键不可用，请换一组或重试。")
  if (c.mode === "shortcut") return t("按键查看") + " · " + c.shortcut
  return t("等待显示")
}

export function GameOverlaySettings({ snap, save }: { snap: Snapshot; save: (p: Partial<Settings>) => Promise<void> }) {
  const current = useMemo(() => ({ ...defaults, ...snap.settings.game_overlay }), [snap.settings.game_overlay])
  const [c, stage] = usePendingAppearance(current, true)
  const dark = useDarkMode(snap.settings.dark)
  const status = snap.gameOverlay
  const devices = snap.devices.filter(d => !d.pref.hidden)
  const selected = devices.filter(d => d.live && (!c.devices || c.devices.includes(d.key)))
  const [error, setError] = useState("")
  // Only end temporary samples owned by this page. A real overlay and its
  // low-battery strip keep running when the user leaves Game mode settings.
  const previewRequested = useRef(false)
  useLayoutEffect(() => {
    if (!status?.preview) previewRequested.current = false
  }, [status?.preview])
  useLayoutEffect(() => () => {
    if (previewRequested.current) {
      void call("game_overlay_action", { action: "cancel" }).catch(() => {})
    }
  }, [])
  const patch = (game_overlay: Partial<GameOverlay>) => {
    if (game_overlay.shortcut && shortcutInUse(game_overlay.shortcut, Object.values(snap.settings.shortcuts ?? {}))) {
      setError(t("快捷键不可用，请换一组或重试。"))
      return
    }
    setError("")
    const rollback = stage(game_overlay)
    void save({ game_overlay }).catch(e => {
      rollback()
      setError(localizeMessage(e))
    })
  }
  const action = (action: Action) => {
    setError("")
    if (action !== "retry") previewRequested.current = action !== "cancel"
    void call("game_overlay_action", { action }).catch(e => setError(localizeMessage(e)))
  }
  const tabs = [
    ["timing", Keyboard, "显示与快捷键"], ["style", SlidersHorizontal, "位置和外观"], ["devices", CircleDot, "浮窗设备"],
  ] as const
  return <>
  <Card className="personal-panel game-overlay">
    <div className="game-inline">
      <Card.Title className="settings-title flex items-center gap-2">
        <Scan size={17} aria-hidden />{t("游戏电量浮窗")}
      </Card.Title>
      <Switch aria-label={t("游戏电量浮窗")} isSelected={c.enabled} onChange={enabled => patch({enabled})}>
        <Switch.Content><Switch.Control><Switch.Thumb /></Switch.Control></Switch.Content>
      </Switch>
    </div>
    <OverlayOutput c={c} patch={patch} status={status} />
    <div className="game-stage">
      {selected.length > 0 ? <div className="game-demo" style={{ opacity:c.opacity/100 }} aria-hidden>
        <NativeBadgePreview command="preview_game_overlay"
          data={[dark,current.style,current.vertical,current.appearance,current.foreground,current.background,current.scale,
            current.monitor,status?.display,status?.fallback,current.devices,selected.map(d => [d.key,badgeData(d,snap.settings)])]} />
      </div> : <span>{statusText(snap,c,0)}</span>}
    </div>
    <div className="game-inline">
      <span className="game-hint" role="status" data-active={!!status?.visible}>
        {selected.length > 0 ? statusText(snap,c,selected.length) : t("只显示在线设备的实时电量。")}
      </span>
      <div className="game-actions">
        {status?.preview && <Button size="sm" variant="secondary" onPress={() => action("cancel")}>
          <X size={14} aria-hidden />{t(status.editing ? "取消定位" : "结束试显")}
        </Button>}
        {!status?.preview && <Button size="sm" variant="secondary" isDisabled={!selected.length} onPress={() => action("preview")}>
          <Eye size={15} aria-hidden />{t("试显 8 秒")}
        </Button>}
        {!status?.editing && <Button size="sm" variant="secondary" isDisabled={!selected.length} onPress={() => action("place")}>
          <Move size={15} aria-hidden />{t("拖动定位")}
        </Button>}
      </div>
    </div>
    {error && <p role="alert" className="text-danger">{error}</p>}
    <Tabs className="game-tabs" defaultSelectedKey="timing" variant="secondary">
      <Tabs.ListContainer>
        <Tabs.List aria-label={t("浮窗设置")}>
          {tabs.map(([id,Icon,label]) => <Tabs.Tab id={id} key={id}>
            <Icon size={15} aria-hidden /><span>{t(label)}</span><Tabs.Indicator />
          </Tabs.Tab>)}
        </Tabs.List>
      </Tabs.ListContainer>
      <Tabs.Panel id="timing"><Behaviour c={c} patch={patch} status={status} action={action}
        keysEnabled={snap.settings.shortcuts_enabled!==false}
        defaultKey={() => freeShortcut("B", Object.values(snap.settings.shortcuts ?? {}))} /></Tabs.Panel>
      <Tabs.Panel id="style"><Placement c={c} patch={patch} /></Tabs.Panel>
      <Tabs.Panel id="devices"><Devices c={c} patch={patch} devices={devices} /></Tabs.Panel>
    </Tabs>
    {c.backend === "desktop" && <p className="game-foot">{t("平时鼠标可穿透。建议使用窗口化或无边框全屏，独占全屏可能遮住浮窗。")}</p>}
  </Card>
  <EdgeSettings c={c} current={current} patch={patch} devices={devices} status={status} action={action}
    alerts={snap.settings.low_alerts !== false} />
  </>
}

function EdgeSettings({ c, current, patch, devices, status, action, alerts }: Pane & {
  current: GameOverlay; devices: Device[]; status: Snapshot["gameOverlay"]
  action: (a: Action) => void; alerts: boolean
}) {
  const [stage, setStage] = useState(1)
  const severity = severities[stage]
  const testing = status?.preview && status.edge
  const selectStage = (i: number) => {
    setStage(i)
    if (testing) action(`signal-${severities[i]}`)
  }
  const vertical = c.edge_side === "left" || c.edge_side === "right"
  const offset = c.edge_offset / 100
  const length = current.edge_side === "left" || current.edge_side === "right" ? current.edge_length : 0
  const reset = () => patch({edge_colors:defaults.edge_colors})
  return <Card className="personal-panel game-session game-edge">
    <div className="game-inline">
      <Card.Title className="settings-title flex items-center gap-2">
        <BatteryCharging size={17} aria-hidden />{t("低电指示条")}
      </Card.Title>
      <Switch aria-label={t("低电指示条")} isSelected={c.edge} onChange={edge => patch({edge})}>
        <Switch.Content><Switch.Control><Switch.Thumb /></Switch.Control></Switch.Content>
      </Switch>
    </div>
    <p className="text-muted">{t("游戏中独立提醒，可单独选择触发设备。")}</p>
    <div className="game-stage game-edge-stage" data-side={c.edge_side} dir="ltr"
      style={{ minHeight: Math.max(96, length + 34) }}
      aria-label={t("低电指示条") + " · " + t(stages[stage])} role="img">
      <span aria-hidden style={{flexGrow:offset}} />
      <div className="game-demo" aria-hidden>
        <NativeBadgePreview command="preview_game_overlay" args={{ severity }}
          data={[current.monitor,current.edge_monitors,status?.edge_displays,status?.edge_fallback,current.edge_length,current.edge_thickness,current.edge_side,current.edge_colors]} />
      </div>
      <span aria-hidden style={{flexGrow:100-offset}} />
    </div>
    <div className="game-inline">
      <Options label={t("提醒档位")} value={severity}
        choices={severities.map((id,i) => [id,stages[i]] as const)}
        select={value => selectStage(severities.indexOf(value))} />
      <Button size="sm" variant="secondary" isDisabled={status?.editing}
        onPress={() => action(testing ? "cancel" : `signal-${severity}`)}>
        <Eye size={15} aria-hidden />{t(testing ? "结束试显" : "试显指示条")}
      </Button>
    </div>
    <Tabs className="game-tabs" defaultSelectedKey="layout" variant="secondary">
      <Tabs.ListContainer>
        <Tabs.List aria-label={t("低电指示条")}>
          <Tabs.Tab id="layout"><Palette size={15} aria-hidden /><span>{t("位置和颜色")}</span><Tabs.Indicator /></Tabs.Tab>
          <Tabs.Tab id="screens"><Monitor size={15} aria-hidden /><span>{t("指示条显示器")}</span><Tabs.Indicator /></Tabs.Tab>
          <Tabs.Tab id="triggers"><CircleDot size={15} aria-hidden /><span>{t("触发设备")}</span><Tabs.Indicator /></Tabs.Tab>
        </Tabs.List>
      </Tabs.ListContainer>
      <Tabs.Panel id="layout">
        <div className="game-fields">
          <div className="game-field">
            <strong>{t("屏幕边缘")}</strong>
            <Options label={t("屏幕边缘")} value={c.edge_side}
              choices={[["top","顶部"],["bottom","底部"],["left","左侧"],["right","右侧"]]}
              select={edge_side => patch({edge_side})} />
            <SliderControl label={t(vertical ? "距顶部" : "距左侧")} value={offset}
              min={0} max={100} onCommit={v => patch({edge_offset:Math.round(v*100)})} />
            <SliderControl label={t("指示条长度")} value={c.edge_length} min={24} max={240} step={2} unit=" px"
              onCommit={edge_length => patch({edge_length})} />
            <SliderControl label={t("指示条粗细")} value={c.edge_thickness} min={2} max={12} unit=" px"
              onCommit={edge_thickness => patch({edge_thickness})} />
          </div>
          <div className="game-field">
            <div className="game-inline">
              <strong>{t("提醒颜色")}</strong>
              <Button size="sm" variant="ghost" onPress={reset}><RotateCcw size={14} aria-hidden />{t("重置")}</Button>
            </div>
            <div className="game-swatch-list">
              {stages.map((label,i) => <Swatch key={label} label={t(label)} value={c.edge_colors[i]}
                commit={color => {
                  const edge_colors: GameOverlay["edge_colors"] = [...c.edge_colors]
                  edge_colors[i] = color
                  patch({edge_colors})
                  if (stage !== i) selectStage(i)
                }} />)}
            </div>
          </div>
        </div>
      </Tabs.Panel>
      <Tabs.Panel id="screens"><EdgeDisplays c={c} patch={patch} /></Tabs.Panel>
      <Tabs.Panel id="triggers"><Devices c={c} patch={patch} devices={devices} edge /></Tabs.Panel>
    </Tabs>
    <p className="game-foot">{t(alerts ? "只提醒最紧急的设备，静音设备除外。" : "低电量通知已关闭，指示条不会自动亮起。")}</p>
  </Card>
}

function Duration({ seconds, active }: { seconds: number; active: boolean }) {
  const [elapsed, setElapsed] = useState(seconds)
  useEffect(() => {
    setElapsed(seconds)
    if (!active) return
    const start = performance.now()
    const timer = window.setInterval(() => setElapsed(seconds + Math.floor((performance.now() - start) / 1000)), 1000)
    return () => window.clearInterval(timer)
  }, [seconds, active])
  const h = Math.floor(elapsed / 3600)
  const digits = [Math.floor(elapsed / 60) % 60,elapsed % 60].map(n => String(n).padStart(2,"0")).join(":")
  return <span className="game-time"><Clock3 size={14} aria-hidden />{h ? h + ":" : ""}{digits}</span>
}

export function SessionReadings({ snap }: { snap: Snapshot }) {
  const session = snap.gameSession
  if (!session) return null
  const devices = snap.devices.filter(d => !d.pref.hidden && Object.hasOwn(session.readings,d.key) && session.readings[d.key].length)
  const names = designNames(devices)
  return <Card className="personal-panel game-session">
    <div className="game-inline">
      <Card.Title className="settings-title flex items-center gap-2">
        <BatteryCharging size={17} aria-hidden />{t(session.active ? "本局电量变化" : "上一局电量变化")}
      </Card.Title>
      <Duration seconds={session.seconds} active={session.active} />
    </div>
    {devices.length ? <div className="game-results">{devices.flatMap(d => session.readings[d.key].map(({ part, start, last, charged }) => {
      const delta = last - start
      const Icon = deviceIcon(d)
      return <div key={JSON.stringify([d.key,part])}>
        <Icon size={17} aria-hidden /><span>{names.get(d.key)}{part && <> · <bdi>{cellName(part,d.kind)}</bdi></>}</span>
        <span>{start}% → {last}%</span>
        <strong data-change={Math.sign(delta)}>{delta > 0 ? "+" : ""}{delta} {t("个百分点")}</strong>
        {charged && <span className="game-charged">{t("期间充过电")}</span>}
      </div>
    }))}</div> : <p>{t("本局还没有可用的百分比读数。")}</p>}
    <p className="game-foot">{t("按本局首次和最近一次实时百分比计算。只保留最近一局，退出软件后清除。")}</p>
  </Card>
}
