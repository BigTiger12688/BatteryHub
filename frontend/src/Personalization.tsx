import { OutlineChoice } from "./DeviceDisplay"
import { useState, type ReactNode } from "react"
import { Button, Card, Switch, Tabs } from "@heroui/react"
import {
  Battery, ChevronRight, Eye, Gamepad2, PanelBottom, RefreshCw, SlidersHorizontal,
  ShieldCheck, Zap, type LucideIcon,
} from "lucide-react"
import { localizeMessage, t } from "./i18n"
import { usePendingAppearance } from "./usePendingAppearance"
import { DeviceRow, IconVisibilityDefaults, Options, type DeviceFocus } from "./DeviceDisplay"
import { IconPresets, TrayDefaults } from "./TrayDefaults"
import { dockAppearance, dockRingWidth } from "./IconPresets"
import { useDarkMode } from "./useAppTheme"
import { TaskbarDevices } from "./TaskbarDevices"
import { GameOverlaySettings, SessionReadings, SliderControl } from "./GameOverlaySettings"
import { call, type Device, type Settings, type Snapshot } from "./model"
import { deviceIcon, status } from "./Devices"
import { designNames } from "./designNames"
import { deviceMatcher } from "./deviceMatcher"
import { DeviceSearch } from "./DeviceSearch"
import { cellName, cellReporting, formatReading } from "./reading"
import { deviceLevels } from "./thresholds"
import "./personalization.css"

type Props = { snap: Snapshot; change: (patch: Partial<Settings>) => void }
function Title({ icon: Icon, label }: { icon: LucideIcon; label: string }) {
  return <Card.Title className="settings-title flex items-center gap-2">
    <Icon size={17} aria-hidden />{label}
  </Card.Title>
}

function Setting({ label, hint, value, set }: {
  label: string; hint?: string; value: boolean; set: (v: boolean) => void
}) {
  return <div className="flex items-center justify-between gap-4">
    <div>
      <p className="font-medium">{label}</p>
      {hint && <p className="mt-1 text-xs leading-5 text-muted">{hint}</p>}
    </div>
    <Switch aria-label={label} isSelected={value} onChange={set}>
      <Switch.Content><Switch.Control><Switch.Thumb /></Switch.Control></Switch.Content>
    </Switch>
  </div>
}

export type TrayView = {
  section: "icons" | "taskbar" | "devices" | "rules"
  focus?: DeviceFocus
  query?: string
}

const areas = [
  ["icons", Battery, "托盘图标"],
  ["taskbar", PanelBottom, "任务栏与屏幕"],
  ["devices", SlidersHorizontal, "设备设置"],
  ["rules", Eye, "显示规则"],
] as const

function VisibilityLinks({ devices, names, open }: {
  devices: Device[]; names: Map<string,string>; open: (target: DeviceFocus) => void
}) {
  if (!devices.length) return null
  return <Card className="personal-panel tray-device-links">
    <Title icon={SlidersHorizontal} label={t("单台设备例外")} />
    <div>
      {devices.map(d => {
        const Icon = deviceIcon(d)
        const label = names.get(d.key) ?? d.title
        const state = (v?: boolean | null) => t(v == null ? "跟随全局" : v ? "显示" : "隐藏")
        const summary = t("未连接时") + " " + state(d.pref.show_offline_icons) + " · " +
          t("休眠时") + " " + state(d.pref.show_sleeping_icons)
        return <div className="tray-device-link" key={d.key}>
          <Icon size={18} aria-hidden />
          <div className="min-w-0">
            <strong className="block truncate" title={label}>{label}</strong>
            <p className="display-caption">{summary}</p>
          </div>
          <Button variant="secondary" size="sm" aria-label={label + " · " + t("休眠与离线")}
            onPress={() => open({ key: d.key, panel: "visibility" })}>
            {t("修改规则")}<ChevronRight size={14} />
          </Button>
        </div>
      })}
    </div>
  </Card>
}

