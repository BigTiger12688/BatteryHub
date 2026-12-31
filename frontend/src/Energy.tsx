import { Button, Description, Disclosure, Label, NumberField, Switch } from "@heroui/react"
import { Copy, Play, RadioTower } from "lucide-react"
import { motion } from "motion/react"
import { useRef, useState } from "react"
import { effect } from "./interfaceMotion"
import { copy } from "./clipboard"
import { Feedback } from "./Feedback"
import { HidStages, stageSamples } from "./HidStages"
import { dateLocale, localeCode, t } from "./i18n"
import type { Energy, Transport, TransportEvent } from "./model"
import type { Interaction, PowerPolicy } from "./multiProfile"
import { RuleChoice } from "./RuleChoice"
import { usePlotEntry as useEntry } from "./useMotion"

function direction() {
  return ["ar", "fa", "he"].includes(localeCode()) ? "rtl" : "ltr"
}

function modeLabel(mode: Interaction) {
  return mode === "passive" ? t("暂停主动查询") : mode === "gentle" ? t("低干扰") : t("常规轮询")
}

function QueryMode({ mode, change, disabled, rule, gentle = true, canResume = false }: {
  mode: Interaction
  change: (mode: Interaction) => void
  disabled: boolean
  rule?: Interaction | null
  gentle?: boolean
  canResume?: boolean
}) {
  const label = t("通信策略")
  const effective = rule === "passive" ? rule : mode === "normal" && rule ? rule : mode
  const normal = rule === undefined ? modeLabel("normal") : rule ? t("跟随规则") + " · " + modeLabel(rule) : t("跟随规则")
  const options: [string, string][] = [["normal", normal]]
  if (gentle || mode === "gentle") options.push(["gentle", modeLabel("gentle")])
  options.push(["passive", modeLabel("passive")])
  return <div className="min-w-0 flex-1 basis-56 space-y-1">
    <div className="flex flex-wrap items-center justify-between gap-1">
      <h3 className="text-sm font-medium">{label}</h3>
      {canResume && mode === "passive" && rule !== "passive" &&
        <Button type="button" size="sm" variant="secondary" isDisabled={disabled} onPress={() => change("normal")}>
          <Play size={14} aria-hidden />{t("恢复读取")}
        </Button>}
    </div>
    <RuleChoice label={label} disabled={disabled} value={mode} options={options}
      change={v => {
        if (v === "normal" || v === "gentle" || v === "passive") change(v)
      }} />
    {(effective === "passive" || (gentle && effective === "gentle")) && <p className="text-xs leading-5 text-muted">
      {rule === "passive" && <>{t("规则已暂停主动查询。请编辑规则以恢复。")} </>}
      {effective === "gentle" ? t("持续输入时短暂推迟查询。") : t("仍接收设备上报。没有上报时，电量将不再更新。")}
    </p>}
  </div>
}

function useTimingFeedback<T extends HTMLElement>() {
  const ref = useRef<T>(null)
  const enabled = !!useEntry()
  function pulse(target: Element | null = ref.current) {
    if (enabled && target && !document.hidden)
      effect(target, { scale: [".92", "1"], opacity: [.75, 1] }, .16)
  }
  return { ref, pulse }
}

function Timing({ label, value, min, max, change, disabled, unit = t("秒") }: {
  label: string; value: number; min: number; max: number
  change: (n: number) => void; disabled: boolean; unit?: string
}) {
  const { ref, pulse } = useTimingFeedback<HTMLInputElement>()
  return <NumberField minValue={min} maxValue={max} step={1} isDisabled={disabled}
    className="min-w-0 basis-44 grow gap-1" value={value} formatOptions={{ useGrouping: false }}
    onChange={n => {
      if (!Number.isFinite(n)) return
      if (n !== value) pulse()
      change(n)
    }}>
    <Label className="text-sm font-medium">
      {label} <bdi className="whitespace-nowrap">(<bdi dir="ltr">{min}–{max}</bdi> {unit})</bdi>
    </Label>
    <NumberField.Group className="w-full min-w-0">
      <NumberField.DecrementButton onPressStart={e => pulse(e.target)} />
      <NumberField.Input ref={ref} className="min-w-0 flex-1 tabular-nums" />
      <NumberField.IncrementButton onPressStart={e => pulse(e.target)} />
    </NumberField.Group>
  </NumberField>
}

