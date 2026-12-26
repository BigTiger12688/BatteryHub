import { Button, Label, ListBox, Select, Slider } from "@heroui/react"
import { AreaChart, ChartColumn, ChartLine, ChartNoAxesGantt, type LucideIcon } from "lucide-react"
import { localeCode } from "./i18n"
import { period, useSeries, type Source } from "./StudioHistory"
import { chartMetrics, chartModes, chartWindows, type ChartMetric, type ChartMode, type ChartStyle } from "./StudioLayers"
import "./ChartTools.css"

const tr = (zh: string, en: string) => localeCode().startsWith("zh") ? zh : en
const modes: Record<ChartMode, [LucideIcon, string, string]> = {
  line: [ChartLine, "折线", "Line"], area: [AreaChart, "面积", "Area"],
  step: [ChartNoAxesGantt, "阶梯", "Step"], bars: [ChartColumn, "柱状", "Bars"],
}
const metrics: Record<ChartMetric, [string, string]> = {
  range: ["时间与区间", "Period and range"], high: ["最高电量", "High"],
  low: ["最低电量", "Low"], change: ["净变化", "Net change"], period: ["时间范围", "Period"],
}
const options = [
  ["auto", "自适应纵轴", "Fit range"], ["grid", "参考线", "Grid"],
  ["dots", "采样点", "Points"], ["charging", "充电着色", "Charge color"],
] as const

type Props = Source & {
  value: ChartStyle
  native?: boolean
  metric?: ChartMetric
  selectMetric?: (metric: ChartMetric) => void
  change: (chart: ChartStyle, merge?: string) => void
}

export function ChartTools({ value: c, change, native, metric, selectMetric, ...source }: Props) {
  const { hint, sample } = useSeries(source, c.hours, !native)
  const { record } = source
  const stat = selectMetric != null
  return <div className="chart-inspector">
    {!stat && <div className="chart-modes" role="group" aria-label={tr("图表类型", "Chart type")}>
      {chartModes.map(mode => {
        const [Icon, zh, en] = modes[mode]
        return <Button size="sm" key={mode} variant={c.mode === mode ? "secondary" : "ghost"}
          aria-pressed={c.mode === mode} onPress={() => change({ ...c, mode })}>
          {mode === "step" ? <svg width="17" height="17" viewBox="0 0 20 20" fill="none" aria-hidden>
            <path d="M2 15H8V9H13V4H18" stroke="currentColor" strokeLinecap="round" strokeLinejoin="round" strokeWidth="1.8" />
          </svg> : <Icon size={17} aria-hidden />}{tr(zh,en)}
        </Button>
      })}
    </div>}
    {selectMetric && <Select aria-label={tr("统计内容", "Statistic")} value={metric ?? "range"}
      onChange={id => { if (id != null) selectMetric(id as ChartMetric) }}>
      <Label>{tr("统计内容", "Statistic")}</Label>
      <Select.Trigger><Select.Value /><Select.Indicator /></Select.Trigger>
      <Select.Popover><ListBox>{chartMetrics.map(k => {
        const label = tr(...metrics[k])
        return <ListBox.Item key={k} id={k} textValue={label}>{label}<ListBox.ItemIndicator /></ListBox.Item>
      })}</ListBox></Select.Popover>
    </Select>}
    <Select aria-label={tr("历史范围", "History range")} value={String(c.hours)}
      onChange={id => { if (id != null) change({ ...c, hours: Number(id) }) }}>
      <Label>{tr("历史范围", "History range")}</Label>
      <Select.Trigger><Select.Value /><Select.Indicator /></Select.Trigger>
      <Select.Popover><ListBox>{chartWindows.map(h =>
        <ListBox.Item key={h} id={String(h)} textValue={period(h)}>
          {period(h)}<ListBox.ItemIndicator />
        </ListBox.Item>)}</ListBox></Select.Popover>
    </Select>
    {!stat && <>
      <Slider className="chart-line-width" value={c.width} minValue={1} maxValue={16}
        onChange={width => typeof width === "number" && change({ ...c, width }, "chart-width")}>
        <Label>{c.mode === "bars" ? tr("柱宽", "Bar width") : tr("线宽", "Line width")}</Label>
        <Slider.Output /><Slider.Track><Slider.Fill /><Slider.Thumb /></Slider.Track>
      </Slider>
      <div className="chart-flags">
        {options.map(([key, zh, en]) => {
          const selected = !!c[key]
          return <Button key={key} size="sm" variant={selected ? "secondary" : "ghost"} aria-pressed={selected}
            onPress={() => change({ ...c, [key]: key === "charging" ? selected ? "" : "#20b889" : !selected })}>
            {tr(zh,en)}
          </Button>
        })}
      </div>
      {c.charging && <label className="shape-command">
        <span>{tr("充电段颜色", "Charge color")}</span><code>{c.charging.toUpperCase()}</code>
        <input type="color" value={c.charging} aria-label={tr("充电段颜色", "Charging segment color")}
          onChange={e => change({ ...c, charging: e.target.value }, "chart-charge")} />
      </label>}
    </>}
    {metric !== "period" && <p className="chart-source">
      {sample ? tr("示例曲线。应用后按每台设备的记录绘制。", "Example only. Saved charts use each device’s readings.") :
        [source.d.title, hint || tr("使用此设备的电量记录", "Recorded battery history")].join(" · ")}
      {!record && " " + tr("请在「监控与提醒」中开启「记录电量变化」。", "Enable recording in Monitoring & alerts.")}
    </p>}
  </div>
}
