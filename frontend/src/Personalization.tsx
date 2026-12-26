import { Button, Card, Switch } from "@heroui/react"
import {
  Gamepad2, Keyboard, Mouse, Mic, PanelBottom, RefreshCw, SlidersHorizontal,
  ShieldCheck, Zap, type LucideIcon,
} from "lucide-react"
import { t } from "./i18n"
import { DeviceRow, IconVisibilityDefaults, Options } from "./DeviceDisplay"
import { TrayDefaults } from "./TrayDefaults"
import { call, type Settings, type Snapshot } from "./model"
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

export function TraySettings({ snap, change, save, inspect, focusDevice, designHover }: Props & {
  save: (patch: Partial<Settings>) => Promise<void>
  inspect: (key: string) => void
  designHover: (key: string) => void
  focusDevice?: { key: string }
}) {
  const s = snap.settings
  const visible = snap.devices.filter(d => !d.pref.hidden)
  return <>
    <TrayDefaults snap={snap} change={change} save={save} />
    <Card className="personal-panel display-panel">
      <Title icon={SlidersHorizontal} label={t("设备图标与显示位置")} />
      <IconVisibilityDefaults settings={s} change={change} />
      <p className="display-caption">{t("展开“独立图标设计”可更改单台设备的显示规则和外观。悬停时，单设备图标显示详情，合并图标和固定浮窗显示列表。")}</p>
      {visible.length ? <div className="device-placements">
        {visible.map(d => <DeviceRow key={d.key} d={d} settings={s} inspect={inspect} designHover={designHover}
          focused={d.key === focusDevice?.key ? focusDevice : undefined} />)}
      </div> : <p className="display-caption">{t("未找到设备")}</p>}
    </Card>
    <Card className="personal-panel taskbar-defaults">
      <Title icon={PanelBottom} label={t("任务栏默认设置")} />
      <Setting label={t("默认显示在任务栏")} value={!!s.dock_enabled}
        hint={t("跟随全局的设备默认使用系统托盘，开启后也会显示在任务栏。")}
        set={dock_enabled => change({ dock_enabled })} />
      <div className="meter-sample" data-size={s.dock_size} aria-hidden>
        <div><Keyboard size="1.25em" />76%</div>
        <div><Mouse size="1.25em" />51%</div>
        <div><Mic size="1.15em" />90%</div>
      </div>
      <Options label={t("任务栏图标大小")} value={s.dock_size ?? "normal"}
        choices={[["compact", "紧凑"], ["normal", "标准"], ["large", "大号"]]}
        select={dock_size => change({ dock_size })} />
      <p className="text-muted">{t("拖动单个图标可跨屏移动。松开在任务栏上可嵌入，松开在桌面上可悬浮。")}</p>
      <p className="text-muted">{t("单击图标打开设备详情，右键打开托盘设置。")}</p>
      {snap.gameActive && s.game_hide && <p className="text-xs text-muted">{t("游戏模式已暂时隐藏浮窗和任务栏图标。")}</p>}
    </Card>
  </>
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
