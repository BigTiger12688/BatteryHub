import { useEffect, useMemo, useState } from "react"
import { Button, Card, Label, ListBox, Select, Slider, Switch, Tabs } from "@heroui/react"
import {
  BatteryCharging, Check, CircleDot, Clock3, Eye, Keyboard, Monitor, Move, Scan,
  SlidersHorizontal, X, type LucideIcon,
} from "lucide-react"
import { localizeMessage, t } from "./i18n"
import { call, type Device, type GameOverlay, type Settings, type Snapshot } from "./model"
import { Options } from "./DeviceDisplay"
import { DeviceSearch } from "./DeviceSearch"
import { designNames } from "./designNames"
import { deviceMatcher } from "./deviceMatcher"
import { deviceIcon } from "./Devices"
import { describe, useDisplays } from "./DisplayPlacement"
import { matches } from "./displayLayout"
import { badgeData, NativeBadgePreview } from "./NativeBadgePreview"
import { iconReading } from "./reading"
import { usePendingAppearance } from "./usePendingAppearance"
import "./game-overlay.css"

const defaults: GameOverlay = {
  enabled: false, mode: "always", style: "compact", vertical: false, light: false, opacity: 92,
  edge: true, edge_length: 72, edge_thickness: 4,
  scale: 100, monitor: "", x: 9850, y: 200, devices: null, shortcut: null, seconds: 6,
}
type Patch = (p: Partial<GameOverlay>) => void
type Pane = { c: GameOverlay; patch: Patch }
type Action = "preview" | "place" | "cancel" | "retry" | "signal"

