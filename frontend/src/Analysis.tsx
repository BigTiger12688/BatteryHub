import { RuntimeGuidance } from "./RuntimeGuidance"
import { pollVisible } from "./visibility"
import { useEffect, useRef, useState } from "react"
import { Button, Modal, Tabs } from "@heroui/react"
import { motion } from "motion/react"
import { usePlotEntry } from "./useMotion"
import {
  Activity,
  ArrowLeft,
  ArrowRight,
  ArrowUpRight,
  BatteryCharging,
  BatteryMedium,
  ChevronDown,
  ChevronRight,
  Copy,
  Download,
  History,
  Info,
  RotateCcw,
  Timer,
  TrendingUp,
  Zap,
} from "lucide-react"
import { runtimeDuration, runtimeMetrics, runtimeValue } from "./RuntimeEstimate"
import { action, type Device, type Forecast } from "./model"
import { dateLocale, localeCode, localizeMessage, t } from "./i18n"
import { cellName, formatReading } from "./reading"
import { BluetoothInfo, ReceptionInfo } from "./ReceptionInfo"
import { copy } from "./clipboard"
import { Feedback, ConfirmAction } from "./Feedback"
import "./analysis.css"

type Sample = {
  time: number
  raw: number
  mv: number
  charging: boolean
  candidate: number
  display: number
  phase: string
  reason: string
  baseCurve?: number
  localDelta?: number
  rejectedCurve?: number
  calibrated: boolean
  voltageOnly: boolean
  rawLevel?: string
  level?: string
}
type Stat = number | null
import {provenance,sourceLabel,type Calibration} from "./Calibration"
type Dwell={n:number;secondsPerPoint:Stat;tests:number;maeSeconds:Stat}
type Adaptive={
  state:"off"|"ordinal"|"changed"|"disagreement"|"personalized"|"partial"|"learning"
  observed:[number,number]|null
  baseCurve:Stat;delta:number;changedAt:Stat;plateau:Stat;plateauCount:number;tail:Stat;tailCount:number
  validationRuns:number;allowedCorrection:number;raw:boolean
  bands:{from:number;to:number;raw:Dwell;curve:Dwell;passes:number;tests:number;rawMae:Stat;curveMae:Stat;adjustedMae:Stat;validatedDelta:number}[]
}
type Study = {
  adaptive?:Adaptive
  calibration?:Calibration
  gauge?:string
  anchors?:{full:number;low:number;paired:number;rawError:number|null;curveError:number|null;priorError:number|null;winner?:string;events:{at:number;full:boolean;reference?:number;raw?:number;curve?:number;selectedRaw:boolean}[]}
  forecast?: Forecast
  device?: string
  held: number
  medianRebound: Stat
  part: string
  scale: string
  voltage?: {
    fit: "learning" | "consistent" | "divergent" | null
    levels: number
    bias: Stat
    chargingMv: Stat
    dischargingMv: Stat
    quietMv: Stat
  }
  samples: number
  recent: Sample[]
  medianSampleSec: Stat
  medianDrop: Stat
  medianWakeRise: Stat
  medianPlugJump: Stat
  medianUnplugShift: Stat
  medianVoltageChangeMv: Stat
  chargeStep: Stat
  stepSeconds: Stat
  falseTops: number
  plateauSec: number
  fullSignal: boolean
  nonCharging: { rawRises: number; candidateRises: number; displayedRises: number }
  drainSeconds: Stat
  averageDrainRate?: Stat
  chargeSeconds: Stat
  rejectedDrops: number
  sourceHolds: number
}
type Report = { batteries: Study[]; forecast?: Forecast }
const timeText = (time: number) =>
  new Date(time * 1000).toLocaleString(dateLocale(), {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
    second: "2-digit",
    hour12: false,
  })