function PolicySwitch({ label, description, selected, change, disabled }: {
  label: string; description: string; selected: boolean; change: (on: boolean) => void; disabled: boolean
}) {
  const entry = useEntry()
  return <motion.div {...entry}>
    <Switch className="[--switch-control-bg:var(--border)]" isSelected={selected} isDisabled={disabled}
      onChange={change}>
      <Switch.Content className="w-full justify-between gap-3">
        <Label className="min-w-0 text-sm font-medium">{label}</Label>
        <Switch.Control><Switch.Thumb /></Switch.Control>
      </Switch.Content>
      <Description className="ps-0 leading-5">{description}</Description>
    </Switch>
  </motion.div>
}

function IdleWatch({ policy, change, disabled }: {
  policy: PowerPolicy; change: (next: PowerPolicy) => void; disabled: boolean
}) {
  const entry = useEntry()
  const field = useRef<HTMLDivElement>(null)
  const label = t("空闲监测")
  const value = policy.idleWatch ?? "auto"
  const hint = value === "timed" ? t("设备空闲时仍定期查询，可能唤醒设备。")
    : value === "events" ? t("监听可靠时等待设备输入或上报。设备未上报的充电变化可能稍后才显示。")
    : t("根据设备活动和响应情况决定何时复查。")
  return <motion.div {...entry} ref={field} className="space-y-1 min-w-0" data-idle-watch>
    <h3 className="text-sm font-medium">{label}</h3>
    <RuleChoice label={label} disabled={disabled} value={value}
      options={[["auto", t("自动")], ["timed", t("定期复查")], ["events", t("等待设备事件")]]}
      description={<motion.span {...entry} key={value}>{hint}</motion.span>}
      change={v => {
        if (v !== "auto" && v !== "timed" && v !== "events") return
        if (entry) effect(field.current?.querySelector(".select__trigger") ?? null, { opacity: [.65, 1] }, .18)
        const next = { ...policy }
        if (v === "auto") delete next.idleWatch
        else next.idleWatch = v
        change(next)
      }} />
  </motion.div>
}

function RetryTiming({ policy, change, disabled, firstReplyTiming }: {
  policy: PowerPolicy; change: (next: PowerPolicy) => void; disabled: boolean; firstReplyTiming: boolean
}) {
  const entry = useEntry()
  return <motion.section {...entry} data-retry-timing className="border-t border-separator pt-3 space-y-2">
    <PolicySwitch label={t("自适应重试")} disabled={disabled} selected={policy.retryMode !== "configured"}
      description={t("自动调整查询节奏，暂时跳过连续无效的重试。不增加次数或延长时限。")}
      change={on => change({ ...policy, retryMode: on ? "adaptive" : "configured" })} />
    <div className={"grid grid-cols-[repeat(auto-fit,minmax(min(100%,155px),1fr))] gap-3 items-end" +
      (firstReplyTiming ? " [&_label>bdi]:block [&_label>bdi]:text-xs [&_label>bdi]:font-normal [&_label>bdi]:text-muted" : "")}>
      {firstReplyTiming && <Timing label={t("首次回复额外等待")} min={0} max={1000} unit="ms" value={policy.firstReplyExtraMs ?? 0}
        disabled={disabled} change={firstReplyExtraMs => change({ ...policy, firstReplyExtraMs })} />}
      <Timing label={t("重发前等待上限")} min={0} max={500} unit="ms" value={policy.lateReplyMs ?? 125}
        disabled={disabled} change={lateReplyMs => change({ ...policy, lateReplyMs })} />
      <Timing label={t("命令间隔")} min={0} max={250} unit="ms" value={policy.commandGapMs ?? 0}
        disabled={disabled} change={commandGapMs => change({ ...policy, commandGapMs })} />
    </div>
    <p className="text-xs leading-5 text-muted">
      {firstReplyTiming && <>{t("首次回复只能借用同一命令的重试时间，设为 0 时跟随策略。")} </>}
      {t("命令间隔仅用于多步查询。设为 0 时跟随策略。")}
    </p>
  </motion.section>
}