export function TraySettings({ snap, change, save, inspect, view, navigate, designHover, hoverRules }: Props & {
  save: (patch: Partial<Settings>) => Promise<void>
  inspect: (key: string) => void
  designHover: (key: string) => void
  view: TrayView
  navigate: (view: TrayView) => void
  hoverRules: ReactNode
}) {
  const [s, stage] = usePendingAppearance(snap.settings)
  const [dockError, setDockError] = useState("")
  function chooseDock(patch: Partial<Settings>) {
    const rollback = stage(patch)
    setDockError("")
    void save(patch).catch(error => {
      rollback()
      setDockError(localizeMessage(error))
    })
  }
  const dock = dockAppearance(s)
  const dark = useDarkMode(s.dark)
  const visible = snap.devices.filter(d => !d.pref.hidden)
  const names = designNames(snap.devices)
  const query = view.query ?? ""
  const matches = deviceMatcher(query, t)
  const shown = visible.filter(d => matches(d, names.get(d.key)))
  const open = (focus?: DeviceFocus) => navigate({section:"devices", focus, query})
  return <Tabs className="tray-sections" selectedKey={view.section}
      onSelectionChange={key => {
        const section = areas.find(([id]) => id === key)?.[0]
        if (section && section !== view.section) {
          navigate({ section })
          document.querySelector(".settings-tabs")?.closest(".workspace")?.scrollTo(0, 0)
        }
      }}>
    <Tabs.ListContainer>
      <Tabs.List aria-label={t("托盘分区")}>
        {areas.map(([id, Icon, label]) => <Tabs.Tab id={id} key={id}>
          <Icon size={16} aria-hidden /><span>{t(label)}</span><Tabs.Indicator />
        </Tabs.Tab>)}
      </Tabs.List>
    </Tabs.ListContainer>
    <Tabs.Panel id="icons" className="tray-section">
      <TrayDefaults snap={snap} names={names} change={change} save={save} />
    </Tabs.Panel>
    <Tabs.Panel id="taskbar" className="tray-section">
      <Card className="personal-panel taskbar-defaults">
        <div className="taskbar-default-controls">
          <Switch className="taskbar-toggle" aria-label={t("默认显示在任务栏")}
            isSelected={!!s.dock_enabled} onChange={dock_enabled => change({ dock_enabled })}>
            <Switch.Content className="flex gap-2 items-center">
              <PanelBottom size={17} aria-hidden />
              <span>{t("默认显示在任务栏")}</span>
              <Switch.Control><Switch.Thumb /></Switch.Control>
            </Switch.Content>
          </Switch>
          <div className="display-field">
            <span>{t("默认大小")}</span>
            <Options label={t("任务栏图标大小")} value={s.dock_icon_size ? "custom" : s.dock_size ?? "normal"}
              choices={[["compact", "紧凑"], ["normal", "标准"], ["large", "大号"], ["custom", "自定义"]]}
              select={size => change(size === "custom" ? { dock_icon_size: 20 } : { dock_size: size, dock_icon_size: 0 })} />
          </div>
        </div>
        <p className="display-caption">{snap.gameActive && s.game_hide
          ? t("游戏模式已暂时隐藏浮窗和任务栏图标。")
          : t("跟随全局的设备默认使用系统托盘，开启后也会显示在任务栏。")}</p>
        <div className="tray-profiles">
          <div className="tray-logic">
            <div className="flex flex-col gap-2">
              <strong>{t("显示内容")}</strong>
              <Options label={t("显示内容")} value={dock.label}
                choices={[["icon", "仅图标"], ["value", "图标和读数"], ["name", "图标、名称和读数"]]}
                select={dock_default_label => chooseDock({ dock_default_label })} />
            </div>
            <div className="dock-tuning">
              <Setting label={t("自动排列")} hint={t("靠近通知区域排列，保留手动位置。")}
                value={!!s.dock_auto} set={dock_auto => change({ dock_auto })} />
              {!!s.dock_icon_size && <SliderControl label={t("任务栏图标大小")} value={s.dock_icon_size}
                min={16} max={40} unit=" DIP" onCommit={dock_icon_size => change({ dock_icon_size })} />}
              <SliderControl label={t("图标线宽")} min={70} max={150} step={5} value={s.dock_symbol_weight ?? 100}
                onCommit={dock_symbol_weight => change({ dock_symbol_weight })} />
              {(s.dock_auto || snap.devices.some(d => d.pref.dock_auto)) &&
                <SliderControl label={t("图标间距")} min={0} max={32} unit=" DIP" value={s.dock_gap ?? 4}
                  onCommit={dock_gap => change({ dock_gap })} />}
            </div>
            <OutlineChoice rounded={s.dock_rounded_icons ?? true} set={dock_rounded_icons => change({ dock_rounded_icons })} />
            {(dock.style === "halo" || snap.devices.some(d => d.pref.dock_style === "halo")) && <>
              <div className="display-field">
                <strong>{t("图标＋电量环")}</strong>
                <Button size="sm" variant="ghost" onPress={() => change({
                  dock_ring_weight: 100, dock_ring_width: 4, dock_symbol_weight: 100, dock_ring_symbol: 100, dock_ring_track: 25,
                })}>{t("恢复默认")}</Button>
              </div>
              <div className="dock-tuning">
                <SliderControl label={t("电量环") + " · " + t("线宽")} min={3} max={10} unit="" value={Math.min(10, Math.round(dockRingWidth(s)))}
                  onCommit={dock_ring_width => change({ dock_ring_width, dock_ring_weight: 100 })} />
                <SliderControl label={t("图案大小")} min={75} max={110} step={5} value={s.dock_ring_symbol ?? 100}
                  onCommit={dock_ring_symbol => change({ dock_ring_symbol })} />
                <SliderControl label={t("轨道不透明度")} min={10} max={75} value={s.dock_ring_track ?? 25}
                  onCommit={dock_ring_track => change({ dock_ring_track })} />
              </div>
            </>}
            <Setting label={t("用短标签区分同类设备")} value={s.dock_distinguish !== false}
              set={dock_distinguish => change({ dock_distinguish })} />
            <Setting label={t("锁定任务栏和桌面图标位置")} value={!!s.dock_locked}
              set={dock_locked => change({ dock_locked })} />
          </div>
          <div className="tray-design-profile">
            <div className="display-field">
              <strong>{t("通用样式")}</strong>
              <Button variant="ghost" size="sm" onPress={() => chooseDock({
                dock_default_style:null, dock_default_color:null, dock_default_symbol_color:null, dock_default_digit_color:null, dock_default_label:null, dock_halo:false,
              })}>{t("恢复默认外观")}</Button>
            </div>
            <IconPresets dock style={dock.style} color={dock.style === "inline" && !s.dock_default_color
              ? ((snap.taskbarLight ?? !dark) ? "#19212d" : "#f8faff") : dock.color} levels={s.levels} dark={snap.taskbarLight == null ? dark : !snap.taskbarLight}
              symbolColor={dock.symbolColor} digitColor={dock.digitColor} showDigits={dock.label !== "icon"}
              setSymbol={dock_default_symbol_color => chooseDock({dock_default_symbol_color})}
              setDigits={dock_default_digit_color => chooseDock({dock_default_digit_color})}
              rounded={s.dock_rounded_icons} symbolWeight={s.dock_symbol_weight} ringWidth={dockRingWidth(s)}
              ringSymbol={s.dock_ring_symbol} ringTrack={s.dock_ring_track}
              automaticBar={!s.dock_default_color}
              setInline={() => chooseDock({dock_default_style:"inline", dock_halo:false,
                ...(dock.label === "icon" && {dock_default_label:"value"})})}
              setStyle={face => chooseDock({ dock_default_style:face, dock_halo:face === "halo" })}
              setColor={dock_default_color => chooseDock({ dock_default_color, ...(dock.style === "classic" && {dock_default_style:"battery"}) })} />
            {dockError && <p role="alert" className="text-danger">{dockError}</p>}
            <p className="display-caption">{t("点图标单独设计。修改通用样式会保留独立设计。")}</p>
          </div>
        </div>
      </Card>
      <TaskbarDevices snap={snap} names={names} open={open} />
    </Tabs.Panel>
    <Tabs.Panel id="devices" className="tray-section">
      <Card className="personal-panel display-panel">
        <div className="taskbar-device-tools">
          <Title icon={SlidersHorizontal} label={t("设备图标与显示位置")} />
          {(visible.length > 4 || query) && <DeviceSearch value={query}
            onChange={query => navigate({ section: "devices", query })} />}
        </div>
        <p className="display-caption">{t("显示位置、外观与悬停卡片仅影响对应设备。跟随全局时使用默认位置。")}</p>
        {shown.length ? <div className="device-placements">
          {shown.map(d => <DeviceRow key={d.key} d={d} devices={visible} label={names.get(d.key)} settings={s}
            taskbarLight={snap.taskbarLight} inspect={inspect} designHover={designHover}
            focused={d.key === view.focus?.key ? view.focus : undefined} expand={open} />)}
        </div> : <p className="display-caption">{t("未找到设备")}</p>}
      </Card>
    </Tabs.Panel>
    <Tabs.Panel id="rules" className="tray-section">
      <Card className="personal-panel">
        <Title icon={Eye} label={t("默认显示规则")} />
        <IconVisibilityDefaults settings={s} change={change} />
      </Card>
      {hoverRules}
      <VisibilityLinks devices={visible} names={names} open={open} />
    </Tabs.Panel>
  </Tabs>
}

