import { useLayoutEffect, useRef, useState, type KeyboardEventHandler, type ReactNode } from "react"
import { Button, Dropdown, Input, Label, Popover, Tooltip } from "@heroui/react"
import {
  BatteryFull, BatteryLow, BatteryMedium, BatteryWarning, ChevronDown, Pencil, Plus, Trash2,
  Unplug, Zap, Moon, CircleHelp, Percent, Radio, type LucideIcon,
} from "lucide-react"
import { accepts, batteryStates, nextBand, type Band, type Condition, type Rule, type State } from "./batteryRules"
import { t } from "./i18n"
import "./batteryRules.css"

const states: Record<State, [LucideIcon, string]> = {
  charging: [Zap, "充电中"], full: [BatteryFull, "满格或已充满"], low: [BatteryWarning, "设备报告低电"],
  medium: [BatteryMedium, "设备报告中等电量"], high: [BatteryFull, "设备报告高电量"],
  sleep: [Moon, "休眠"], offline: [Unplug, "未连接"], unknown: [CircleHelp, "电量未知"],
}

export function ruleTitle(c?: Condition) {
  if (!c) return t("默认设计")
  if (c.kind !== "range") return t(states[c.kind][1])
  return (c.min === c.max ? String(c.min) : c.min + "–" + c.max) + "%"
}

type Props = {
  rules?: Rule<unknown>[]
  selected: number
  change: (index: number) => void
  add: (condition: Condition) => void
  edit: (condition: Band) => void
  remove: () => void
  copy: ReactNode
  onKeyDown?: KeyboardEventHandler<HTMLElement>
  disabled?: boolean
}

function RangeEditor({ rules, value, index, save, disabled }: {
  rules: Rule<unknown>[]; value?: Band; index: number; save: (c: Band) => void; disabled?: boolean
}) {
  const [open, setOpen] = useState(false)
  const [min, setMin] = useState("")
  const [max, setMax] = useState("")
  const range: Band = { kind: "range", min: Number(min), max: Number(max) }
  const valid = !!min && !!max && accepts(rules, range, index)
  const title = index < 0 ? t("添加电量区间") : t("编辑电量区间")
  function submit() {
    if (!valid) return
    save(range)
    setOpen(false)
  }
  return <Popover isOpen={open} onOpenChange={v => {
    if (value && v) {
      setMin(String(value.min))
      setMax(String(value.max))
    }
    setOpen(v)
  }}>
    <Tooltip delay={320}>
      <Button size="sm" variant={index < 0 ? "secondary" : "ghost"} aria-label={title}
        isIconOnly={index >= 0} isDisabled={!value || disabled}>
        {index < 0 ? <><Plus size={14} /><span>{t("电量区间")}</span><Percent size={13} className="rule-mini" /></> : <Pencil size={14} />}
      </Button>
      <Tooltip.Content>{title}</Tooltip.Content>
    </Tooltip>
    <Popover.Content placement="bottom" className="rule-popover">
      <Popover.Dialog className="rule-dialog">
        <Popover.Heading>{title}</Popover.Heading>
        <div className="rule-limits" onKeyDown={e => {
          if (e.key === "Enter") { e.preventDefault(); e.stopPropagation(); submit() }
        }}>
          {([["最低电量", min, setMin], ["最高电量", max, setMax]] as const).map(([label, data, set], i) =>
            <label key={label}>
              {t(label)}
              <span><Input aria-label={t(label)} inputMode="numeric" value={data} autoFocus={!i}
                onFocus={e => e.target.select()} onChange={e => set(e.target.value.replace(/[^0-9]/g, "").slice(0, 3))} />%</span>
            </label>)}
        </div>
        {valid ? <p>{index < 0 ? t("包含两端数值。先复制默认设计，再单独调整图层，也可以从其他设计复制。")
          : t("包含两端数值。修改区间会保留这份设计。")}</p> :
          <p role="alert">{!min || !max || range.max > 100 || range.min > range.max ?
            t("请输入 0 到 100，最低值不能超过最高值。") : t("与已有电量区间重叠，请调整范围。")}</p>}
        <footer>
          <Button size="sm" variant="ghost" onPress={() => setOpen(false)}>{t("取消")}</Button>
          <Button size="sm" isDisabled={!valid} onPress={submit}>{index < 0 ? t("创建设计") : t("更新区间")}</Button>
        </footer>
      </Popover.Dialog>
    </Popover.Content>
  </Popover>
}