export function PowerEditor({ value, change, disabled, channel = "hid", retryControls = true, firstReplyTiming = false }: {
  value?: PowerPolicy
  channel?: "hid" | "bluetooth" | "system"
  retryControls?: boolean
  firstReplyTiming?: boolean
  change: (next: PowerPolicy) => void
  disabled: boolean
}) {
  const policy = value ?? { mode: "adaptive", idleIntervalSec: 30 }
  const mode = policy.mode
  const interaction = policy.interaction ?? "normal"
  const active = channel !== "system"
  const passive = active && interaction === "passive"
  const label = t("空闲时的主动查询")
  return (
    <section className="rounded-xl bg-surface-secondary p-4 min-w-0 space-y-2 wrap-anywhere" dir={direction()}>
      {active && <QueryMode mode={interaction} disabled={disabled} gentle={channel === "hid"}
        change={interaction => change({ ...policy, interaction })} />}
      {active && !passive && <>
        <div className="flex flex-wrap gap-3 items-end">
          {channel === "hid" && interaction === "gentle" && <Timing label={t("最长推迟时间")} min={100} max={3000} unit="ms"
            value={policy.maxDeferralMs ?? 1200} disabled={disabled}
            change={maxDeferralMs => change({ ...policy, maxDeferralMs })} />}
          <Timing label={t("退避上限")} min={0} max={120} value={policy.backoffSec ?? 15} disabled={disabled}
            change={backoffSec => change({ ...policy, backoffSec })} />
        </div>
        <p className="text-xs leading-5 text-muted border-b border-separator pb-3">
          {t("连续失败时延长查询间隔。设为 0 可关闭。")}
        </p>
      </>}
      {!passive && <div className="flex flex-wrap gap-3 items-end">
        <div className="min-w-0 flex-1 basis-56 space-y-1">
          <h3 className="text-sm font-medium">{label}</h3>
          <RuleChoice label={label} disabled={disabled} value={mode}
            options={[["adaptive", t("自适应")], ["fixed", t("固定间隔")], ["normal", t("保持常规间隔")]]}
            change={v => {
              if (v === "adaptive" || v === "normal" || v === "fixed") change({ ...policy, mode: v })
            }} />
        </div>
        {mode !== "normal" && <Timing label={mode === "adaptive" ? t("最短间隔") : t("固定间隔")} min={3} max={120}
          value={policy.idleIntervalSec} disabled={disabled}
          change={idleIntervalSec => change({ ...policy, idleIntervalSec })} />}
      </div>}
      {!passive && mode !== "normal" && <p className="text-xs leading-5 text-muted">
        {mode === "adaptive" && <>{t("读数稳定时，间隔可延长至 120 秒。")} </>}
        {t("仅影响可调度的主动查询。保留更长的原间隔，充电或低电量时恢复常规轮询。")}
      </p>}
      {!passive && channel === "hid" && retryControls && <>
        {mode === "adaptive" && <PolicySwitch label={t("优先在设备活动时查询")} selected={policy.preferActivity ?? true}
          description={t("能识别设备输入时，减少空闲查询。仍接收设备上报并保留必要刷新。")}
          disabled={disabled} change={preferActivity => change({ ...policy, preferActivity })} />}
        {mode === "adaptive" && policy.preferActivity !== false &&
          <IdleWatch policy={policy} change={change} disabled={disabled} />}
        {mode === "adaptive" && <PolicySwitch label={t("监听充电变化")}
          description={t("有可靠信号时提前确认充电状态，不额外轮询。没有信号时按原计划查询。")}
          selected={policy.chargeWatch !== "scheduled"} disabled={disabled}
          change={on => {
            const next = { ...policy }
            if (on) delete next.chargeWatch
            else next.chargeWatch = "scheduled"
            change(next)
          }} />}
        <RetryTiming policy={policy} change={change} disabled={disabled} firstReplyTiming={firstReplyTiming} />
      </>}
    </section>
  )
}

