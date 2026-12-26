import { Button, Card, Radio, RadioGroup } from "@heroui/react"
import { Blocks, Check, Monitor, Moon, Palette, Sun, Activity, Play } from "lucide-react"
import { useState, type CSSProperties } from "react"
import { t } from "./i18n"
import type { Settings, Snapshot } from "./model"
import { palettePatch, palettes, selectedPalette } from "./palettes"
import { useDarkMode } from "./useAppTheme"
import { PixelMark } from "./PixelMark"
import { useCharge } from "./useMotion"
import { sampleDevice } from "./StudioSample"
import "./theme-picker.css"

const modes = [
  [null, "跟随系统", Monitor],
  [false, "浅色", Sun],
  [true, "深色", Moon],
] as const

const groups = [false, true].map(dark => ({
  dark,
  choices: palettes.filter(item => item.dark === dark && !item.pixel),
}))
const pixels = palettes.filter(item => item.pixel)

type Props = {
  snap: Snapshot
  change: (patch: Partial<Settings>) => void
}

export function AppearanceMode({ snap, change }: Props) {
  return (
    <div className="mode-buttons" role="group" aria-label={t("外观模式")}>
      {modes.map(([value, label, Icon]) => (
        <Button key={label} variant="ghost" size="sm" aria-pressed={snap.settings.dark === value}
          onPress={() => change({ dark: value })}>
          <Icon size={15} aria-hidden />
          {t(label)}
        </Button>
      ))}
    </div>
  )
}

const motionChoices = [["auto", "跟随系统"], ["full", "完整"], ["reduced", "减弱"], ["off", "关闭"]] as const

function MotionOptions({ snap, change }: Props) {
  const [high, toggle] = useState(true)
  const charge = useCharge({ ...sampleDevice(), percent: high ? 78 : 43 })
  const selected = snap.settings.motion ?? "auto"
  return <>
    <div className="motion-options">
      <span className="flex items-center gap-2 text-sm font-medium">
        <Activity size={16} aria-hidden className="text-accent" />{t("界面动效")}
      </span>
      <div className="mode-buttons" role="group" aria-label={t("界面动效")}>
        {motionChoices.map(([motion, label]) =>
          <Button key={motion} size="sm" variant="ghost" aria-pressed={selected === motion}
            onPress={() => change({ motion })}>{t(label)}</Button>)}
      </div>
      <div className="motion-example">
        <span className="charge-track" aria-hidden><span style={{ width: charge + "%" }} /></span>
        <output aria-hidden>{Math.round(charge)}%</output>
        <Button size="sm" variant="secondary" onPress={() => toggle(!high)}>
          <Play size={13} />{t("模拟电量变化")}
        </Button>
      </div>
    </div>
    <p className="text-xs leading-5 text-muted">{snap.gameActive && selected !== "off" ?
      t("游戏中已减弱动效，退出游戏后恢复选择。") :
      t("减弱时只保留短暂的颜色和明暗变化。游戏中自动减弱，关闭后始终静止。")}</p>
  </>
}

export function ThemePicker({ snap, change }: Props) {
  const { settings } = snap
  const dark = useDarkMode(settings.dark)
  const active = selectedPalette(settings, dark)
  const name = (item: typeof active) => t(item.zh)
  const swatch = (item: typeof active) => (
    <Radio key={item.id} value={item.id} aria-label={name(item)}>
      <Radio.Content style={{
        "--sample-bg": item.background,
        "--sample-fg": item.foreground,
        "--sample-accent": item.accent,
      } as CSSProperties}>
        <PixelMark palette={item} />
        <Radio.Control>
          <Radio.Indicator>{item === active && <Check size={14} strokeWidth={3} />}</Radio.Indicator>
        </Radio.Control>
        <span title={item.name}>{name(item)}</span>
      </Radio.Content>
    </Radio>
  )
  return (
    <Card className="theme-picker min-w-0 gap-5 p-5">
      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
        <Card.Title className="flex items-center gap-2">
          <Palette size={17} aria-hidden className="text-accent" />
          {t("主题配色")}
          <span className="text-xs font-normal text-muted">{palettes.length}</span>
        </Card.Title>
        <AppearanceMode snap={snap} change={change} />
      </div>
      <MotionOptions snap={snap} change={change} />
      <RadioGroup className="theme-choices" aria-label={t("主题配色")} orientation="horizontal"
        value={active.id} onChange={id => change(palettePatch(id, dark))}>
        <div className="w-full min-w-0">
          <h3 className="mb-3 flex items-center gap-2 text-sm font-medium">
            <Blocks size={15} aria-hidden />{t("像素风")}
            <span className="text-xs font-normal text-muted">{pixels.length}</span>
          </h3>
          <div className="theme-swatches pixel-swatches">{pixels.map(swatch)}</div>
        </div>
        {groups.map(group => {
          const chosen = selectedPalette(settings, group.dark)
          const Icon = group.dark ? Moon : Sun
          return (
            <div key={String(group.dark)} className="w-full min-w-0">
              <h3 className="mb-3 flex items-center gap-2 text-sm font-medium">
                <Icon size={15} aria-hidden />
                {t(group.dark ? "深色" : "浅色")}
                <span className="text-xs font-normal text-muted">{name(chosen)}</span>
              </h3>
              <div className="theme-swatches">
                {group.choices.map(swatch)}
              </div>
            </div>
          )
        })}
      </RadioGroup>
      <Card.Description>{t("浅色和深色各记住一套配色。USB 抓包始终使用黑绿配色。")}</Card.Description>
    </Card>
  )
}