function gameReadings(devices: Device[], settings: Settings) {
  const names = designNames(devices.filter(d => !d.pref.hidden))
  const rows = []
  for (const d of devices) {
    if (d.pref.hidden) continue
    const title = names.get(d.key)
    for (const item of d.gameCheck ?? []) {
      if ("chargeOnly" in item) {
        rows.push({ d, title, key:JSON.stringify([d.key, null]), low:false, reading:t("充电中") })
        continue
      }
      const cell = item.index == null ? undefined : d.batteries?.[item.index]
      if (item.index != null && (!cell || !cellReporting(cell))) continue
      const source: Device = cell ? {
        ...d, live:true, pendingReading:false, percent:cell.percent, level:cell.level ?? "",
        charging:cell.charging, full:cell.full, reportedFull:cell.full, inferredFull:cell.inferred_full,
        hardwareLow:item.hardwareLow, batteries:[cell], systemPower:undefined,
      } : d
      rows.push({
        d, title, key:JSON.stringify([d.key,item.index]), low:item.low,
        part:cell && cellName(cell.name, d.kind), reading:formatReading(source),
        label:status(source, deviceLevels(d, settings)),
      })
    }
  }
  // Keep the device order within each group. A low battery should not be
  // hidden below the scroll boundary when many receivers are connected.
  return rows.sort((a,b) => Number(b.low) - Number(a.low))
}