function phase(s: Sample) {
  if (s.phase === "confirmed") return t("设备确认充满")
  if (s.phase === "likely") return t("可能已充满")
  if (s.phase === "settling") return t("正在确认充电是否结束")
  return s.charging ? t("充电中") : t("未充电")
}
function explanation(s: Sample) {
  if (s.reason === "confirmRise" && !s.charging && s.display < s.candidate)
    return t("读数回升，确认前保留原值")
  if (s.reason === "reacquired") return t("采用新的稳定读数")
  if (s.phase === "likely") return t("充电已停止，满格读数保持稳定。")
  if (s.phase === "confirmed" || s.phase === "settling") return phase(s)
  if (s.reason === "confirmRise") return t("等待确认电量回升")
  if (s.reason === "confirmDip") return t("等待确认电压下降")
  if (s.reason === "confirmDrop") return t("正在核对电量下降")
  if (s.reason === "sourceChange") return t("正在核对来源变化")
  if (s.reason === "unplugTransition") return t("正在核对拔线后的变化")
  if (s.reason === "voltageRecovery") return t("电压回升，原始电量未变")
  if (s.reason === "plugTransition") return t("正在核对充电时的跳变")
  if (s.rejectedCurve != null) return t("采用设备上报值")
  if (s.calibrated || s.voltageOnly || s.reason === "calibration") return t("按电压曲线换算")
  return t("采用设备上报值")
}
function decision(s: Sample) {
  const why = explanation(s)
  if (s.display === s.candidate || s.reason === "reacquired" ||
      (s.reason === "confirmRise" && !s.charging && s.display < s.candidate)) return why
  return why + " · " + t("暂时保留上次读数")
}
const speed = (v: number) => v.toLocaleString(dateLocale(), { maximumSignificantDigits: 2 }) + " " + t("% / 小时")
function values(s: Sample, scale: string) {
  const fmt = (percent: number, level?: string) =>
    level || scale === "Percent" ? formatReading({ percent, level, full: s.phase === "confirmed" }) : t("未知")
  return [
    s.voltageOnly ? s.mv + " mV" : fmt(s.raw, s.rawLevel),
    s.calibrated || s.voltageOnly || s.reason === "calibration" ? s.candidate + "%" : t("未使用"),
    fmt(s.display, s.level),
  ]
}
const adjusted = (s: Sample) => s.rejectedCurve != null || s.calibrated || s.raw !== s.candidate || s.candidate !== s.display
const changed = (s: Sample, i: number, a: Sample[]) =>
  !i ||
  (["raw", "display", "candidate", "charging", "phase", "reason", "rejectedCurve", "level", "rawLevel", "calibrated", "voltageOnly"] as const).some(
    (k) => a[i - 1][k] !== s[k],
  )