function Comparison({ stats }: { stats: Energy["comparison"] }) {
  const locale = dateLocale()
  const hours = new Intl.NumberFormat(locale, { maximumFractionDigits: 1 })
  const rate = new Intl.NumberFormat(locale, { maximumSignificantDigits: 3 })
  const rows = [
    [t("常规轮询"), stats.normalHours, stats.normalRate],
    [t("减少轮询"), stats.idleHours, stats.idleRate],
  ] as const
  return (
    <section className="pt-3 border-t border-separator space-y-2">
      <div className="flex justify-between gap-1 flex-wrap">
        <strong>{t("原始放电速度")}</strong>
        <span className="text-muted">{t("30 天")}</span>
      </div>
      {rows.map(([title, h, r]) => (
        <div key={title} className="flex flex-wrap gap-x-3 gap-y-1 justify-between">
          <span>{title} · <bdi>{hours.format(h)} {t("小时")}</bdi></span>
          {r == null ? <span className="text-muted">{t("样本不足")}</span>
            : <strong><bdi>{rate.format(r)} {t("百分点/小时")}</bdi></strong>}
        </div>
      ))}
      <p className="text-muted">{t("使用强度也会影响放电速度，差值不能代表节省的电量。")}</p>
    </section>
  )
}

const eventLabels: Record<TransportEvent["kind"], string> = {
  success: "已收到读数", status: "仅收到状态", pending: "等待读数", timeout: "响应超时",
  backoff: "失败退避", busy: "通道被占用", pause: "已暂停",
  defer: "推迟查询", passive: "设备上报", failed: "查询失败",
}

function recent(link: Transport) {
  return link.recent?.filter(e => Object.hasOwn(eventLabels, e.kind)).slice(0, 12)
}

function Timeline({ link }: { link: Transport }) {
  const events = recent(link)
  if (!events?.length) return null
  const locale = dateLocale()
  const clock = new Intl.DateTimeFormat(locale, { hour: "numeric", minute: "2-digit", second: "2-digit" })
  return <details className="mt-2">
    <summary className="cursor-pointer font-medium py-1">{t("近期通信")}</summary>
    <ol className="divide-y divide-separator">
      {events.map(({ kind, at, durationMs }, i) => {
        const time = new Date(at * 1000)
        return <li key={i} className="flex flex-wrap items-baseline justify-between gap-x-3 py-1">
          <time className="text-muted" title={time.toLocaleString(locale)}><bdi>{clock.format(time)}</bdi></time>
          <span className="flex-1 basis-24">{t(eventLabels[kind])}</span>
          {durationMs != null && <bdi>{durationMs.toLocaleString(locale)} ms</bdi>}
        </li>
      })}
    </ol>
  </details>
}

// Copy only counters, modes and typed outcomes. Never serialize a snapshot, device,
// path, timestamp, arbitrary rule ID, or raw HID payload into a support report.
export function DisplaySleep({ stats }: { stats: NonNullable<Energy["screen"]> }) {
  const reasons: Record<string, string> = {
    locked: t("屏幕锁定"), displayOff: t("屏幕已关闭"), disconnected: t("Windows 会话断开"),
    suspend: t("系统挂起"), inputCorrelation: t("疑似重置空闲计时"),
  }
  const counts = [
    ["quietQueries", t("空闲时的主动查询")], ["inputMatches", t("疑似重置空闲计时")],
    ["pausedCycles", t("暂停轮次")], ["deferred", t("推迟次数")],
    ["firstLiveMs", t("恢复后首次读数用时")],
  ] as const
  return <section className="border-t border-separator pt-3 space-y-2 wrap-anywhere">
    <div className="flex flex-wrap justify-between gap-x-3">
      <strong>{t("屏幕休眠保护")}</strong>
      <span className="text-muted">{t("仅本次运行")}</span>
    </div>
    <dl className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,155px),1fr))] gap-x-5 gap-y-1">
      {counts.map(([key, label]) => (
        <div key={key} className="flex flex-wrap items-baseline justify-between gap-x-2">
          <dt className="text-muted">{label}</dt>
          <dd className="font-medium">{stats[key] == null ? "—" :
            <bdi>{stats[key].toLocaleString(dateLocale())}{key === "firstLiveMs" && " ms"}</bdi>}</dd>
        </div>
      ))}
      {stats.lastReason && Object.hasOwn(reasons, stats.lastReason) && (
        <div className="flex flex-wrap items-baseline justify-between gap-x-2">
          <dt className="text-muted">{t("上次暂停或推迟")}</dt>
          <dd>{reasons[stats.lastReason]}</dd>
        </div>
      )}
    </dl>
    {stats.inputMatches > 0 && <p className="text-muted">{t("查询后系统记录了输入，无法确认来源。")}</p>}
  </section>
}

