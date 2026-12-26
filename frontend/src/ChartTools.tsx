import { Button, Label, ListBox, Select, Slider } from "@heroui/react"
import { AreaChart, ChartColumn, ChartLine, ChartNoAxesGantt, type LucideIcon } from "lucide-react"
import { t } from "./i18n"
import { period, useSeries, type Source } from "./StudioHistory"
import { chartMetrics, chartModes, chartWindows, type ChartMetric, type ChartMode, type ChartStyle } from "./StudioLayers"
import "./ChartTools.css"

const modes: Record<ChartMode, [LucideIcon, string]> = {
  line: [ChartLine, "折线"], area: [AreaChart, "面积"],
  step: [ChartNoAxesGantt, "阶梯"], bars: [ChartColumn, "柱状"],
}
const metrics: Record<ChartMetric, string> = {
  range: "时间与区间", high: "最高电量",
  low: "最低电量", change: "净变化", period: "时间范围",
}
const options = [
  ["auto", "自适应纵轴"], ["grid", "参考线"],
  ["dots", "采样点"], ["charging", "充电着色"],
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
    {!stat && <div className="chart-modes" role="group" aria-label={t("图表类型")}>
      {chartModes.map(mode => {
        const [Icon, label] = modes[mode]
        return <Button size="sm" key={mode} variant={c.mode === mode ? "secondary" : "ghost"}
          aria-pressed={c.mode === mode} onPress={() => change({ ...c, mode })}>
          {mode === "step" ? <svg width="17" height="17" viewBox="0 0 20 20" fill="none" aria-hidden>
            <path d="M2 15H8V9H13V4H18" stroke="currentColor" strokeLinecap="round" strokeLinejoin="round" strokeWidth="1.8" />
          </svg> : <Icon size={17} aria-hidden />}{t(label)}
        </Button>
      })}
    </div>}
    {selectMetric && <Select aria-label={t("统计内容")} value={metric ?? "range"}
      onChange={id => { if (id != null) selectMetric(id as ChartMetric) }}>
      <Label>{t("统计内容")}</Label>
      <Select.Trigger><Select.Value /><Select.Indicator /></Select.Trigger>
      <Select.Popover><ListBox>{chartMetrics.map(k => {
        const label = t(metrics[k])
        return <ListBox.Item key={k} id={k} textValue={label}>{label}<ListBox.ItemIndicator /></ListBox.Item>
      })}</ListBox></Select.Popover>
    </Select>}
    <Select aria-label={t("历史范围")} value={String(c.hours)}
      onChange={id => { if (id != null) change({ ...c, hours: Number(id) }) }}>
      <Label>{t("历史范围")}</Label>
      <Select.Trigger><Select.Value /><Select.Indicator /></Select.Trigger>
      <Select.Popover><ListBox>{chartWindows.map(h =>
        <ListBox.Item key={h} id={String(h)} textValue={period(h)}>
          {period(h)}<ListBox.ItemIndicator />
        </ListBox.Item>)}</ListBox></Select.Popover>
    </Select>
    {!stat && <>
      <Slider className="chart-line-width" value={c.width} minValue={1} maxValue={16}
        onChange={width => typeof width === "number" && change({ ...c, width }, "chart-width")}>
        <Label>{c.mode === "bars" ? t("柱宽") : t("线宽")}</Label>
        <Slider.Output /><Slider.Track><Slider.Fill /><Slider.Thumb /></Slider.Track>
      </Slider>
      <div className="chart-flags">
        {options.map(([key, label]) => {
          const selected = !!c[key]
          return <Button key={key} size="sm" variant={selected ? "secondary" : "ghost"} aria-pressed={selected}
            onPress={() => change({ ...c, [key]: key === "charging" ? selected ? "" : "#20b889" : !selected })}>
            {t(label)}
          </Button>
        })}
      </div>
      {c.charging && <label className="shape-command">
        <span>{t("充电段颜色")}</span><code>{c.charging.toUpperCase()}</code>
        <input type="color" value={c.charging} aria-label={t("充电段颜色")}
          onChange={e => change({ ...c, charging: e.target.value }, "chart-charge")} />
      </label>}
    </>}
    {metric !== "period" && <p className="chart-source">
      {sample ? t("示例曲线。应用后按每台设备的记录绘制。") :
        [source.d.title, hint || t("使用此设备的电量记录")].join(" · ")}
      {!record && " " + t("请在「监控与提醒」中开启「记录电量变化」。")}
    </p>}
  </div>
}