function Metric({ name, value }: { name: string; value: string | number }) {
  return (
    <div className="an-metric">
      <span>{name}</span>
      <b>{value}</b>
    </div>
  )
}
function adaptiveLabel(state:Adaptive["state"]){
  if(state==="disagreement")return t("原始电量")+" ≠ "+t("电压校准")
  return t(({off:"已停用",ordinal:"分档百分比",changed:"特征变化，重新学习",personalized:"已验证局部修正",partial:"已覆盖部分区间",learning:"学习中"})[state])
}
function RangeEvidence({data:a}:{data:Adaptive}){
  if(a.state==="off"||a.state==="ordinal")return null
  const score=(value:Stat)=>value==null?t("样本不足"):value.toLocaleString(dateLocale())+" pp"
  return <details className="range-evidence">
    <summary>{t("分段学习")} · {t("滚动回测")} ({a.bands.length})</summary>
    <p className="text-xs text-muted">{t("按耗时回测，不能证明实际容量")}</p>
    {a.changedAt!=null && <Metric name={t("特征变化，重新学习")} value={timeText(a.changedAt)}/>}
    {a.observed && <Metric name={t("观察范围")} value={a.observed.join("–")+"%"}/>}
    {a.baseCurve!=null && <Metric name={t("电压校准")} value={a.baseCurve+"%"+(a.delta?" "+(a.delta>0?"+":"")+a.delta+" pp":"")}/>}
    {a.plateauCount>0 && <Metric name={t("充电平台")+" ×"+a.plateauCount} value={a.plateau==null?t("学习中"):a.plateau+"%"}/>}
    {a.tailCount>0 && <Metric name={t("疑似放电末段")+" ×"+a.tailCount} value={a.tail==null?t("学习中"):a.tail+"%"}/>}
    {[...a.bands].reverse().map(b=><section key={b.from} className="mt-2 py-2 border-t border-separator">
      <strong className="text-sm" dir="ltr">{b.from}–{b.to}%</strong>
      {([b.raw,b.curve]).map((r,i)=>r.n>0 && <div key={i} className="mt-1 text-xs">
        <b>{t(i===0&&a.raw?"原始电量":"电压校准")} · ×{r.n}</b>
        <Metric name={t("秒 / 百分点")} value={r.secondsPerPoint?.toLocaleString(dateLocale())??t("学习中")}/>
        {r.tests>0 && <Metric name={t("平均绝对偏差")+" ×"+r.tests} value={r.maeSeconds?.toLocaleString(dateLocale())+" s"}/>}
      </div>)}
      {b.passes>0 && <Metric name={t("后续验证次数")} value={b.tests+" · ≥ "+a.validationRuns}/>}
      {b.tests>0 && [b.rawMae,b.curveMae,b.adjustedMae].map((v,i)=><Metric key={i} name={t("平均绝对偏差")+" · "+[t("原始电量"),t("电压校准"),t("分段学习")][i]} value={score(v)}/>)}
      {b.validatedDelta!==0 && <Metric name={t("已验证局部修正")} value={score(b.validatedDelta)}/>}
    </section>)}
  </details>
}
function TrendStats({ trend: r }: { trend: NonNullable<Forecast["trend"]> }) {
  const number = (v: number) => v.toLocaleString(dateLocale(), { maximumFractionDigits: 2 })
  const unit = " " + t("个百分点")
  if (r.dwell.length) return (
    <section className="an-learning">
      <h4>{t("各档位持续时间中位数")}</h4>
      {r.dwell.map(([level, hours, count]) =>
        <Metric key={level} name={level} value={runtimeDuration(hours) + " · ×" + number(count)} />)}
    </section>
  )
  if (!r.days) return null
  return (
    <section className="an-learning">
      <h4>{t("自动学习")}</h4>
      <Metric name={t("观测天数")} value={number(r.days)} />
      <Metric name={t("有耗电的天数")} value={number(r.dischargeDays)} />
      <Metric name={t("有效下降次数")} value={number(r.drops) + " · " + number(r.points) + unit} />
      {!!r.onlineHours && <Metric name={t("观测在线时长")} value={runtimeDuration(r.onlineHours)} />}
      {!!r.elapsedHours && <Metric name={t("含休眠的观测时长")} value={runtimeDuration(r.elapsedHours)} />}
      {[r.week,r.month].map((v,i) => v != null &&
        <Metric key={i} name={t("日均耗电") + " · " + (i ? t("30 天") : t("7 天"))} value={number(v) + "%"} />)}
      <details>
        <summary>{t("滚动回测")}<ChevronDown size={14} /></summary>
        <p>{t("历史回测次数")} · {t("平均绝对误差")}</p>
        {[...r.checks,r.tick].map(([count,error],i) =>
          <Metric key={i} name={i === 4 ? t("到下一次下降") : runtimeDuration([1,3,7,14][i]*24)}
            value={error == null ? t("样本不足") : number(count) + " · " + number(error) + (i === 4 ? "%" : unit)} />)}
      </details>
    </section>
  )
}
function LearningStats({ data: l }: { data: NonNullable<Forecast["learning"]> }) {
  const number = (n: number, digits = 1) => n.toLocaleString(dateLocale(), { maximumFractionDigits: digits })
  const pct = (v: number) => number(v) + "%"
  return (
    <div className="an-learning">
      <h4>{t("充电习惯")}</h4>
      <Metric name={t("通常开始充电的电量")} value={l.target == null ? t("样本不足") : pct(l.target)} />
      <Metric name={t("有效充电次数")} value={number(l.charges)} />
      <Metric name={t("等效放电次数")} value={number(l.points / 100, 2) + " · " + number(l.points) + " " + t("个百分点")} />
      {l.bands.length > 0 && <details>
        <summary>{t("分段耗电速度")}<ChevronDown size={14} /></summary>
        {l.bands.slice().reverse().map(([low, high, rate]) => (
          <Metric key={low} name={"\u2066" + pct(high) + " → " + pct(low) + "\u2069"}
            value={rate.toLocaleString(dateLocale(), { maximumSignificantDigits: 2 }) + " " + t("% / 小时")} />
        ))}
      </details>}
      <Metric name={t("历史回测次数")} value={number(l.tests)} />
      {l.error != null && <Metric name={t("误差中位数")} value={pct(l.error)} />}
      {l.bias != null && <Metric name={t("平均预测偏差")} value={(l.bias > 0 ? "+" : "") + pct(l.bias)} />}
      {l.coverage != null && <Metric name={t("落在预测范围内的比例")} value={pct(l.coverage)} />}
    </div>
  )
}
function Prediction({ forecast: f, record }: { forecast?: Forecast; record: boolean }) {
  const value = runtimeValue(f)
  const info = !record ? t("需先开启电量记录。")
    : f?.reason === "scale" ? t("仅有电量档位，无法估算时间")
    : f?.reason === "offline" ? t("暂无读数")
    : f?.reason === "externalPower" ? t("已接通电源")
    : f?.reason === "unknownPower" ? t("电源状态未知")
    : f?.reason === "full" ? ""
    : f?.guidance && !value ? ""
    : f?.reason === "changed" ? t("近期耗电速度已变化")
    : f?.trend?.stage === "changed" && !f.charging ? t("近期耗电速度已变化")
    : !value && f?.learning?.next ? t("充电习惯")
    : !value && f?.trend?.stage === "verify" ? t("正在验证耗电规律")
    : !value && f?.trend && !f.charging ? t("正在收集放电记录")
    : !value || !f?.confidence ? ""
    : f?.confidence === 2 ? t("可信度高") : t("可信度中等")
  return (
    <>
      <div className="an-line an-title">
        <h3>{t("续航预测")}</h3>
      </div>
      {record && f && f.reason !== "scale" && f.reason !== "offline" &&
        runtimeMetrics(f).map(([name, text]) => <Metric key={name} name={name} value={text} />)}
      {record && <RuntimeGuidance forecast={f} />}
      {f?.updated && record ? (
        <details className="an-forecast">
          <summary><span>{[info, t("上次更新")].filter(Boolean).join(" · ")} {timeText(f.updated)}</span><ChevronDown size={14} /></summary>
          {f.trend && <TrendStats trend={f.trend} />}
          {f.learning && <LearningStats data={f.learning} />}
          {value && !!f.confidence && f.toFull !== 0 && <Metric name={t("预测可信度")} value={f.confidence === 2 ? t("可信度高") : t("可信度中等")} />}
          {f.rate != null && <Metric name={t("放电速度")} value={speed(f.rate)} />}
          {f.weekRate != null && <Metric name={t("放电速度") + " · " + t("7 天")} value={speed(f.weekRate)} />}
          {f.monthRate != null && <Metric name={t("放电速度") + " · " + t("30 天")} value={speed(f.monthRate)} />}
          {f.guidance && <>
            <Metric name={t("有效放电时长")} value={f.observedHours ? runtimeDuration(f.observedHours) : "—"} />
            <Metric name={t("近期放电周期")} value={f.cycles.toLocaleString(dateLocale())} />
            <Metric name={t("有效放电区间")} value={f.runs.toLocaleString(dateLocale())} />
          </>}
          <p className="text-muted">{t("续航根据实际放电记录估算，使用强度变化会影响结果。")}</p>
        </details>
      ) : info && <p className="text-muted">{info}</p>}
    </>
  )
}
function Amount({ text }: { text: string }) {
  return /^\d+%$/.test(text) ? (
    <b>
      {text.slice(0, -1)}
      <small>%</small>
    </b>
  ) : (
    <strong>{text}</strong>
  )
}