function idleCounters(link: Transport) {
  const s = link.idleStats
  if (!s || link.bluetooth) return undefined
  return {
    timerReads: s.timerReads, watchdogReads: s.watchdogReads,
    wakeReads: s.wakeReads, priorityReads: s.priorityReads,
    idleHolds: s.idleHolds, coveredPolls: s.coveredPolls,
    passiveReports: s.passiveReports, eventWait: s.eventWait,
  }
}

function IdleCounts({ stats }: { stats: NonNullable<Transport["idleStats"]> }) {
  const entry = useEntry()
  const number = new Intl.NumberFormat(dateLocale()).format
  const rows = [
    ["timerReads", t("定时查询")], ["watchdogReads", t("其中空闲复查")],
    ["wakeReads", t("事件触发查询")], ["priorityReads", t("优先查询")],
    ["idleHolds", t("空闲时跳过")], ["coveredPolls", t("合并的轮询")],
    ["passiveReports", t("设备上报")], ["eventWait", t("等待设备事件")],
  ] as const
  return <motion.section {...entry} className="border-t border-separator pt-3 space-y-2 wrap-anywhere" data-idle-stats>
    <div className="flex flex-wrap justify-between gap-x-3">
      <strong>{t("空闲监测")}</strong>
      <span className="text-muted">{t("仅本次运行")}</span>
    </div>
    <dl className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,155px),1fr))] gap-x-5 gap-y-1">
      {rows.map(([key, label]) => {
        const value = stats[key]
        return <div key={key} className="flex flex-wrap items-baseline justify-between gap-x-2">
          <dt className="text-muted">{label}</dt>
          <dd className="font-medium tabular-nums"><bdi>{typeof value === "boolean" ? value ? t("是") : t("否")
            : value == null ? "—" : number(value)}</bdi></dd>
        </div>
      })}
    </dl>
  </motion.section>
}

function diagnostics(data: Energy, saved: Interaction) {
  const link = data.transport
  return JSON.stringify({
    type: "BatteryHub.communication",
    screen: data.screen,
    last24h: {
      active: data.active, passive: data.passive, cached: data.cached,
      failed: data.failed, skipped: data.skipped, wakeRisk: data.wakeRisk,
    },
    polling: {
      baseIntervalSec: data.baseIntervalSec, intervalSec: data.intervalSec, conserving: data.conserving,
      supplementalMs: data.supplementalMs, supplementalPaused: data.supplementalPaused,
    },
    hidAccess: data.hidAccess ? {
      enumerations: data.hidAccess.enumerations, opens: data.hidAccess.opens,
      openFailures: data.hidAccess.openFailures, slowOpens: data.hidAccess.slowOpens,
      reads: data.hidAccess.reads, writes: data.hidAccess.writes,
    } : undefined,
    session: link ? {
      transport: link.bluetooth ? "Bluetooth" : "HID",
      ruleMode: link.interaction, deviceMode: saved, paused: link.paused,
      timeouts: link.timeouts, pending: link.pending, lastSuccessMs: link.lastSuccessMs,
      lateReplies: link.lateReplies, retriedReads: link.retriedReads, recoveredReads: link.recoveredReads,
      suppressedRetries: link.suppressedRetries, longReads: link.longReads,
      stages: stageSamples(link),
      idleStats: idleCounters(link),
      recent: recent(link)?.map(({ kind, durationMs }) =>
        typeof durationMs === "number" ? { kind, durationMs } : { kind }),
      sends: link.sends, retries: link.retries, deferred: link.deferred, conflicts: link.conflicts,
      slow: link.slow, failures: link.failures, lastDurationMs: link.lastDurationMs, backoffMs: link.backoffMs,
    } : undefined,
  }, null, 2)
}

