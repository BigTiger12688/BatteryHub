import { Button, Input, Label, ListBox, Select, Switch } from "@heroui/react"
import { RotateCcw } from "lucide-react"
import { useCallback, useMemo, useState, useSyncExternalStore } from "react"
import type { Layer } from "./CardStudioLayout"
import { dateLocale, t } from "./i18n"
import { createTicker, localDateTime, minute, parseDeadline, remainingTime, restart, sandRemaining, second } from "./StudioTiming"
import "./StudioTime.css"

const ticker = createTicker({
  now: Date.now,
  hidden: () => document.hidden,
  schedule: (fn, ms) => window.setTimeout(fn, ms),
  cancel: id => window.clearTimeout(id),
  listen(refresh) {
    document.addEventListener("visibilitychange", refresh)
    window.addEventListener("pageshow", refresh)
    window.addEventListener("focus", refresh)
    return () => {
      document.removeEventListener("visibilitychange", refresh)
      window.removeEventListener("pageshow", refresh)
      window.removeEventListener("focus", refresh)
    }
  },
})

function useTime(step: number, until = Infinity) {
  const subscribe = useCallback((notify: () => void) => ticker.subscribe(step, until, notify), [step, until])
  return useSyncExternalStore(subscribe, () => {
    const now = ticker.read()
    if (now >= until) return until
    return step === second ? now : Math.floor(now / step) * step
  })
}

function Clock({ seconds, twelve }: Layer) {
  const now = useTime(seconds ? second : minute)
  const locale = dateLocale()
  const formatter = useMemo(() => new Intl.DateTimeFormat(locale, {
    hourCycle: twelve ? "h12" : "h23", hour: "2-digit", minute: "2-digit",
    second: seconds ? "2-digit" : undefined,
  }), [locale, seconds, twelve])
  return <span>{formatter.format(now)}</span>
}

function Timer({ started, deadline = 0, kind }: Layer) {
  const glass = kind === "hourglass"
  const span = deadline - (started ?? deadline)
  // Refresh sand only when there can be a visible difference. A countdown
  // always ticks in seconds, even when remaining time exceeds one day.
  const step = glass && span >= 2 * 60 * minute ? minute : glass && span >= 10 * minute ? 5 * second : second
  const now = useTime(step, deadline)
  const label = remainingTime(deadline, now)
  if (!glass) return <span dir="ltr">{label}</span>
  // The area of a triangle changes with the square of its height.
  const remaining = sandRemaining(started, deadline, now)
  const r = Math.sqrt(remaining)
  const dx = 14 * r, dy = 21 * r
  return <svg width="100%" height="100%" viewBox="0 0 48 64" role="img" aria-label={label} fill="currentColor">
    <title>{label}</title>
    <path d="M7 4H41M7 60H41M9 5C9 22 21 24 21 32S9 42 9 59M39 5C39 22 27 24 27 32S39 42 39 59"
      stroke="currentColor" strokeLinecap="round" strokeWidth="3" fill="none" />
    <path d={`M${24-dx} ${30-dy}h${dx*2}L24 30Z M10 55L${24-dx} ${34+dy}h${dx*2}L38 55Z`} />
    {remaining > 0 && remaining < 1 && <path d={`M24 29V${34+dy}`} stroke="currentColor" strokeWidth="1.5" />}
  </svg>
}

export function StudioTime({ item }: { item: Layer }) {
  if (item.kind === "clock") return <Clock {...item} />
  if (item.kind !== "divider") return <Timer {...item} />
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

function DeadlineTools({ item, patch }: Tools) {
  const [draft, setDraft] = useState<string>()
  const deadline = item.deadline ?? 0
  return <div className="studio-cell-tools studio-time-tools">
    <label>{t("截止时间")}
      <Input aria-label={t("截止时间")} type="datetime-local" step={1}
        value={draft ?? (item.deadline == null ? "" : localDateTime(deadline))}
        aria-invalid={draft != null && parseDeadline(draft) == null}
        onChange={event => {
          const value = event.target.value
          setDraft(value)
          const end = parseDeadline(value)
          if (end != null && end !== deadline) patch({ started: Math.floor(Date.now()/second)*second, deadline: end })
        }}
        onBlur={() => setDraft(undefined)}
        onKeyDown={event => { if (event.key === "Enter") event.currentTarget.blur() }} />
    </label>
    <Button size="sm" variant="secondary" onPress={() => patch(restart(item.started, deadline, Date.now()))}>
      <RotateCcw size={14} aria-hidden />{t("重新计时")}
    </Button>
  </div>
}

export function TimeTools({ item, patch }: Tools) {
  if (item.kind === "clock") return <>
    <Toggle label={t("显示秒数")} value={item.seconds} set={seconds => patch({ seconds })} />
    <Toggle label={t("12 小时制")} value={item.twelve} set={twelve => patch({ twelve })} />
  </>
  if (item.kind === "divider") return <div className="studio-cell-tools">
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
  if (item.kind === "countdown" || item.kind === "hourglass") return <DeadlineTools item={item} patch={patch} />
  return null
}