export function Analysis({
  d,
  back,
  close,
  record,
  subtitle,
}: {
  d: Device
  back?: () => void
  close: () => void
  record: boolean
  subtitle: string
}) {
  const [{ batteries: data, forecast }, setReport] = useState<Report>({ batteries: [] })
  const [part, choose] = useState<string>()
  const [pinned, pin] = useState<Sample>()
  const [tab, setTab] = useState("analysis")
  const [filter, setFilter] = useState(0)
  const [message, say] = useState("")
  const [error, fail] = useState("")
  const [loaded, ready] = useState(false)
  const generation = useRef(0)
  const body = useRef<HTMLDivElement>(null)
  const series = data.find((x) => x.part === (part ?? forecast?.part)) ?? data[0]
  const entry = usePlotEntry()
  const average = record && series?.averageDrainRate != null && series.averageDrainRate > 0 ? series.averageDrainRate : null
  const samples = series?.recent ?? []
  const s = series?.part === part && pinned ? pinned : samples.at(-1)
  const online = d.live && (!series?.part || d.batteries?.some((c) => c.name === series.part && c.online))
  useEffect(() => {
    let active = true
    async function refresh() {
      const id = generation.current
      try {
        const r = await action<Report>("analysis", { key: d.key })
        if (active && id === generation.current) {
          setReport(r)
          fail("")
          ready(true)
        }
      } catch (e) {
        if (active) fail(localizeMessage(e))
      }
    }
    const stop = pollVisible(refresh, 3000)
    return () => {
      active = false
      stop()
    }
  }, [d.key])
  useEffect(() => {
    body.current?.scrollTo(0, 0)
  }, [tab, part])
  useEffect(() => {
    if (message) {
      const id = setTimeout(() => say(""), 3500)
      return () => clearTimeout(id)
    }
  }, [message])
  async function run(fn: () => Promise<void>) {
    try {
      await fn()
    } catch (e) {
      say(localizeMessage(e))
    }
  }
  const pct = (n: Stat) => (n == null ? t("样本不足") : n + " " + t("个百分点"))
  const sec = (n: Stat) => (n == null ? t("样本不足") : n + " " + t("秒"))
  const rate = (seconds: Stat) =>
    seconds && seconds > 0
      ? speed(3600 / seconds)
      : t("样本不足")
  const fields = [t("原始电量"), t("电压校准"), t("最终显示")]
  const voltage = series?.voltage
  const numeric = series?.scale === "Percent"
  const rows = samples.filter(filter === 1 ? changed : filter === 2 ? adjusted : () => true).reverse()
  const reset = () =>
    run(async () => {
      ++generation.current
      const r = await action<Report>("resetLearning", { key: d.key })
      ++generation.current
      pin(undefined)
      choose(undefined)
      setReport(r)
      setTab("analysis")
    })
  return (
    <Modal>
      <Modal.Backdrop
        isOpen
        onOpenChange={(open) => {
          if (!open) close()
        }}
      >
        <Modal.Container scroll="inside">
          <Modal.Dialog className="analysis-dialog sm:max-w-[552px]">
            <Modal.CloseTrigger />
            <Modal.Header>
              <div className="device-heading flex items-center gap-3 min-w-0 pr-6">
                {back && (
                  <Button variant="ghost" size="sm" isIconOnly aria-label={t("设备详情")} onPress={back}>
                    <ArrowLeft size={17} />
                  </Button>
                )}
                <div className="min-w-0">
                  <Modal.Heading className="truncate">{d.name}</Modal.Heading>
                  <div className="text-muted text-xs mt-1">{subtitle}</div>
                </div>
                <span aria-hidden className="year-art" />
              </div>
            </Modal.Header>
            <Modal.Body ref={body}>
              {message && <Feedback message={message} />}
              <div className="an-wrap" dir={["ar", "fa", "he"].includes(localeCode()) ? "rtl" : "ltr"}>
                {data.length > 1 && (
                  <div className="an-chips">
                    {data.map((x) => (
                      <button
                        type="button"
                        key={x.part}
                        aria-pressed={series === x}
                        onClick={() => {
                          pin(undefined)
                          choose(x.part)
                        }}
                      >
                        {cellName(x.part, d.kind)}
                      </button>
                    ))}
                  </div>
                )}
                {!record && <div className="text-xs text-muted">{t("仅本次运行")}</div>}
                {error && <p role="alert">{error}</p>}
                <Tabs
                  variant="secondary"
                  className="w-full min-w-0"
                  selectedKey={tab}
                  onSelectionChange={(k) => setTab(String(k))}
                >
                  <Tabs.ListContainer className="w-full">
                    <Tabs.List className="w-full" aria-label={t("电量分析")}>
                      <Tabs.Tab id="analysis">
                        <Activity size={16} />
                        {t("电量分析")}
                        <Tabs.Indicator />
                      </Tabs.Tab>
                      <Tabs.Tab id="log">
                        <History size={16} />
                        {t("采样记录")}
                        <Tabs.Indicator />
                      </Tabs.Tab>
                    </Tabs.List>
                  </Tabs.ListContainer>
                  <Tabs.Panel id="analysis">
                    {!pinned && d.bluetoothSources && <BluetoothInfo d={d} />}
                    {d.reception && !pinned && <ReceptionInfo data={d.reception} kind={d.kind} part={series?.part} />}
                    {!s && forecast && <Prediction forecast={forecast} record={record} />}
                    {series && s && (
                      <>
                        <div className="an-line">
                          <span>
                            {pinned ? t("采样记录") : online ? t("最新读数") : t("上次电量")} · {timeText(s.time)}
                          </span>
                          {pinned && (
                            <button onClick={() => pin(undefined)}>
                              {t("最新读数")} <ArrowUpRight size={14} />
                            </button>
                          )}
                        </div>
                        <div className="an-report">
                          <div className="an-values">
                            {values(s, series.scale).map((text, i) => (
                              <div key={i}>
                                <span>{fields[i]}</span>
                                <Amount text={text} />
                                {i !== 2 && <ArrowRight size={16} />}
                              </div>
                            ))}
                          </div>
                          <div className="an-evidence">
                            <Metric name={t("读数来源")} value={d.systemPower ? "Windows" : s.calibrated || s.voltageOnly ? t("电压校准") : t("实机读数")} />
                            {s.rejectedCurve != null && (
                              <Metric name={t("电压校准") + " · " + t("未使用")} value={s.rejectedCurve + "%"} />
                            )}
                            {s.display !== s.candidate && (
                              <Metric name={t("本次目标值")} value={numeric ? s.candidate + "%" : values(s, series.scale)[0]} />
                            )}
                          </div>
                          <div className="an-reason">
                            <Info size={16} />
                            <div>
                              <b>
                                {phase(s)}
                                {s.mv > 0 && " · " + (s.mv / 1000).toFixed(3) + " V"}
                              </b>
                              {s.phase !== "confirmed" && s.phase !== "settling" && (
                                <p>
                                  {d.systemPower ? t("多块电池由 Windows 汇总。这里直接显示系统电量，不做二次校准。") : decision(s)}
                                </p>
                              )}
                              {s.phase === "plateau" && <p>{t("仍在充电，满格不代表已充满。")}</p>}
                            </div>
                          </div>
                        </div>
                        {!pinned && <Prediction forecast={series.forecast} record={record} />}
                        <div className="an-line an-title">
                          <h3>{d.systemPower ? t("本机电池") : t("自动学习")}</h3>
                          <span>
                            {t("有效采样")} · {series.samples.toLocaleString(dateLocale())}
                          </span>
                        </div>
                        <div className="an-list">
                          {numeric && !s.voltageOnly && (
                            <>
                              <div>
                                <BatteryMedium />
                                <div className="an-pace">
                                  <Metric name={average == null ? t("放电速度") : t("近期平均放电速度")}
                                    value={average == null ? rate(series.drainSeconds) : speed(average)} />
                                  {average != null && <motion.small {...entry}>{t("含待机时间，按实际记录的电量变化计算")}</motion.small>}
                                </div>
                              </div>
                              <div>
                                <BatteryCharging />
                                <Metric name={t("充电速度")} value={rate(series.chargeSeconds)} />
                              </div>
                            </>
                          )}
                          <div>
                            <Timer />
                            <Metric name={t("采样间隔")} value={sec(series.medianSampleSec)} />
                          </div>
                          {!d.systemPower && series.gauge && <div><Activity/><Metric name={t("原始电量")} value={({
                            voltageOnly:t("仅电压"),ordinal:t("格数")+" / "+t("状态码"),coarse:t("分档百分比"),
                            unstable:t("波动较大"),supported:t("原始电量")+" ✓",conflict:t("电压校准")+" ✓"
                          } as Record<string,string>)[series.gauge]??t("样本不足")}/></div>}
                          {!d.systemPower && series.calibration && <>
                            <div><Activity/><Metric name={t("优先来源")} value={sourceLabel(series.calibration.preferredSource)}/></div>
                            {s.mv>0 && <div><Activity/><Metric name={t("曲线来源")} value={provenance(series.calibration.curveSource)}/></div>}
                          </>}
                          {!d.systemPower && series.anchors && <>
                            <div><Activity/><Metric name={t("校准学习")} value={series.calibration?.learning===false?t("已停用"):series.anchors.winner?sourceLabel(series.anchors.winner):series.adaptive?adaptiveLabel(series.adaptive.state):t("样本不足")}/></div>
                            <div><BatteryCharging/><Metric name={t("设备确认充满")} value={"×"+series.anchors.full}/></div>
                            <div><BatteryMedium/><Metric name={t("硬件低电信号")} value={"×"+series.anchors.low}/></div>
                            {series.anchors.paired>0 && [series.anchors.rawError,series.anchors.curveError,series.anchors.priorError].map((e,i)=>e==null?null:<div key={i}><Activity/><Metric name={t("平均绝对偏差")+" · "+[t("原始电量"),t("电压校准"),t("当时所选来源")][i]} value={e.toLocaleString(dateLocale())+" pp · ×"+series.anchors!.paired}/></div>)}
                          </>}
                          {voltage?.fit && (
                            <>
                              <div>
                                <Activity />
                                <Metric name={t("电压校准")} value={voltage.fit === "divergent"
                                  ? t("曲线与上报值持续偏离")
                                  : voltage.fit === "consistent" ? t("曲线与上报值相符") : t("样本不足")} />
                              </div>
                              <div>
                                <TrendingUp />
                                <Metric name={t("曲线偏差中位数") + " · ×" + voltage.levels}
                                  value={voltage.bias == null ? t("样本不足") : (voltage.bias > 0 ? "+" : "") + pct(voltage.bias)} />
                              </div>
                            </>
                          )}
                          {s.mv > 0 && voltage && ([
                            [t("充电中"), voltage.chargingMv],
                            [t("未充电"), voltage.dischargingMv],
                            [t("平稳期"), voltage.quietMv],
                          ] as const).map(([label, mv]) => mv == null ? null : (
                            <div key={label}>
                              <Activity />
                              <Metric name={t("电压波动") + " · " + label} value={mv + " mV"} />
                            </div>
                          ))}
                          {s.mv > 0 && (!voltage || [voltage.chargingMv, voltage.dischargingMv, voltage.quietMv].every(v => v == null)) && (
                            <div>
                              <Activity />
                              <Metric
                                name={t("电压波动")}
                                value={
                                  series.medianVoltageChangeMv == null
                                    ? t("样本不足")
                                    : series.medianVoltageChangeMv + " mV"
                                }
                              />
                            </div>
                          )}
                          {numeric && !s.voltageOnly && (
                            <>
                              <div>
                                <BatteryCharging />
                                <Metric name={t("充电步长")} value={pct(series.chargeStep)} />
                              </div>
                              <div>
                                <Zap />
                                <Metric name={t("每步用时")} value={sec(series.stepSeconds)} />
                              </div>
                            </>
                          )}
                          {!d.systemPower && numeric && !s.voltageOnly && (
                            <div>
                              <TrendingUp />
                              <Metric name={t("满格后回落")} value={series.falseTops} />
                            </div>
                          )}
                        </div>
                        {!d.systemPower && <details>
                          <summary>
                            {t("更多特征")}
                            <ChevronDown size={15} />
                          </summary>
                          {numeric && (
                            <>
                              <Metric name={t("典型回升幅度")} value={pct(series.medianRebound)} />
                              {!s.voltageOnly && !series.fullSignal && (
                                <Metric name={t("满格最短观察时间")} value={sec(series.plateauSec)} />
                              )}
                              <Metric name={t("暂缓更新次数")} value={series.held} />
                              <Metric name={t("已过滤的短暂下降")} value={series.rejectedDrops} />
                              <Metric name={t("来源切换暂缓次数")} value={series.sourceHolds} />
                              <Metric name={t("放电步长")} value={pct(series.medianDrop)} />
                              <Metric name={t("唤醒后回升")} value={pct(series.medianWakeRise)} />
                              <Metric name={t("接电跳变")} value={pct(series.medianPlugJump)} />
                              <Metric name={t("断电变化")} value={pct(series.medianUnplugShift)} />
                            </>
                          )}
                          {[
                            series.nonCharging.rawRises,
                            series.nonCharging.candidateRises,
                            series.nonCharging.displayedRises,
                          ].map((n, i) =>
                            i === 1 && !samples.some((r) => r.calibrated) ? null : (
                              <Metric key={i} name={t("未充电时回升") + " · " + fields[i]} value={n} />
                            ),
                          )}
                        </details>}
                        {!d.systemPower && series.adaptive && <RangeEvidence data={series.adaptive}/>}
                        {!!series.anchors?.events.length && <details>
                          <summary>{t("校准学习")} · {t("采样记录")} ({series.anchors.events.length})</summary>
                          {[...series.anchors.events].reverse().map(a=><div key={a.at} className="py-2 border-b border-separator">
                            <div className="text-xs text-muted">{timeText(a.at)}</div>
                            <Metric name={a.full?t("设备确认充满"):t("硬件低电信号")} value={a.reference==null?t("未知"):a.reference+"%"} />
                            <Metric name={t("原始电量")} value={a.raw==null?t("未使用"):a.raw+"%"}/>
                            <Metric name={t("电压校准")} value={a.curve==null?t("未使用"):a.curve+"%"}/>
                            {a.raw!=null && a.curve!=null && <Metric name={t("当时所选来源")} value={a.selectedRaw?t("原始电量"):t("电压校准")}/>}
                          </div>)}
                        </details>}
                      </>
                    )}
                  </Tabs.Panel>
                  <Tabs.Panel id="log">
                    <div className="an-chips">
                      {[t("全部"), t("仅看变化"), t("仅看干预")].map((f, i) => (
                        <button type="button" key={i} aria-pressed={filter === i} onClick={() => setFilter(i)}>
                          {f}
                        </button>
                      ))}
                    </div>
                    {!!rows.length && (
                      <div className="an-sample an-head">
                        <span>{t("采样记录")}</span>
                        {fields.map((f) => (
                          <span key={f}>{f}</span>
                        ))}
                      </div>
                    )}
                    {rows.map((r) => (
                      <Button
                        variant="ghost"
                        className="an-sample"
                        key={r.time}
                        onPress={() => {
                          choose(series.part)
                          pin(r)
                          setTab("analysis")
                        }}
                      >
                        <span>
                          {timeText(r.time)}
                          <small>
                            {phase(r)}
                            {r.mv > 0 ? " · " + r.mv + " mV" : ""}
                          </small>
                        </span>
                        {values(r, series.scale).map((v, i) => (
                          <span key={i}>{v}</span>
                        ))}
                        <ChevronRight size={14} />
                        {r.display !== r.candidate && (
                          <motion.span className="an-decision" {...entry}>{decision(r)}</motion.span>
                        )}
                      </Button>
                    ))}
                    {samples.length > 0 && !rows.length && <p className="an-empty">{t("无采样")}</p>}
                  </Tabs.Panel>
                </Tabs>
                {!s && !error && (!forecast || tab === "log") && <p className="an-empty">{loaded ? t("暂无读数") : t("正在读取设备…")}</p>}
              </div>
            </Modal.Body>
            {!!series && (
              <Modal.Footer className="flex-wrap">
                <Button
                  variant="tertiary"
                  size="sm"
                  onPress={() =>
                    void run(async () => {
                      const { device: _device, part, ...safe }: Study = series
                      await copy(JSON.stringify({ name: d.name, part, ...safe, selected: s }, null, 2))
                      say(t("已复制"))
                    })
                  }
                >
                  <Copy size={15} />
                  {t("复制报告")}
                </Button>
                <Button
                  variant="tertiary"
                  size="sm"
                  onPress={() =>
                    void run(async () => {
                      await action("analysisCsv", { key: d.key, part: series.part })
                    })
                  }
                >
                  <Download size={15} />
                  CSV
                </Button>
                <div className="flex-1" />
                <ConfirmAction
                  title={t("清除此设备的学习数据？电量历史将保留。")}
                  accept={t("重新学习")}
                  onConfirm={() => void reset()}
                >
                  <Button variant="ghost" size="sm">
                    <RotateCcw size={15} />
                    {t("重新学习")}
                  </Button>
                </ConfirmAction>
              </Modal.Footer>
            )}
          </Modal.Dialog>
        </Modal.Container>
      </Modal.Backdrop>
    </Modal>
  )
}