function Session({ link }: { link: Transport }) {
  const entry = useEntry()
  const idle = idleCounters(link)
  const counts = [
    ["sends", t("发送调用")], ["timeouts", link.bluetooth ? t("响应超时") : t("命令超时")],
    ["retries", t("重试次数")], ["suppressedRetries", t("省去的重试"), true],
    ["retriedReads", t("触发重试的读取"), true], ["recoveredReads", t("重试后读到电量"), true],
    ["pending", t("等待响应")], ["lateReplies", t("重发前收到的迟到回复"), true],
    ["slow", t("慢响应")], ["longReads", <>{t("读取轮次")} <bdi dir="ltr">(≥1000 ms)</bdi></>, true],
    ["deferred", t("推迟次数")], ["conflicts", t("冲突次数")],
    ["failures", t("失败次数")], ["backoffMs", t("剩余退避时间")],
    ["lastDurationMs", t("上次耗时")], ["lastSuccessMs", t("上次成功耗时")],
  ] as const
  return <motion.section {...entry} className="border-t border-separator pt-3 space-y-2">
    <div className="flex flex-wrap justify-between gap-x-3">
      <strong>{link.bluetooth ? "Bluetooth" : "HID"}</strong>
      <span className="text-muted">{t("仅本次运行")}</span>
    </div>
    <dl className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,155px),1fr))] gap-x-5 gap-y-1">
      {counts.filter(([key, , optional]) => !optional || link[key] != null).map(([key, label]) => (
        <div key={key} className="flex flex-wrap items-baseline justify-between gap-x-2">
          <dt className="text-muted">{label}</dt>
          <dd className="font-medium">
            {link[key] == null ? "—" : <bdi>{link[key].toLocaleString(dateLocale())}{key.endsWith("Ms") && " ms"}</bdi>}
          </dd>
        </div>
      ))}
    </dl>
    {idle && <IdleCounts stats={idle} />}
    <HidStages samples={stageSamples(link)} />
    <Timeline link={link} />
  </motion.section>
}

function AccessCounts({ counts }: { counts: NonNullable<Energy["hidAccess"]> }) {
  const rows = [
    ["enumerations", t("完整枚举")], ["opens", t("接口打开尝试")],
    ["openFailures", t("打开失败")], ["slowOpens", t("打开缓慢") + " (≥500 ms)"],
    ["reads", t("主动读取")], ["writes", t("发送调用")],
  ] as const
  return <section className="border-t border-separator pt-3 space-y-2" data-hid-access>
    <div className="flex flex-wrap justify-between gap-x-3">
      <strong>HID · {t("按 VID:PID 汇总")}</strong>
      <span className="text-muted">{t("仅本次运行")}</span>
    </div>
    <dl className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,155px),1fr))] gap-x-5 gap-y-1">
      {rows.map(([key, label]) => <div key={key} className="flex flex-wrap justify-between gap-x-2">
        <dt className="text-muted">{label}</dt>
        <dd className="font-medium"><bdi>{counts[key].toLocaleString(dateLocale())}</bdi></dd>
      </div>)}
    </dl>
  </section>
}

