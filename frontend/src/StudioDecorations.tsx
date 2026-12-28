import { Label, ListBox, Select, Switch } from "@heroui/react"
import { Check, CircleDot, CircleDashed, Ellipsis, Minus, Moon, TriangleAlert, Zap } from "lucide-react"
import type { Layer } from "./CardStudioLayout"
import type { Device, Levels } from "./model"
import { lowReading, waitingForSignal } from "./reading"
import { t } from "./i18n"

type Props = {
  item: Layer; device: Device; current: boolean; limits: Levels; alerts: boolean; label: string
}

function StatusLight({ item, device: d, label, current, limits }: Props) {
  const [Glyph, color, state] = waitingForSignal(d) ? [CircleDashed, "muted", "waiting"] as const :
    !d.connected ? [Minus, "muted", "offline"] as const :
    d.asleep ? [Moon, "muted", "sleep"] as const :
    !current ? d.readingReason === "charging" ? [Zap, "accent-ink", "charging"] as const
      : [Ellipsis, "muted", "waiting"] as const :
    d.hardwareLow ? [TriangleAlert, "danger", "low"] as const :
    d.inferredFull ? [CircleDashed, "success", "estimated"] as const :
    d.full ? [Check, "success", "full"] as const :
    d.charging ? [Zap, "accent-ink", "charging"] as const :
    lowReading(d, limits[0]) ? [TriangleAlert, "danger", "low"] as const :
    [CircleDot, "success", "online"] as const
  return <svg width="100%" height="100%" viewBox="0 0 28 28" data-state={state} role="img"
    style={{color:item.color || "var(--"+color+")"}} aria-label={label}>
    <title>{label}</title>
    <circle cx="14" cy="14" r="14" fill="currentColor" opacity=".13" />
    <Glyph x={5} y={5} width={18} height={18} strokeWidth={2.6} aria-hidden />
  </svg>
}

function BatteryScale({ item:{w,h}, device:d, limits, current, alerts, label }: Props) {
  const tip = Math.min(h*.3, w*.04, 5)
  const x = (n:number) => tip + (w-2*tip)*n/100
  const live = current && !d.level && d.percent >= 0 && d.percent <= 100
  const ticks = w < 72 ? 4 : w < 150 ? 10 : 20
  const title = (live ? d.percent+"%" : label) + (alerts ? " · "+t("低电提醒")+" "+limits.join("% / ")+"%" : "")
  return <svg width="100%" height="100%" viewBox={`0 0 ${w} ${h}`} preserveAspectRatio="none" role="img" aria-label={title}>
    <title>{title}</title>
    <path d={`M${tip} ${h*.46}H${w-tip}`} stroke="currentColor" opacity=".48" />
    {Array.from({length:ticks+1},(_,i) => <line key={i} x1={x(100*i/ticks)} x2={x(100*i/ticks)}
      y1={h*.46} y2={h*(i%Math.max(1,ticks/2) ? .7 : .95)} stroke="currentColor" opacity=".55" />)}
    {alerts && limits.map((n,i) => <line key={i} data-limit={n} x1={x(n)} x2={x(n)} y1={h*.46} y2={h}
      stroke="var(--warning-ink)" strokeWidth={1.8} />)}
    {live && <path data-percent={d.percent} d={`M${x(d.percent)} ${h*.44}l${-tip} ${-tip}v${tip-h*.44}h${2*tip}v${h*.44-tip}Z`}
      fill="currentColor" />}
  </svg>
}

export function StudioDecoration(props:Props) {
  const {item} = props
  if (item.kind === "statusLight") return <StatusLight {...props} />
  if (item.kind === "scale") return <BatteryScale {...props} />
  if (item.kind === "tag") return <span title={item.text} style={{ borderRadius:"999px",paddingInline:".7em",
    lineHeight:item.h/Math.max(1,item.size), background:item.track || "color-mix(in srgb, currentColor 13%, transparent)" }}>
    {item.text}
  </span>
  if (item.kind === "corners") {
    const {w,h} = item
    const stroke=Math.min(item.size,w/4,h/4), arm=Math.min(w*.23,h*.32)
    const margin=stroke/2
    return <svg width="100%" height="100%" viewBox={`0 0 ${w} ${h}`} preserveAspectRatio="none"
      aria-hidden stroke="currentColor" strokeWidth={stroke} fill="none" strokeLinecap="round" strokeLinejoin="round">
      {[1,-1].flatMap(sx => [1,-1].map(sy => <path key={sx+","+sy}
        d={`M${sx>0 ? margin+arm : w-margin-arm} ${sy>0 ? margin : h-margin}h${-sx*arm}v${sy*arm}`} />))}
    </svg>
  }
  const { vertical, lineStyle, w, h } = item
  const stroke = Math.min(vertical ? w : h, Math.max(1, item.size))
  const dotted = lineStyle === "dotted"
  const dash = dotted ? "0.01 " + stroke * 2.5 : lineStyle === "dashed" ? stroke * 4 + " " + stroke * 2 : undefined
  const inset = dotted ? stroke / 2 : 0
  return <svg width="100%" height="100%" viewBox={`0 0 ${w} ${h}`} preserveAspectRatio="none" aria-hidden>
    <line x1={vertical ? w/2 : inset} x2={vertical ? w/2 : w-inset}
      y1={vertical ? inset : h/2} y2={vertical ? h-inset : h/2}
      stroke="currentColor" strokeWidth={stroke} strokeDasharray={dash} strokeLinecap={dotted ? "round" : "butt"} />
  </svg>
}

function Toggle({ label, value, set }: { label: string; value?: boolean; set: (on: boolean) => void }) {
  return <Switch className="studio-label" aria-label={label} isSelected={!!value} onChange={set}>
    <Switch.Content className="w-full justify-between">
      <span>{label}</span><Switch.Control><Switch.Thumb /></Switch.Control>
    </Switch.Content>
  </Switch>
}

type Tools = { item: Layer; patch: (p: Partial<Layer>) => void }
const lines = [["solid", "实线"], ["dashed", "虚线"], ["dotted", "点线"]] as const

export function DividerTools({ item, patch }: Tools) {
  return <div className="studio-cell-tools">
    <Select aria-label={t("线型")} value={item.lineStyle ?? "solid"} onChange={key => {
      const lineStyle = lines.find(([id]) => id === key)?.[0]
      if (lineStyle) patch({ lineStyle })
    }}>
      <Label>{t("线型")}</Label>
      <Select.Trigger><Select.Value /><Select.Indicator /></Select.Trigger>
      <Select.Popover><ListBox>
        {lines.map(([id, label]) => <ListBox.Item key={id} id={id} textValue={t(label)}>
          <Label>{t(label)}</Label><ListBox.ItemIndicator />
        </ListBox.Item>)}
      </ListBox></Select.Popover>
    </Select>
    <Toggle label={t("垂直")} value={item.vertical}
      set={vertical => patch({ vertical, w: item.h, h: item.w })} />
  </div>
}
