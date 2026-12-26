import type { ReactNode } from "react"
import { Button, Card, Switch, Tabs } from "@heroui/react"
import {
  Battery, ChevronRight, Eye, Gamepad2, Keyboard, Monitor, Mouse, Mic, PanelBottom, RefreshCw, SlidersHorizontal,
  ShieldCheck, Zap, type LucideIcon,
} from "lucide-react"
import { t } from "./i18n"
import { DeviceRow, IconVisibilityDefaults, Options, type DeviceFocus } from "./DeviceDisplay"
import { TrayDefaults } from "./TrayDefaults"
import { call, type Device, type Settings, type Snapshot } from "./model"
import { deviceIcon } from "./Devices"
import { formatReading, lowReading } from "./reading"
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
}

const areas = [
  ["icons", Battery, "托盘图标"],
  ["taskbar", PanelBottom, "任务栏与屏幕"],
  ["devices", SlidersHorizontal, "设备设置"],
  ["rules", Eye, "显示规则"],
] as const

function DeviceLinks({ devices, panel, open }: {
  devices: Device[]; panel: "position" | "visibility"; open: (target: DeviceFocus) => void
}) {
  if (!devices.length) return null
  return <Card className="personal-panel tray-device-links">
    <Title icon={panel === "position" ? Monitor : SlidersHorizontal}
      label={t(panel === "position" ? "各设备的屏幕位置" : "单台设备例外")} />
    <div>
      {devices.map(d => {
        const Icon = deviceIcon(d)
        const state = (v?: boolean | null) => t(v == null ? "跟随全局" : v ? "显示" : "隐藏")
        const summary = panel === "position" ? d.taskbar
          ? t(d.taskbar.floating ? "桌面悬浮" : "任务栏") + " · " + t("显示器") + " " + d.taskbar.display
          : t("当前未显示在任务栏。")
          : t("未连接时") + " " + state(d.pref.show_offline_icons) + " · " +
            t("休眠时") + " " + state(d.pref.show_sleeping_icons)
        return <div className="tray-device-link" key={d.key}>
          <Icon size={18} aria-hidden />
          <div className="min-w-0">
            <strong className="block truncate" title={d.title}>{d.title}</strong>
            <p className="display-caption">{summary}</p>
          </div>
          <Button variant="secondary" size="sm" aria-label={d.title + " · " + t(panel === "position" ? "位置与大小" : "休眠与离线")}
            onPress={() => open({ key: d.key, panel })}>
            {t(panel === "position" ? "调整位置" : "修改规则")}<ChevronRight size={14} />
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
  const s = snap.settings
  const visible = snap.devices.filter(d => !d.pref.hidden)
  const open = (focus?: DeviceFocus) => navigate({section:"devices", focus})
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
      <TrayDefaults snap={snap} change={change} save={save} />
    </Tabs.Panel>
    <Tabs.Panel id="taskbar" className="tray-section">
      <Card className="personal-panel taskbar-defaults">
        <Title icon={PanelBottom} label={t("任务栏默认设置")} />
        <Setting label={t("默认显示在任务栏")} value={!!s.dock_enabled}
          hint={t("跟随全局的设备默认使用系统托盘，开启后也会显示在任务栏。")}
          set={dock_enabled => change({ dock_enabled })} />
        <div className="display-field">
          <span>{t("任务栏图标大小")}</span>
          <Options label={t("任务栏图标大小")} value={s.dock_size ?? "normal"}
            choices={[["compact", "紧凑"], ["normal", "标准"], ["large", "大号"]]}
            select={dock_size => change({ dock_size })} />
        </div>
        <div className="meter-sample" data-size={s.dock_size} aria-hidden>
          <div><Keyboard size="1.25em" />76%</div>
          <div><Mouse size="1.25em" />51%</div>
          <div><Mic size="1.15em" />90%</div>
        </div>
        <p className="display-caption">{t("拖动单个图标可跨屏移动。松开在任务栏上可嵌入，松开在桌面上可悬浮。")}</p>
        {snap.gameActive && s.game_hide && <p className="display-caption">{t("游戏模式已暂时隐藏浮窗和任务栏图标。")}</p>}
      </Card>
      <DeviceLinks devices={visible} panel="position" open={open} />
    </Tabs.Panel>
    <Tabs.Panel id="devices" className="tray-section">
      <Card className="personal-panel display-panel">
        <Title icon={SlidersHorizontal} label={t("设备图标与显示位置")} />
        <p className="display-caption">{t("显示位置、外观与悬停卡片仅影响对应设备。跟随全局时使用默认位置。")}</p>
        {visible.length ? <div className="device-placements">
          {visible.map(d => <DeviceRow key={d.key} d={d} settings={s} inspect={inspect} designHover={designHover}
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
      <DeviceLinks devices={visible} panel="visibility" open={open} />
    </Tabs.Panel>
  </Tabs>
}

export function GameSettings({ snap, change }: Props) {
  const s = snap.settings
  const live = snap.devices.filter(d => d.live && !d.pref.hidden)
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
      <Setting label={t("保留即将耗尽提醒")} hint={t("遵循每台设备的最低提醒阈值和静音设置。")}
        value={s.game_emergency ?? true} set={game_emergency => change({game_emergency})} />
      <Setting label={t("隐藏浮窗和任务栏图标")} hint={t("退出游戏模式后恢复原来的固定位置和显示设置。")}
        value={s.game_hide ?? true} set={game_hide => change({game_hide})} />
      <div className="game-note"><ShieldCheck size={16} aria-hidden />
        <p>{t("监测继续，普通提醒和自动更新检查暂缓。退出后仅补发仍然有效且最紧急的一条提醒。")}</p>
      </div>
    </Card>
    <Card className="personal-panel">
      <div className="flex flex-wrap items-center justify-between gap-2">
        <Title icon={Zap} label={t("开局前检查")} />
        <Button variant="ghost" size="sm" isDisabled={snap.polling} onPress={() => void call("action", { name: "refresh", data: {} })}>
          <RefreshCw size={14} className={snap.polling ? "animate-spin" : ""}/>{t("刷新")}
        </Button>
      </div>
      {live.length > 0 ? <div className="game-devices">{live.map(d => {
        const Icon = deviceIcon(d)
        const low = !d.charging && (lowReading(d, deviceLevels(d, s)[0]) || d.hardwareLow)
        return <div key={d.key}>
          <Icon size={18} aria-hidden />
          <span className="min-w-0 flex-1">{d.title}</span>
          <span className={low ? "text-danger" : "text-muted"}>{d.charging ? t("充电中") : low ? t("电量偏低") : ""}</span>
          <strong className={low ? "text-danger" : ""}>{formatReading(d)}</strong>
        </div>
      })}</div> : <p className="text-muted">{t("暂无实时读数")}</p>}
    </Card>
  </>
}