export function BatteryRuleEditor({ rules = [], selected, change, add, remove, edit, copy, disabled, onKeyDown }: Props) {
  const condition = rules[selected]?.condition
  const choices = batteryStates.filter(kind => accepts(rules, { kind }))
  const strip = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    const box = strip.current
    const chip = box?.querySelector<HTMLElement>("[aria-pressed=true]")
    if (!box || !chip) return
    const r = chip.getBoundingClientRect(), b = box.getBoundingClientRect()
    if (r.right > b.right || r.left < b.left) box.scrollLeft += r.left - b.left - (b.width - r.width) / 2
  }, [selected, rules.length])
  const sorted = rules.map(({ condition }, id) => ({ condition, id }))
    .sort((a, b) => (a.condition.kind === "range" ? a.condition.min : 101) -
      (b.condition.kind === "range" ? b.condition.min : 101))
  return <section className="battery-rules" aria-label={t("按电量切换设计")} inert={disabled} onKeyDown={onKeyDown}>
    <div className="rule-row">
      <div className="rule-chips" ref={strip} role="group" data-many={rules.length > 1} aria-label={t("按电量切换设计")}>
        {[{ condition: undefined, id: -1 }, ...sorted].map(({ condition, id }) => {
          const Icon = condition && condition.kind !== "range" ? states[condition.kind][0] : undefined
          return <Button key={id} variant="ghost" size="sm" aria-pressed={id === selected} onPress={() => change(id)}>
            {Icon && <Icon size={13} />}{ruleTitle(condition)}
          </Button>
        })}
      </div>
      {rules.length > 1 && <Dropdown>
        <Button size="sm" variant="ghost" isIconOnly aria-label={t("全部条件")}><ChevronDown size={14} /></Button>
        <Dropdown.Popover><Dropdown.Menu aria-label={t("全部条件")} onAction={id => change(Number(id))}>
          {[{ condition: undefined, id: -1 }, ...sorted].map(({ condition, id }) =>
            <Dropdown.Item key={id} id={String(id)} textValue={ruleTitle(condition)}><Label>{ruleTitle(condition)}</Label></Dropdown.Item>)}
        </Dropdown.Menu></Dropdown.Popover>
      </Dropdown>}
      {condition?.kind === "range" && <RangeEditor value={condition} index={selected} rules={rules} save={edit} />}
      {condition && <Button size="sm" isIconOnly variant="ghost" className="text-danger"
        aria-label={t("删除条件设计")} onPress={remove}><Trash2 size={14} /></Button>}
      <div className="rule-buttons">
        {copy}
        <RangeEditor rules={rules} value={nextBand(rules)} index={-1} save={add} />
        <Dropdown>
          <Tooltip delay={320}>
            <Button size="sm" variant="secondary" aria-label={t("添加设备状态")} isDisabled={!choices.length}>
              <Plus size={14} /><span>{t("设备状态")}</span><Radio size={14} className="rule-mini" />
            </Button>
            <Tooltip.Content>{t("添加设备状态")}</Tooltip.Content>
          </Tooltip>
          <Dropdown.Popover><Dropdown.Menu aria-label={t("添加设备状态")} onAction={id => add({ kind: id as State })}>
            {choices.map(kind => {
              const [Icon, name] = states[kind]
              return <Dropdown.Item key={kind} id={kind} textValue={t(name)}><Icon size={16} /><Label>{t(name)}</Label></Dropdown.Item>
            })}
          </Dropdown.Menu></Dropdown.Popover>
        </Dropdown>
      </div>
    </div>
    <p><BatteryLow size={14} />{!condition ? t("按电量或设备状态切换整套设计，未匹配时使用默认设计。") :
      condition.kind === "range" ? t("正在编辑 %s。单独设置的设备状态优先于电量区间。").replace("%s", ruleTitle(condition)) :
      condition.kind === "low" || condition.kind === "medium" || condition.kind === "high"
        ? t("匹配设备上报的电量等级。按具体百分比切换请添加电量区间。")
        : t("仅在此状态下使用这份设计，恢复后自动切回。")}</p>
  </section>
}
