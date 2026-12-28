import { Button, Label, Slider, Switch, Tooltip } from "@heroui/react"
import { ArrowDown, ArrowLeft, ArrowRight, ArrowUp, RotateCcw, RotateCw } from "lucide-react"
import { t } from "./i18n"
import { baseGauge, type GaugeStyle } from "./StudioLayers"
import "./GaugeTools.css"

const directions = [
  [ArrowRight, "从左到右", false, false], [ArrowLeft, "从右到左", false, true],
  [ArrowUp, "从下到上", true, false], [ArrowDown, "从上到下", true, true],
] as const
const arcs = [
  [360, 0, "整圆", "M10 2a8 8 0 1 1 0 16a8 8 0 1 1 0-16"],
  [270, 225, "仪表弧", "M4.34 15.66a8 8 0 1 1 11.32 0"],
  [180, 270, "半圆", "M2 14a8 8 0 0 1 16 0"],
] as const

type Props = {
  ring: boolean
  value?: GaugeStyle
  markers?: boolean
  dense?: boolean
  change: (value: GaugeStyle, merge?: string) => void
}

export function GaugeTools({ring, value, markers = false, dense, change}: Props) {
  const g = value ?? { ...baseGauge, markers }
  function range(key: "segments" | "gap" | "span" | "start", label: string, min: number, max: number, suffix = "") {
    return <Slider value={g[key]} minValue={min} maxValue={max} step={1} aria-label={t(label)}
      onChange={n => typeof n === "number" && change({ ...g, [key]: n }, "gauge-" + key)}>
      <Label>{t(label)}</Label><Slider.Output>{() => g[key] + suffix}</Slider.Output>
      <Slider.Track><Slider.Fill /><Slider.Thumb /></Slider.Track>
    </Slider>
  }
  function reverseRing(reverse: boolean) {
    if (g.reverse === reverse) return
    // Reverse an open arc in place, keeping its two physical endpoints.
    const start = (g.start + (g.reverse ? -g.span : g.span) + 360) % 360
    change({ ...g, reverse, start })
  }
  return <div className="gauge-settings">
    <div className="gauge-directions" role="group" aria-label={t("填充方向")}>
      {ring ? [false,true].map(reverse => {
        const Icon = reverse ? RotateCcw : RotateCw
        const active = g.reverse === reverse
        return <Button key={String(reverse)} size="sm" aria-pressed={active} onPress={() => reverseRing(reverse)}
          variant={active ? "secondary" : "ghost"}><Icon size={15} />{t(reverse ? "逆时针" : "顺时针")}</Button>
      }) : directions.map(([Icon, label, vertical, reverse]) => {
        const active = g.vertical === vertical && g.reverse === reverse
        return <Tooltip delay={250} key={label}>
          <Button size="sm" aria-pressed={active} aria-label={t(label)}
            onPress={() => change({ ...g, vertical, reverse })} variant={active ? "secondary" : "ghost"}>
            <Icon size={16} aria-hidden />
          </Button>
          <Tooltip.Content>{t(label)}</Tooltip.Content>
        </Tooltip>
      })}
    </div>
    {ring && <>
      <div className="gauge-directions" role="group" aria-label={t("圆弧形状")}>
        {arcs.map(([span, angle, label, path]) => {
          const start = (angle + (g.reverse ? span : 0)) % 360
          const active = g.span === span && g.start === start
          return <Tooltip delay={250} key={span}>
            <Button size="sm" aria-label={t(label)} aria-pressed={active}
              variant={active ? "secondary" : "ghost"} onPress={() => change({ ...g, span, start })}>
              <svg viewBox="0 0 20 20" aria-hidden width={18} height={18}><path d={path} stroke="currentColor"
                strokeWidth={2.8} strokeLinecap="round" fill="none" /></svg>
            </Button>
            <Tooltip.Content>{t(label)}</Tooltip.Content>
          </Tooltip>
        })}
      </div>
      {range("start", "起点角度",0,359,"°")}
      {range("span", "圆弧角度",15,360,"°")}
    </>}
    {range("segments","分段数",1,40)}
    {g.segments > 1 && range("gap","分段间距",0,70,"%")}
    {dense && <p>{t("在 16 像素下分段较密。可减少分段数或调整间距。")}</p>}
    <Switch className="w-full" aria-label={t("区分 0% 和“暂无读数”")} isSelected={g.markers}
      onChange={markers => change({ ...g, markers })}>
      <Switch.Content className="w-full justify-between gap-1">
        <span>{t("区分 0% 和“暂无读数”")}</span>
        <Switch.Control><Switch.Thumb /></Switch.Control>
      </Switch.Content>
    </Switch>
  </div>
}
