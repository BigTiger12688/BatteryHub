import { Button, Disclosure, Tooltip } from "@heroui/react"
import { Check, Info } from "lucide-react"
import { motion } from "motion/react"
import { usePlotEntry } from "./useMotion"
import { pendingEstimate, recentRuntime } from "./RuntimeEstimate"
import type { Forecast } from "./model"
import { dateLocale, localeCode, t } from "./i18n"

type Guide = NonNullable<Forecast["guidance"]>

function count(n: number) {
  return n.toLocaleString(dateLocale())
}

function ratio(have: number, need: number | null) {
  const target = need == null ? count(2) + "–" + count(3) : count(need)
  const text = count(have) + " / " + target
  return ["ar", "he", "fa"].includes(localeCode()) ? "\u2066" + text + "\u2069" : text
}

function explain(g: Guide, state = g.state) {
  switch (state) {
    case "cycles": return t("需要 2 个放到 0% 的周期，或 3 个断开电量相近的周期。时长也要接近。")
    case "inconsistent": return t("周期时长或断开电量差异较大，需再记录相近的周期。")
    case "backtest": return t("之前的预测误差较大，需用新周期重新验证。")
    case "discharge": return t("等待连续的放电读数，以便与历史耗电速度比较。")
    case "gap": return t("读数曾中断，正在重新收集连续读数。")
    case "curve": return t("电量来源不一致，待确认可靠读数后再估算。")
    case "changed": return t("近期耗电速度已变化")
    case "fullSignal": return t("已报 100%，正在等待充满确认。")
    case "chargeRate": return t("充电速度尚不稳定，等待更多读数。")
    case "charging": {
      const c = g.charge
      if (!c) return ""
      const goals = [c.minPoints, c.minMinutes, c.minRise]
      let i = 0
      return t("本次充电至少需要 %s 条有效读数，持续 %s 分钟，电量上升 %s 个百分点。").replace(/%s/g, () => count(goals[i++]))
    }
    default: return ""
  }
}

// Only the predictor knows which observations survived the quality checks.
// Display the relevant denominator, never the number of raw history rows.
function progress(f: Forecast, g: Guide) {
  const r = f.recent
  if (r && !r.estimate && g.state === "cycles") {
    if (r.days < r.minDays) return t("有记录的天数") + " " + ratio(r.days, r.minDays)
    if (r.drop < r.minDrop) return ratio(r.drop, r.minDrop) + " " + t("个百分点")
    return t("正在验证耗电规律")
  }
  if (g.state === "cycles") return t("有效周期 %s").replace("%s", ratio(f.cycles, g.cyclesRequired))
  if (g.state === "charging" && g.charge) {
    const c = g.charge
    if (c.points < c.minPoints) return t("充电读数") + " " + ratio(c.points, c.minPoints)
    if (c.minutes < c.minMinutes) {
      const min = new Intl.NumberFormat(dateLocale(), { style: "unit", unit: "minute", unitDisplay: "short" })
      return min.format(c.minutes) + " / " + min.format(c.minMinutes)
    }
    return ratio(c.rise, c.minRise) + " " + t("个百分点")
  }
  return ""
}

export function RuntimeHint({ forecast: f, inspect, part }: { forecast: Forecast; inspect?: () => void; part?: string }) {
  const g = f.guidance
  if (!g || g.state === "ready") return null
  const status = progress(f, g)
  const text = pendingEstimate(g.state)
  const value = [part, text, status].filter(Boolean).join(" · ")
  const hint = f.recent && g.state === "cycles"
    ? [t("按近期使用习惯，估算电量降到目标值所需的时间。无需充电记录，不代表到关机的时间。"), t("还需多天的耗电速度相近，并通过历史回测。")].join(" ")
    : [explain(g), g.state === "cycles" && t("照常使用和充电即可，无需刻意耗尽电量。")].filter(Boolean).join(" ")
  const content = <>
    <span className="studio-estimate-copy">
      <span>{text}</span>
      {status && <bdi>· {status}</bdi>}
    </span>
    <Info aria-hidden size="1em" />
  </>
  if (!inspect) return <span className="studio-estimate-hint">{content}</span>
  return (
    <Tooltip delay={200} closeDelay={0}>
      <Button variant="ghost" className="studio-estimate-hint" onPress={inspect}
        aria-label={value + " · " + t("还需要哪些记录？")}>
        {content}
      </Button>
      <Tooltip.Content placement="bottom" className="max-w-[min(18rem,90vw)] whitespace-normal wrap-anywhere text-xs leading-relaxed">
        {(part || status) && <strong className="block">{[part, status].filter(Boolean).join(" · ")}</strong>}
        {hint}
      </Tooltip.Content>
    </Tooltip>
  )
}