function SliderControl({ label, min, max, value, step = 1, unit = "%", onCommit }: {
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

function Choose({ label, value, choices, set, icon: Icon }: {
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

const modifiers = ["Ctrl+Alt", "Ctrl+Shift", "Alt+Shift", "Ctrl+Alt+Shift"]
const keys = [..."ABCDEFGHIJKLMNOPQRSTUVWXYZ0123456789", ...Array.from({length: 11}, (_,i) => "F" + (i + 1))]
const defaultKey = "Ctrl+Alt+B"

function Behaviour({ c, patch, status, action }: Pane & {
  status: Snapshot["gameOverlay"]; action: (a: Action) => void
}) {
  const parts = (c.shortcut ?? defaultKey).split("+")
  const key = parts.pop()!
  const combo = parts.join("+")
  const timed = c.mode !== "always"
  return <div className="game-fields">
    <div className="game-field">
      <strong>{t("显示时机")}</strong>
      <Options label={t("显示时机")} value={c.mode}
        choices={[["always","常驻"],["shortcut","按键查看"]]}
        select={mode => patch({ mode, ...(mode === "shortcut" && !c.shortcut ? { shortcut: defaultKey } : {}) })} />
      <p>{t(c.mode === "always" ? "持续显示所选设备。设置快捷键后，按一次隐藏，再按一次恢复。"
        : "轻按短暂查看，再按一次收起。长按 0.35 秒后松开也可收起。")}</p>
      {timed && !!c.shortcut && <SliderControl label={t("停留时间")} min={2} max={30}
        value={c.seconds} unit={" " + t("秒")} onCommit={seconds => patch({ seconds })} />}
    </div>
    <div className="game-field">
      <div className="game-inline">
        <strong>{t("浮窗快捷键")}</strong>
        {c.mode !== "shortcut" && <Switch isSelected={!!c.shortcut} aria-label={t("启用浮窗快捷键")}
          onChange={v => patch({ shortcut: v ? defaultKey : null })}>
          <Switch.Content><Switch.Control><Switch.Thumb /></Switch.Control></Switch.Content>
        </Switch>}
      </div>
      {c.shortcut && <div className="game-key">
        <Choose label={t("组合键")} value={combo} choices={modifiers.map(m => [m,m])}
          set={v => patch({ shortcut: v + "+" + key })} />
        <span>+</span>
        <Choose label={t("按键")} value={key} choices={keys.map(v => [v,v])}
          set={v => patch({ shortcut: combo + "+" + v })} />
      </div>}
      {status?.conflict && c.shortcut ? <div className="game-inline">
        <span role="alert" className="text-danger">{t("快捷键不可用，请换一组或重试。")}</span>
        <Button size="sm" variant="secondary" onPress={() => action("retry")}>{t("重试")}</Button>
      </div> : <p>{t(status?.hotkey ? "快捷键已生效，退出游戏模式后自动释放。" : "只在游戏模式生效且开启浮窗时注册快捷键。")}</p>}
    </div>
  </div>
}

const spots = [
  ["左上角","顶部居中","右上角"], ["左侧居中","屏幕中央","右侧居中"], ["左下角","底部居中","右下角"],
]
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
        <div className="game-spots" role="group" aria-label={t("快捷定位")}>
          {spots.flatMap((row,j) => row.map((name,i) => {
            const x = [150,5000,9850][i], y = [200,5000,9800][j]
            return <Button isIconOnly size="sm" key={name} variant="ghost" aria-label={t(name)}
              aria-pressed={x === c.x && y === c.y} onPress={() => patch({x,y})}>
              <span title={t(name)} aria-hidden />
            </Button>
          }))}
        </div>
        <p>{t("点选位置或拖动真实浮窗。拖到另一块屏幕后会固定在那里。")}</p>
      </div>
      {missing && displays && <p>{t("暂时使用主屏，重新连接后恢复原位。")}</p>}
      <Options label={t("排列方向")} value={c.vertical ? "v" : "h"} choices={[["h","横向排列"],["v","纵向排列"]]}
        select={v => patch({vertical: v === "v"})} />
    </div>
    <div className="game-field">
      <strong>{t("浮窗外观")}</strong>
      <Options label={t("浮窗外观")} value={c.style}
        choices={[["compact","图标和电量"],["name","带名称"],["dock","沿用任务栏设计"]]}
        select={style => patch({style})} />
      <Options label={t("浮窗底色")} value={c.light ? "light" : "dark"} choices={[["dark","深色"],["light","浅色"]]}
        select={v => patch({light: v === "light"})} />
      <SliderControl label={t("浮窗大小")} value={c.scale} min={60} max={200} step={5} onCommit={scale => patch({scale})} />
      <SliderControl label={t("不透明度")} value={c.opacity} min={20} max={100} onCommit={opacity => patch({opacity})} />
      {c.style === "dock" && <p>{t("使用每台设备的任务栏图标设计，无需把设备放到任务栏。")}</p>}
    </div>
  </div>
}

function Devices({ c, patch, devices }: Pane & { devices: Device[] }) {
  const [query, setQuery] = useState("")
  const names = designNames(devices)
  const test = deviceMatcher(query, t)
  const filtered = devices.filter(d => test(d, names.get(d.key)))
  const all = c.devices == null
  return <div className="game-field">
    <div className="game-inline">
      <Options label={t("浮窗设备")} value={all ? "all" : "some"}
        choices={[["all","全部设备"],["some","指定设备"]]} select={v => {
          if (v === "all") patch({devices:null})
          else if (all) patch({devices:devices.map(d => d.key)})
        }} />
      {devices.length > 4 && <DeviceSearch value={query} onChange={setQuery} />}
    </div>
    <p>{t(all ? "新设备也会自动加入。点选任意设备可改为指定设备。" : "只显示选中的在线设备，休眠和离线时自动收起。")}</p>
    <div className="game-picker">
      {filtered.map(d => {
        const Icon = deviceIcon(d)
        const selected = all || c.devices!.includes(d.key)
        const label = names.get(d.key) ?? d.title
        return <Button key={d.key} variant="ghost" aria-label={label} aria-pressed={selected}
          onPress={() => {
            const ids = new Set(c.devices ?? devices.map(d => d.key))
            if (selected) ids.delete(d.key)
            else ids.add(d.key)
            patch({devices:Array.from(ids)})
          }}>
          <Icon size={19} aria-hidden /><span>{label}</span><small>{iconReading(d)}</small>
          {selected ? <Check size={16} aria-hidden /> : <span />}
        </Button>
      })}
    </div>
    {!filtered.length && <p>{t(devices.length ? "没有匹配的设备" : "暂无设备")}</p>}
  </div>
}

function statusText(snap: Snapshot, c: GameOverlay, count: number) {
  const s = snap.gameOverlay
  if (s?.failed) return t("无法创建浮窗，请重试。")
  if (s?.edge && s.visible) return t(s.preview ? "正在试显低电指示条" : "低电指示条已亮起") + " · " + t("显示器") + " " + s.display
  if (!count) return t(c.devices?.length === 0 ? "尚未选择设备" : "所选设备暂无实时读数")
  if (s?.editing) return t("拖动蓝框，松手保存。按 Esc 或右键取消，30 秒后自动退出。")
  if (s?.visible) {
    const totals = s.shown < s.total ? " · " + s.shown + " / " + s.total : ""
    return t(s.preview ? "正在试显" : "正在显示") + " · " + t("显示器") + " " + s.display + totals
  }
  if (!c.enabled) return t("浮窗已关闭，仍可试显和定位。")
  if (!snap.gameActive) return t(snap.settings.game_mode === "auto"
    ? "等待全屏应用，仍可试显和定位。" : "游戏模式已关闭，仍可试显和定位。")
  if (s?.suppressed) return t("已临时隐藏，再按快捷键恢复。")
  if (s?.conflict && c.mode === "shortcut") return t("快捷键不可用，请换一组或重试。")
  if (c.mode === "shortcut") return t("按键查看") + " · " + c.shortcut
  return t("等待显示")
}

export function GameOverlaySettings({ snap, save }: { snap: Snapshot; save: (p: Partial<Settings>) => Promise<void> }) {
  const current = useMemo(() => ({ ...defaults, ...snap.settings.game_overlay }), [snap.settings.game_overlay])
  const [c, stage] = usePendingAppearance(current, true)
  const status = snap.gameOverlay
  const devices = snap.devices.filter(d => !d.pref.hidden)
  const selected = devices.filter(d => d.live && (!c.devices || c.devices.includes(d.key)))
  const [error, setError] = useState("")
  const patch = (game_overlay: Partial<GameOverlay>) => {
    setError("")
    const rollback = stage(game_overlay)
    void save({ game_overlay }).catch(e => {
      rollback()
      setError(localizeMessage(e))
    })
  }
  const action = (action: Action) => {
    setError("")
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
    <div className="game-stage" data-light={c.light}>
      {selected.length > 0 ? <div className="game-demo" style={{ opacity:c.opacity/100 }} aria-hidden>
        <NativeBadgePreview command="preview_game_overlay"
          data={[c.style,c.vertical,c.light,c.scale,selected.map(d => [d.key,badgeData(d,snap.settings)])]} />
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
      <Tabs.Panel id="timing"><Behaviour c={c} patch={patch} status={status} action={action} /></Tabs.Panel>
      <Tabs.Panel id="style"><Placement c={c} patch={patch} /></Tabs.Panel>
      <Tabs.Panel id="devices"><Devices c={c} patch={patch} devices={devices} /></Tabs.Panel>
    </Tabs>
    <p className="game-foot">{t("平时鼠标可穿透。建议使用窗口化或无边框全屏，独占全屏可能遮住浮窗。")}</p>
  </Card>
  <Card className="personal-panel game-session game-edge">
    <div className="game-inline">
      <Card.Title className="settings-title flex items-center gap-2">
        <BatteryCharging size={17} aria-hidden />{t("低电指示条")}
      </Card.Title>
      <Switch aria-label={t("低电指示条")} isSelected={c.edge} onChange={edge => patch({edge})}>
        <Switch.Content><Switch.Control><Switch.Thumb /></Switch.Control></Switch.Content>
      </Switch>
    </div>
    <p className="text-muted">{t("不打开电量浮窗也能提醒。只在游戏中低电时亮起，沿用上面的设备、位置、方向和不透明度。")}</p>
    <div className="game-inline">
      <div className="game-legend">
        {["电量偏低","电量极低","即将耗尽"].map((label,i) => <span key={label}>
          <i aria-hidden>{Array.from({length:i+1},(_,j) => <b key={j} />)}</i>{t(label)}
        </span>)}
      </div>
      <Button size="sm" variant="secondary" isDisabled={status?.editing}
        onPress={() => action(status?.preview && status?.edge ? "cancel" : "signal")}>
        <Eye size={15} aria-hidden />{t(status?.preview && status?.edge ? "结束试显" : "试显指示条")}
      </Button>
    </div>
    <div className="game-fields">
      <SliderControl label={t("指示条长度")} value={c.edge_length} min={24} max={240} step={2} unit=" px"
        onCommit={edge_length => patch({edge_length})} />
      <SliderControl label={t("指示条粗细")} value={c.edge_thickness} min={2} max={12} unit=" px"
        onCommit={edge_thickness => patch({edge_thickness})} />
    </div>
    <p className="game-foot">{t(snap.settings.low_alerts === false ? "低电量通知已关闭，指示条不会自动亮起。"
      : "按最紧急的设备显示，静音设备除外。查看电量时会暂时替换指示条。")}</p>
  </Card>
  </>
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
  const devices = snap.devices.filter(d => !d.pref.hidden && Object.hasOwn(session.readings,d.key))
  const names = designNames(devices)
  return <Card className="personal-panel game-session">
    <div className="game-inline">
      <Card.Title className="settings-title flex items-center gap-2">
        <BatteryCharging size={17} aria-hidden />{t(session.active ? "本局电量变化" : "上一局电量变化")}
      </Card.Title>
      <Duration seconds={session.seconds} active={session.active} />
    </div>
    {devices.length ? <div className="game-results">{devices.map(d => {
      const { start, last, charged } = session.readings[d.key]
      const delta = last - start
      const Icon = deviceIcon(d)
      return <div key={d.key}>
        <Icon size={17} aria-hidden /><span>{names.get(d.key)}</span>
        <span>{start}% → {last}%</span>
        <strong data-change={Math.sign(delta)}>{delta > 0 ? "+" : ""}{delta} {t("个百分点")}</strong>
        {charged && <span className="game-charged">{t("期间充过电")}</span>}
      </div>
    })}</div> : <p>{t("本局还没有可用的百分比读数。")}</p>}
    <p className="game-foot">{t("按本局首次和最近一次实时百分比计算。只保留最近一局，退出软件后清除。")}</p>
  </Card>
}
