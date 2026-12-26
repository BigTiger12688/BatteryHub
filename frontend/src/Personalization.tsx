import { useEffect, useState } from "react"
import { Button, Card, Switch } from "@heroui/react"
import {
  Battery, Check, Gamepad2, Keyboard, Mouse, Mic, PanelBottom, RefreshCw, SlidersHorizontal,
  ShieldCheck, Zap, type LucideIcon,
} from "lucide-react"
import { t } from "./i18n"
import { DeviceRow, IconVisibilityDefaults, Options, iconColors as colors } from "./DeviceDisplay"
import { call, type Settings, type Snapshot } from "./model"
import { Meter } from "./Levels"
import { deviceIcon } from "./Devices"
import { formatReading, lowReading } from "./reading"
import { deviceLevels } from "./thresholds"
import { useDarkMode } from "./useAppTheme"
import "./personalization.css"

type Props = { snap: Snapshot; change: (patch: Partial<Settings>) => void }
const faces = [["classic", "经典"], ["battery", "彩色电池"], ["ring", "圆环"], ["number", "数字"]] as const
const examples = ["mouse", "keyboard", "microphone", "headset", "gamepad"]
const symbols = [["device", "设备图标"], ["glyph", "彩色线稿"]] as const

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

function StylePicker({ snap, change }: Props) {
  const dark = useDarkMode(snap.settings.dark)
  const { tray_color = colors[0], tray_style = "classic" } = snap.settings
  const [samples, setSamples] = useState<number[][]>([])
  const [color, setColor] = useState(tray_color)
  useEffect(() => { setColor(tray_color) }, [tray_color])
  useEffect(() => {
    if (color === tray_color) return
    const timer = setTimeout(() => change({ tray_color: color }), 220)
    return () => clearTimeout(timer)
  }, [color, tray_color])
  useEffect(() => {
    let canceled = false
    const timer = setTimeout(() => {
      const sample = async (style: string, kind?: string) =>
        (await call<number[][]>("preview_meters", { levels: [20, 10, 5], style, color, kind, percent: 76, light: !dark }))[0]
      void Promise.all([
        ...faces.map(([style]) => sample(style)),
        ...symbols.flatMap(([style]) => examples.map(kind => sample(style, kind))),
      ]).then(data => { if (!canceled) setSamples(data) }).catch(() => {
        if (!canceled) setSamples([])
      })
    }, 45)
    return () => { canceled = true; clearTimeout(timer) }
  }, [color, dark])
  return <>
    <div>
      <p className="mb-2 font-medium">{t("图标样式")}</p>
      <div className="tray-faces" role="group" aria-label={t("图标样式")}>
        {faces.map(([style, name], i) => <button key={style} aria-pressed={tray_style === style}
          onClick={() => change({ tray_style: style })}>
          {samples[i] ? <Meter pixels={samples[i]} size={28} /> : <Battery size={25} />}
          <span>{t(name)}</span>
        </button>)}
        {symbols.map(([style, label], row) => <button key={style} className="tray-device-face" aria-pressed={tray_style === style}
          onClick={() => change({ tray_style: style })}>
          <span>{t(label)}</span>
          <span className="flex flex-wrap items-center justify-center gap-3" aria-hidden>
            {samples.length ? examples.map((kind, i) =>
              <Meter key={kind} pixels={samples[i + faces.length + row * examples.length]} size={24} />
            ) : <><Mouse /><Keyboard /><Mic /></>}
          </span>
        </button>)}
      </div>
      {tray_style === "device" && <p className="mt-2 text-xs leading-5 text-muted">
        {snap.settings.tray_mode === "device" ? t("每台设备按类型显示图标，底部短线表示电量。")
          : t("显示电量最低的设备图标，底部短线表示电量。")}
      </p>}
      {tray_style === "glyph" && <p className="mt-2 text-xs leading-5 text-muted">
        {t("仅显示设备轮廓，低电时变色。悬停查看电量。")}
      </p>}
    </div>
    {tray_style !== "classic" && <div className="flex flex-col gap-2">
      <div className="flex items-center justify-between">
        <p className="font-medium">{t("图标颜色")}</p>
        <span className="font-mono text-xs text-muted">{color.toUpperCase()}</span>
      </div>
      <div className="tray-swatches" role="group" aria-label={t("图标颜色")}>
        {colors.map(c => <button key={c} aria-label={c} aria-pressed={color === c}
          style={{background: c}} onClick={() => { setColor(c); change({ tray_color: c }) }}>
          {color === c && <Check size={15} color="#14181b" strokeWidth={3} />}
        </button>)}
        <input type="color" value={color} aria-label={t("自定义颜色")} title={t("自定义颜色")}
          onChange={e => setColor(e.target.value)} />
      </div>
      <p className="text-xs leading-5 text-muted">{t("低电量时自动改用黄、橙、红三档警示色。")}</p>
    </div>}
  </>
}

export function TraySettings({ snap, change, inspect, focusDevice, designHover }: Props & {
  inspect: (key: string) => void
  designHover: (key: string) => void
  focusDevice?: { key: string }
}) {
  const s = snap.settings
  const visible = snap.devices.filter(d => !d.pref.hidden)
  return <>
    <Card className="personal-panel display-panel">
      <Title icon={SlidersHorizontal} label={t("设备图标与显示位置")} />
      <IconVisibilityDefaults settings={s} change={change} />
      <p className="display-caption">{t("展开“独立图标设计”可更改单台设备的显示规则和外观。悬停时，单设备图标显示详情，合并图标和固定浮窗显示列表。")}</p>
      {visible.length ? <div className="device-placements">
        {visible.map(d => <DeviceRow key={d.key} d={d} settings={s} inspect={inspect} designHover={designHover}
          focused={d.key === focusDevice?.key ? focusDevice : undefined} />)}
      </div> : <p className="display-caption">{t("未找到设备")}</p>}
    </Card>
    <Card className="personal-panel">
      <Title icon={Battery} label={t("托盘默认样式")} />
      <Options label={t("托盘模式")} value={s.tray_mode ?? "single"}
        choices={[["single", "单个图标"], ["device", "每台设备一个图标"]]}
        select={tray_mode => change({ tray_mode })} />
      <p className="text-muted">{s.tray_mode === "device"
        ? t("点击图标查看对应设备。新图标可能会收进 Windows 的隐藏图标菜单。")
        : t("单独指定系统托盘或自定义托盘外观的设备仍有独立图标，其余设备共用一个图标显示最低电量。")}</p>
      <StylePicker snap={snap} change={change} />
    </Card>
    <Card className="personal-panel">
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