function Goal({ label, have, need, verified = true }: {
  label: string; have: number; need: number | null; verified?: boolean
}) {
  return (
    <div className="flex items-baseline justify-between gap-2">
      <dt>{label}</dt>
      <dd className="flex items-center gap-1 shrink-0 text-foreground tabular-nums">
        {verified && need != null && have >= need && <Check aria-hidden size={13} />}
        <bdi dir="ltr">{ratio(have, need)}</bdi>
      </dd>
    </div>
  )
}

export function RuntimeGuidance({ forecast: f, part }: { forecast?: Forecast; part?: string }) {
  const entry = usePlotEntry()
  const g = f?.guidance
  if (!f || !g) return null
  const c = g.charge
  const cycles = g.cycleState !== "ready" && g.cycleState !== "curve"
  const discharge = !f.charging && f.toFull == null && g.state !== "curve"
  const habit = discharge && !f.learning?.partOnly && !f.learning?.next && f.learning
  const recentMissing = habit && habit.tests >= habit.requiredTests && habit.recentTests < habit.requiredRecentTests
  const trend = discharge && !f.trend?.projection && f.trend
  if (g.state === "ready" && !cycles && !habit && !trend) return null
  const primary = recentRuntime(f)?.text ?? progress(f, g)
  const current = g.state !== "ready" && (!cycles || g.state !== g.cycleState)
  return (
    <Disclosure className="runtime-guidance min-w-0 rounded-xl bg-surface-secondary wrap-anywhere"
      dir={["ar", "he", "fa"].includes(localeCode()) ? "rtl" : "ltr"}>
      <Disclosure.Heading>
        <Disclosure.Trigger className="flex w-full items-center gap-2 px-3 py-2.5 text-start text-xs">
          <Info size={15} aria-hidden className="shrink-0 text-accent-ink" />
          <span className="font-medium">{t("还需要哪些记录？")}</span>
          {primary && <bdi className="ms-auto text-end tabular-nums text-muted">{primary}</bdi>}
          <Disclosure.Indicator className={primary ? "!ms-0 shrink-0" : "ms-auto shrink-0"} />
        </Disclosure.Trigger>
      </Disclosure.Heading>
      <Disclosure.Content>
        <Disclosure.Body className="space-y-3 px-3 pb-3 text-xs leading-relaxed text-muted">
          {part && <strong className="block text-foreground"><bdi>{part}</bdi></strong>}
          {discharge && f.recent && <motion.section {...entry} data-recent-guidance>
            <h4 className="font-semibold text-foreground">{t("近期用量预估")}</h4>
            <p>{t("按近期使用习惯，估算电量降到目标值所需的时间。无需充电记录，不代表到关机的时间。")}</p>
            {!f.recent.estimate && <>
              <dl>
                <Goal label={t("有记录的天数")} have={f.recent.days} need={f.recent.minDays} />
                <Goal label={t("放电跨度（百分点）")} have={f.recent.drop} need={f.recent.minDrop} />
              </dl>
              <p>{t("还需多天的耗电速度相近，并通过历史回测。")}</p>
              <p>{t("如果连续使用期间电量稳定下降，也可提前给出短期预估。")}</p>
            </>}
          </motion.section>}
          {current && <section>
            <h4 className="font-semibold text-foreground">{t(f.charging ? "预计充满" : "预计剩余")}</h4>
            <p>{explain(g)}</p>
            {c && <p>{t("已记录 %s").replace("%s", [
              t("充电读数") + " " + count(c.points),
              new Intl.NumberFormat(dateLocale(), { style: "unit", unit: "minute", unitDisplay: "short" }).format(c.minutes),
              "+" + count(c.rise) + " " + t("个百分点"),
            ].join(" · "))}</p>}
          </section>}
          {cycles && <section>
            <h4 className="font-semibold text-foreground">{[!f.charging && !current && g.state !== "ready" && t("预计剩余"), t("预计满电续航")].filter(Boolean).join(" · ")}</h4>
            <dl><Goal label={t("有效放电周期")} have={f.cycles} need={g.cyclesRequired} verified={false} /></dl>
            <p>{explain(g, g.cycleState)}</p>
            {g.cycleState === "cycles" && <>
              <p>{t("从充满开始记录，电量降至 0% 或设备断开后，需在 24 小时内检测到再次充电。")}</p>
              <p>{t("充满前需充电至少 1 分钟，电量上升至少 5 个百分点。放电至少持续 30 分钟，并记录到至少 8 次电量下降。")} {t("读数中断太久或电量突变，都可能导致本次记录无效。")}</p>
              <p>{t("照常使用和充电即可，无需刻意耗尽电量。")}</p>
            </>}
          </section>}
          {habit && <section>
            <h4 className="font-semibold text-foreground">{t("预计下次充电")}</h4>
            <dl>
              <Goal label={t("有效充电次数")} have={habit.charges} need={habit.requiredCharges} />
              <Goal label={t("累计有效放电量（百分点）")} have={habit.chargeDrop} need={habit.requiredDrop} />
              <Goal label={t("历史回测次数")} have={habit.tests} need={habit.requiredTests} verified={!habit.validationFailed} />
              {recentMissing && <Goal label={t("近期放电周期") + " · " + t("滚动回测")}
                have={habit.recentTests} need={habit.requiredRecentTests} />}
            </dl>
            {habit.validationFailed && <p className="text-foreground">{t("回测误差仍过大，需继续记录并验证。")}</p>}
            {(habit.charges < habit.requiredCharges || habit.chargeDrop < habit.requiredDrop) && <>
              <p>{t("每段放电至少持续 30 分钟，在线至少 15 分钟。电量需下降至少 6 次，累计至少 12 个百分点。")}</p>
              <p>{t("充电开始至少 1 分钟后，电量需高于开始充电时，且比放电最低值至少高 2 个百分点。")}</p>
            </>}
            {habit.charges >= habit.requiredCharges && habit.chargeDrop >= habit.requiredDrop &&
              habit.tests >= habit.requiredTests && !habit.validationFailed && !recentMissing && habit.minCurrentDrop != null ? <>
                <h4 className="mt-2 font-semibold text-foreground">{t("本次放电")}</h4>
                <dl>
                  <Goal label={t("电量下降次数")} have={habit.currentSteps} need={habit.minCurrentSteps} />
                  <Goal label={t("放电跨度（百分点）")} have={habit.currentDrop} need={habit.minCurrentDrop} />
                </dl>
                <p>{t("本次耗电速度还需与历史记录相近。")}</p>
              </> : <p>{t("还需确认充电习惯稳定且预测误差足够小。")}</p>}
          </section>}
          {trend && <section>
            <h4 className="font-semibold text-foreground">{t("预计耗电")}</h4>
            <dl>
              <Goal label={t("有耗电的天数")} have={trend.dischargeDays} need={trend.minDays} />
              <Goal label={t("可比较的降电间隔")} have={trend.intervals} need={trend.minIntervals} />
              <Goal label={t("放电跨度（百分点）")} have={trend.span} need={trend.minSpan} />
              <Goal label={t("到下一次下降") + " · " + t("滚动回测")} have={trend.tick[0]} need={trend.minChecks}
                verified={trend.eligibleChecks != null} />
              {trend.eligibleChecks != null && <Goal label={t("预计耗电") + " · " + t("滚动回测")}
                have={trend.eligibleChecks} need={trend.minChecks} verified={!trend.validationFailed} />}
            </dl>
            {trend.validationFailed ? <p className="text-foreground">{t("回测误差仍过大，需继续记录并验证。")}</p>
              : trend.stage === "changed" ? <p>{t("近期耗电速度已变化")}</p>
              : trend.eligibleChecks == null && trend.intervals >= trend.minIntervals &&
                trend.span >= trend.minSpan && trend.dischargeDays >= trend.minDays && trend.tick[0] >= trend.minChecks &&
                <p>{t("已记录的区间还不足以可靠预测近期耗电。")}</p>}
            <p>{t("无需充电记录。还需通过耗电速度和预测误差检查。")}</p>
          </section>}
        </Disclosure.Body>
      </Disclosure.Content>
    </Disclosure>
  )
}