export function GameSettings({ snap, change, save, soundLink }: Props & {
  save: (p: Partial<Settings>) => Promise<void>
  soundLink: ReactNode
}) {
  const s = snap.settings
  const live = gameReadings(snap.devices, s)
  return <>
    <Card className="personal-panel">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <Title icon={Gamepad2} label={t("游戏模式")} />
        <span className="game-status" role="status" data-active={!!snap.gameActive}>
          {t(snap.gameActive ? "已开启" : s.game_mode === "auto" ? "等待全屏" : "已关闭")}
        </span>
      </div>
      <Options label={t("启动方式")} value={s.game_mode ?? "off"}
        choices={[["off", "不开启"], ["auto", "全屏自动"], ["on", "始终开启"]]}
        select={game_mode => change({ game_mode })} />
      <p className="text-muted">{t("全屏自动会跟随前台应用进入和退出，播放全屏视频也会触发。")}</p>
      <div className="game-field">
        <strong>{t("后台查询策略")}</strong>
        <Options label={t("后台查询策略")} value={s.game_performance ?? "balanced"}
          choices={[["normal","原有频率"],["balanced","平衡"],["quiet","低干扰"]]}
          select={game_performance => change({game_performance})} />
        <p>{t(s.game_performance === "normal" ? "游戏时沿用平时的查询频率。"
          : s.adaptive_poll === false ? "自适应轮询已关闭，当前沿用原有频率。"
          : s.game_performance === "quiet" ? "稳定设备主动查询至少间隔 30 秒，常规扫描至少间隔 120 秒。"
          : "稳定设备主动查询至少间隔 15 秒，常规扫描至少间隔 90 秒。")}</p>
        {s.game_performance !== "normal" && s.adaptive_poll !== false && <p>{t("输入繁忙时短暂推迟查询。低电、充电、连接确认和手动刷新优先。")}</p>}
      </div>
      <Setting label={t("收起桌面浮窗和任务栏图标")} hint={t("游戏电量浮窗单独控制。退出游戏模式后恢复桌面布局。")}
        value={s.game_hide ?? true} set={game_hide => change({game_hide})} />
      <div className="game-note"><ShieldCheck size={16} aria-hidden />
        <p>{t("游戏中暂停所有通知弹窗、悬停详情和自动更新检查。退出后只补发仍然有效且最紧急的一条提醒。")}</p>
      </div>
      {soundLink}
    </Card>
    <Card className="personal-panel">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <Title icon={Zap} label={t("开局前检查")} />
        <Button variant="ghost" size="sm" isDisabled={snap.polling} onPress={() => void call("action", { name: "refresh", data: {} })}>
          <RefreshCw size={14} className={snap.polling ? "animate-spin" : ""}/>{t("刷新")}
        </Button>
      </div>
      {live.length > 0 ? <div className="game-devices">{live.map(({d, key, title, part, label, reading, low}) => {
        const Icon = deviceIcon(d)
        return <div key={key}>
          <Icon size={18} aria-hidden />
          <span className="min-w-0 flex-1"><bdi>{title}</bdi>{part && <> · <bdi>{part}</bdi></>}</span>
          <span className={low ? "text-danger" : "text-muted"}>{label !== reading && label !== t("已连接") && label}</span>
          <strong className={low ? "text-danger" : ""}>{reading}</strong>
        </div>
      })}</div> : <p className="text-muted">{t("暂无实时读数")}</p>}
    </Card>
    <GameOverlaySettings snap={snap} save={save} />
    <SessionReadings snap={snap} />
  </>
}