function Activity({ data, saved }: { data: Energy; saved: Interaction }) {
  const paused = data.transport?.paused ?? saved === "passive"
  const [notice, tell] = useState("")
  const { ref, pulse } = useTimingFeedback<HTMLButtonElement>()
  async function copyReport() {
    pulse()
    tell("")
    try {
      await copy(diagnostics(data, saved))
      tell(t("已复制"))
    } catch {
      tell(t("复制失败，请检查剪贴板权限。"))
    }
  }
  const locale = dateLocale()
  const query = data.lastQuery == null ? null : new Date(data.lastQuery * 1000)
  const counts = [
    ["active", t("主动查询")], ["passive", t("设备上报")], ["cached", t("读取缓存")],
    ["failed", t("查询失败")], ["skipped", t("跳过查询")], ["wakeRisk", t("可能唤醒")],
  ] as const
  return (
    <div className="text-xs leading-5 space-y-3 tabular-nums">
      <div className="flex flex-wrap gap-x-3 justify-between text-muted">
        <div className="min-w-0">
          {!paused && data.baseIntervalSec != null && data.baseIntervalSec !== data.intervalSec && <p>
            {t("基础间隔")} · <bdi>{data.baseIntervalSec.toLocaleString(locale)} {t("秒")}</bdi>
          </p>}
          {!paused && data.intervalSec != null && <p>
            {data.conserving ? t("减少轮询") : t("常规轮询")} · <bdi>{data.intervalSec.toLocaleString(locale)} {t("秒")}</bdi>
          </p>}
          {!paused && data.supplementalMs != null && <p>
            {t("额外查询")} · {data.supplementalPaused ? t("已暂停") : <>
              {t("间隔至少")} <bdi>{(data.supplementalMs / 1000).toLocaleString(locale)} {t("秒")}</bdi>
            </>}
          </p>}
        </div>
        <span className="ms-auto">{t("24 小时")}</span>
      </div>
      <dl className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,110px),1fr))] gap-2">
        {counts.map(([key, label]) => (
          <div key={key} className="rounded-lg bg-surface px-3 py-2 flex flex-col justify-between">
            <dt className="text-muted">{label}</dt>
            <dd className="text-lg font-semibold">{data[key].toLocaleString(locale)}</dd>
          </div>
        ))}
      </dl>
      {query && <div className="flex flex-wrap gap-x-2 justify-between">
        <span>{t("上次查询")}</span>
        <time dateTime={query.toISOString()}>{query.toLocaleString(locale, { dateStyle: "short", timeStyle: "medium" })}</time>
      </div>}
      {data.wakeRisk > 0 && <p className="text-muted">{t("休眠设备在查询后回复，无法确认是否由查询唤醒。")}</p>}
      {data.hidAccess && <AccessCounts counts={data.hidAccess} />}
      {data.screen && <DisplaySleep stats={data.screen} />}
      {data.transport && <Session link={data.transport} />}
      <Button ref={ref} variant="secondary" size="sm" className="w-full whitespace-normal h-auto min-h-8 py-1.5"
        onPress={() => void copyReport()}>
        <Copy size={14} className="shrink-0" aria-hidden />{t("复制脱敏诊断")}
      </Button>
      <Feedback message={notice} />
      <Comparison stats={data.comparison} />
    </div>
  )
}

export function EnergyDetails({ energy, access, draft = "normal", saved = "normal", change, disabled }: {
  energy?: Energy | null
  access?: Energy["hidAccess"]
  draft?: Interaction
  saved?: Interaction
  change: (next: Interaction) => void
  disabled: boolean
}) {
  const link = energy?.transport
  return (
    <Disclosure className="bg-surface-secondary rounded-xl min-w-0 wrap-anywhere" dir={direction()}>
      <Disclosure.Heading>
        <Disclosure.Trigger className="flex w-full items-center gap-2 px-4 py-3 text-start text-sm font-medium">
          <RadioTower size={16} className="shrink-0" aria-hidden />
          {t("通信与节能")}
          {(link?.paused ?? saved === "passive") && <span className="text-xs text-warning-soft-foreground">{t("已暂停")}</span>}
          <Disclosure.Indicator className="ms-auto shrink-0" />
        </Disclosure.Trigger>
      </Disclosure.Heading>
      <Disclosure.Content>
        <Disclosure.Body className="px-2 pb-2 space-y-3">
          {(link || saved !== "normal") && <QueryMode mode={draft} rule={link?.interaction ?? null}
            change={change} disabled={disabled} gentle={!!link && !link.bluetooth} canResume={saved === "passive"} />}
          {saved !== draft && <p role="status" className="text-xs text-muted">{t("保存后生效")}</p>}
          {energy ? <Activity data={energy} saved={saved} /> : access ? <AccessCounts counts={access} /> : <p className="text-xs text-muted">{t("样本不足")}</p>}
        </Disclosure.Body>
      </Disclosure.Content>
    </Disclosure>
  )
}
