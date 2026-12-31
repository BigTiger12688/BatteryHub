import { Button, Card, Radio, RadioGroup } from "@heroui/react"
import { Blocks, Check, Moon, Palette, Sun, Activity, Play } from "lucide-react"
import { useContext, useLayoutEffect, useRef, useState, type CSSProperties } from "react"
import { effect } from "./interfaceMotion"
import { t } from "./i18n"
import type { Settings, Snapshot } from "./model"
import { palettePatch, palettes, selectedPalette } from "./palettes"
import { useDarkMode } from "./useAppTheme"
import { PixelMark } from "./PixelMark"
import { MotionContext, useCharge, useDeviceEffects } from "./useMotion"
import { ChargeTrack } from "./Devices"
import { sampleDevice } from "./StudioSample"
import "./theme-picker.css"

const groups = [false, true].map(dark => ({
  dark,
  choices: palettes.filter(item => item.dark === dark && !item.pixel),
}))
const pixels = palettes.filter(item => item.pixel)

type Props = {
  snap: Snapshot
  change: (patch: Partial<Settings>) => void
}

const motionChoices = [["auto", "跟随系统"], ["full", "完整"], ["reduced", "减弱"], ["off", "不开启"]] as const

function MotionOptions({ snap, change }: Props) {
  const [high, toggle] = useState(true)
  const preview = useRef<HTMLDivElement>(null)
  const mode = useContext(MotionContext)
  const last = useRef(high)
  useLayoutEffect(() => {
    if (last.current !== high && mode === "full" && preview.current) {
      effect(preview.current.querySelector("output"), {
        translate: [high ? "0 7px" : "0 -7px", "0 0", "0 0"],
        opacity: [.55, 1, 1], scale: [".85", "1.2", "1"],
      }, .5, 0, [0, .35, 1], "linear")
      effect(preview.current.querySelector("svg"), { scale: [".76", "1.16", "1"] }, .32)
    }
    last.current = high
  }, [high, mode])
  const sample = { ...sampleDevice(), percent: high ? 78 : 43 }
  const charge = useCharge(sample, true, preview)
  useDeviceEffects(preview, sample, false)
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
      <div className="motion-example" ref={preview}>
        <ChargeTrack value={sample.percent} frame={charge} />
        <span className="charge-delta" aria-hidden />
        <output aria-hidden>{Math.round(charge)}%</output>
        <Button size="sm" variant="secondary" onPress={() => toggle(previous => !previous)}>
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
  // Outline the OS default without preselecting a radio. Choosing that
  // same theme must still pin it against future OS theme changes.
  const active = selectedPalette(settings, dark)
  const selected = settings.dark == null ? "" : active.id
  const mode = useContext(MotionContext)
  const previous = useRef(selected)
  const wave = useRef<HTMLSpanElement>(null)
  useLayoutEffect(() => {
    const changed = selected !== previous.current
    previous.current = selected
    const ripple = wave.current
    const card = ripple?.closest(".theme-picker")
    if (!changed || mode !== "full" || !selected || !ripple || !card || document.hidden) return
    // Use the selected swatch as the origin for keyboard and pointer input.
    const dot = card.querySelector(".radio[data-selected] .radio__control")
    if (!dot) return
    const bounds = card.getBoundingClientRect()
    const origin = dot.getBoundingClientRect()
    ripple.style.left = origin.left + origin.width / 2 - bounds.left + "px"
    ripple.style.top = origin.top + origin.height / 2 - bounds.top + "px"
    const animation = effect(ripple, {
      opacity: [0, 1, .82, 0], scale: [".034", ".3", ".7", "1"],
    }, .86, 0, [0, .16, .53, 1], "linear")
    return () => animation?.stop()
  }, [mode, selected])
  const name = (item: typeof active) => t(item.zh)
  const swatch = (item: typeof active) => (
    <Radio key={item.id} value={item.id} aria-label={name(item)}
      data-palette-id={item.id}
      data-automatic={settings.dark == null && item === active || undefined}>
      <Radio.Content style={{
        "--sample-bg": item.background,
        "--sample-fg": item.foreground,
        "--sample-accent": item.accent,
      } as CSSProperties}>
        <PixelMark palette={item} />
        <Radio.Control>
          <Radio.Indicator>{item === active && <Check size={14} strokeWidth={3} />}</Radio.Indicator>
        </Radio.Control>
        <span title={name(item)}>{name(item)}</span>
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
      </div>
      <MotionOptions snap={snap} change={change} />
      <RadioGroup className="theme-choices" aria-label={t("主题配色")} orientation="horizontal"
        value={selected} onChange={id => change(palettePatch(id))}>
        {groups.map(group => {
          const Icon = group.dark ? Moon : Sun
          return (
            <div key={String(group.dark)} className="w-full min-w-0">
              <h3 className="mb-3 flex items-center gap-2 text-sm font-medium">
                <Icon size={15} aria-hidden />
                {t(group.dark ? "深色" : "浅色")}
              </h3>
              <div className="theme-swatches">
                {group.choices.map(swatch)}
              </div>
            </div>
          )
        })}
        <div className="w-full min-w-0">
          <h3 className="mb-3 flex items-center gap-2 text-sm font-medium">
            <Blocks size={15} aria-hidden />{t("像素风")}
            <span className="text-xs font-normal text-muted">{pixels.length}</span>
          </h3>
          <div className="theme-swatches pixel-swatches">{pixels.map(swatch)}</div>
        </div>
      </RadioGroup>
      <span className="palette-spread" aria-hidden>
        <span ref={wave} style={{ color: active.accent }} />
      </span>
    </Card>
  )
}
