import { useEffect, useId, useState } from "react"
import { Button, Input, Label, Modal, TextField } from "@heroui/react"
import { Usb } from "lucide-react"
import { action } from "./model"
import { t, localizeMessage } from "./i18n"
import { microsoftStore } from "./distribution"

type DriverStatus = "missing" | "access" | "inactive" | "ready"
export type UsbCapability = { available: boolean; reason: DriverStatus | "unsupported" }
type Counts = { incoming: number; outgoing: number; pairs: number }
export type ReportEvidence = {
  count: number
  occurrence: number
  changed: number[]
  fields: {
    name: string
    unit: "percent" | "bars" | "flag" | "state" | "status" | "mV"
    distinct: number
    matches: number
    positions: {
      offset: number; mask: number; encoding?: string; max?: number
      inverted?: boolean; scaled?: boolean; calibrationRequired?: boolean
      states?: { raw: number; label: string }[]
    }[]
  }[]
}
type Latest = Counts & { seq: number; status: "empty" | "requestsOnly" | "inputOnly" | "unpaired" | "paired" }
type Evidence = Counts & {
  latest?: Latest | null
  repeated: number
  sequences?: {sequence: { offset: number; echo: number; checksum?: {type: string} };trace: number}[]
  next: "sequence" | "openPage" | "checkReports" | "repeat" | "changeState" | "verify"
  groups: (ReportEvidence & { kind: string; reportId: number; medianIntervalMs?: number })[]
}

export function LabelHelp() {
  return <details className="text-xs leading-5 text-muted">
    <summary className="cursor-pointer">{t("怎么标注？")}</summary>
    <p>{t("按部件顺序用 p1、p2 等标注厂商软件或设备显示的值。只填已知项，每轮只改变一个条件。")}</p>
    <p>{t("百分比、格数、充电（1 是，0 否）")} · <code dir="ltr">p1=78% p2=3/5 p1.charge=1</code></p>
    <p>{t("低电、休眠、电压")} · <code dir="ltr">p1=low p2.status=status:sleeping V=3810mV</code></p>
  </details>
}

export function FieldEvidence({ group }: { group: ReportEvidence }) {
  const units = {
    percent: "%", bars: t("格数"), flag: t("标志位"),
    state: t("电量档位"), status: t("状态"), mV: "mV",
  }
  return <>
    {group.occurrence > 0 && <p>{t("同 ID 的第 {n} 份回包，需核对前缀").replace("{n}", String(group.occurrence + 1))}</p>}
    {!!group.changed.length && <p className="wrap-anywhere">{t("变化位置")} · {group.changed.join(", ")}</p>}
    {group.fields.map((f, i) => <div key={i} className="wrap-anywhere">
      <bdi className="font-medium text-foreground">{f.name}</bdi> · {units[f.unit]} · {f.distinct < 2
        ? t("还需要一个不同的读数")
        : !f.matches ? t("未找到匹配")
        : f.matches > 1 ? t("多个可能位置，请再对照") + " (" + f.matches + ")"
        : t("候选位置")}
      {f.positions.slice(0, 3).map((p, j) => <div key={j} className="select-text">
        <code dir="ltr">#{p.offset} · 0x{p.mask.toString(16).toUpperCase()}{p.encoding && " · " + p.encoding}
          {(p.scaled || f.unit === "bars") && " · 0–" + p.max}
          {p.states?.map(s => " · " + s.raw + "→" + s.label)}
        </code>
        {p.inverted && " · " + t("反向")}
        {p.calibrationRequired && " · " + t("估算前需校准")}
      </div>)}
    </div>)}
  </>
}

export type UsbSession = {
  progress?: Counts & { elapsedMs: number }
  analysis?: Evidence
  error?: string
  watching?: boolean
  observations: number
  running: boolean
  traces: {
    seq: number
    label: string
    events: { ms: number; kind: "input" | "output" | "feature"; incoming: boolean; hex: string }[]
  }[]
}

function UsbInstaller({ refresh }: { refresh: () => Promise<void> }) {
  const [launching, setLaunching] = useState(false)
  const [finished, setFinished] = useState(false)
  const [error, setError] = useState("")
  const warning = useId()
  if (microsoftStore) return <p>{driverMessage("missing")}</p>

  async function install() {
    if (launching) return
    setLaunching(true)
    setError("")
    setFinished(false)
    try {
      // The desktop confirms separately and waits for the installer to exit.
      // Refresh in place, without granting access or restarting a task.
      await action("installUSBPcap")
      await refresh()
      setFinished(true)
    } catch (e) {
      setError(localizeMessage(e))
    } finally {
      setLaunching(false)
    }
  }

  return (
    <div className="space-y-2">
      <strong className="text-sm font-medium text-foreground">{t("USBPcap · 厂商通信")}</strong>
      <p>{t("USBPcap 用于抓取厂商软件的电量查询和回包。日常监测无需安装。")}</p>
      <p id={warning}>{t("安装需要管理员权限，完成后可能需要重启电脑。")}</p>
      <Button type="button" size="sm" variant="outline" aria-describedby={warning}
        isDisabled={launching} onPress={() => void install()}>
        {t("安装 USBPcap")}
      </Button>
      {error && <p role="alert" className="text-foreground">{error}</p>}
      {finished && <p role="status">{t("安装程序已结束，尚未检测到驱动。若安装程序提示重启，请保存工作后重启电脑。")}</p>}
    </div>
  )
}

function driverMessage(status: UsbCapability["reason"]) {
  if (microsoftStore && (status === "access" || status === "missing")) return t("商店版不安装 USBPcap，也不会请求管理员权限。当前无法监听厂商通信，仍可导入配置和读取设备报告。")
  if (status === "ready") return t("USBPcap 已就绪。AI 客户端可按需监听厂商通信。")
  if (status === "inactive") return t("USBPcap 已安装，但驱动尚未生效。请按安装向导的提示重启电脑，无需重复安装。普通读取不受影响。")
  if (status === "access") return t("抓包需要管理员权限。请从托盘退出，再右键以管理员身份运行 BatteryHub。")
  return t("当前设备不支持观察厂商通信，仍可读取已选报告。")
}

export function UsbSetup() {
  return (
    <Modal>
      <Button size="sm" variant="ghost"><Usb size={15} aria-hidden />USBPcap</Button>
      <Modal.Backdrop>
        <Modal.Container scroll="inside">
          <Modal.Dialog className="max-w-[420px]">
            <Modal.CloseTrigger />
            <Modal.Header>
              <Modal.Heading className="flex items-center gap-3">
                <span className="grid size-9 place-items-center rounded-xl bg-surface-secondary"><Usb size={19} aria-hidden /></span>
                USBPcap
              </Modal.Heading>
            </Modal.Header>
            <Modal.Body className="text-sm leading-6 text-muted wrap-anywhere">
              <UsbStatus />
            </Modal.Body>
            <Modal.Footer>
              <Button slot="close" variant="secondary">{t("关闭")}</Button>
            </Modal.Footer>
          </Modal.Dialog>
        </Modal.Container>
      </Modal.Backdrop>
    </Modal>
  )
}

// Mounted only when the user opens the shortcut. This check never creates
// a device task, grants report access, or starts the installer.
export function UsbStatus({onStatus}:{onStatus?:(s:DriverStatus)=>void}={}) {
  const [status, setStatus] = useState<DriverStatus>()
  const [error, setError] = useState("")
  async function refresh() {
    const next=await action<DriverStatus>("usbpcapStatus")
    setStatus(next)
    onStatus?.(next)
  }
  useEffect(() => {
    void refresh().catch((e) => setError(localizeMessage(e)))
  }, [])
  return (
    <>
      {onStatus && status==="ready" ? null : error ? <p role="alert">{error}</p> : status === "missing" ? (
        <UsbInstaller refresh={refresh} />
      ) : <p role="status">{status ? driverMessage(status) : t("正在检查 USBPcap…")}</p>}
    </>
  )
}

export function UsbAccess({ capability, session, refresh }: {
  capability: UsbCapability
  session?: UsbSession | null
  refresh: () => Promise<void>
}) {
  if (capability.reason === "missing") return <UsbInstaller refresh={refresh} />
  if (capability.reason !== "ready") return <div className="bh-bar">
    <span role="status">{driverMessage(capability.reason)}</span>
    <Button size="sm" variant="secondary" onPress={() => void refresh()}>{t("重新检测")}</Button>
  </div>
  return <div className="space-y-2">
    <div className="bh-bar text-sm">
      <Usb size={16} aria-hidden /><strong>USBPcap</strong>
      <span role="status" className="text-muted">{!session ? t("已就绪")
        : session.running ? t("正在监听")
        : t("可用 · 未监听")}</span>
    </div>
    {session && (session.running || session.analysis?.latest) &&
      <TrafficCounts data={session.running ? session.progress : session.analysis?.latest ?? undefined} />}
  </div>
}

function nextStep(next: Evidence["next"]) {
  switch (next) {
    case "sequence": return t("发现可能的递增序号。请核对三组请求与回显，并独立确认命令用途。")
    case "openPage": return t("未收到通信。再次监听时打开厂商软件的设备页。")
    case "checkReports": return t("只看到发送数据，请检查所选回包和接口。")
    case "repeat": return t("重复样本不足。保持状态不变，再监听一次。")
    case "verify": return t("发现候选电量字段。请用第三个读数验证，并让 AI 回放。")
    case "changeState": return t("标注实际电量或充电状态，每次只改变一项再监听。")
  }
}

function captureHint(status: Latest["status"]) {
  switch (status) {
    case "empty": return t("本轮没有匹配的收发记录。先开始监听，再让厂商软件或网页连接设备。确认它能显示实时电量。只有 BatteryHub 在运行时，监听不会主动发出查询。")
    case "requestsOnly": return nextStep("checkReports")
    case "inputOnly": return t("仅收到上报。设备可能主动推送，请让 AI 比较不同状态下的报告。")
    case "unpaired": return t("收发记录没有按时序配对。请核对接口，并从厂商软件连接设备前开始监听。")
    case "paired": return t("已找到可能的请求与回复，还需要对照实际电量。")
  }
}

function TrafficCounts({ data }: { data?: Counts }) {
  return <dl className="grid grid-cols-3 gap-2 rounded-xl bg-surface-secondary p-4 text-center">
    {[t("已发送"), t("已接收"), t("可能的配对")].map((title, i) =>
      <div key={title}>
        <dt className="text-xs text-muted">{title}</dt>
        <dd className="mt-1 text-lg font-medium tabular-nums">{[data?.outgoing, data?.incoming, data?.pairs][i] ?? 0}</dd>
      </div>)}
  </dl>
}

export function UsbControls({ usb, initiallyOpen = false, busy, starting, capture, stop, label, setLabel }: {
  label: string
  setLabel: (label: string) => void
  usb: UsbSession
  initiallyOpen?: boolean
  busy: boolean
  starting: boolean
  capture: () => void
  stop: () => void
}) {
  const [open, show] = useState(initiallyOpen)
  const [baseline, setBaseline] = useState(0)
  const running = starting || usb.running
  const finished = !running && ((usb.traces.at(-1)?.seq ?? 0) > baseline || !!usb.error)
  const result = usb.analysis
  const title = t("通信分析")
  const listen = t("开始监听")
  const end = t("结束并分析")
  const seconds = Math.floor((usb.progress?.elapsedMs ?? 0) / 1000)
  const time = String(Math.floor(seconds / 60)).padStart(2, "0") + ":" + String(seconds % 60).padStart(2, "0")
  const ready = !busy && !running
  function start() {
    setBaseline(usb.traces.at(-1)?.seq ?? 0)
    capture()
  }
  return (
    <div className="space-y-2 border-t border-separator pt-3">
      <div className="bh-bar">
        {!running && <Button size="sm" isDisabled={!ready} onPress={() => {show(true);start()}}>
          {listen}
        </Button>}
        <Button size="sm" variant="secondary" onPress={() => {
          setBaseline(Math.max(0, (usb.traces.at(-1)?.seq ?? 0) - 1))
          show(true)
        }}>
          <Usb size={15} />{title}{running && " · " + time}
        </Button>
        <span className="tabular-nums">{t("已监听")} · {usb.observations}</span>
        {running && <Button size="sm" variant="ghost" onPress={stop} isDisabled={starting}>{end}</Button>}
      </div>
      {!running && usb.error ? <p role="alert">{localizeMessage(usb.error)}</p> : !running && result?.latest ? <p role="status">#{result.latest.seq} · {captureHint(result.latest.status)}</p>
        : <p>{t("AI 可按需监听厂商通信。")}</p>}
      <Modal.Backdrop isOpen={open} onOpenChange={show}>
        <Modal.Container scroll="inside">
          <Modal.Dialog className="max-w-md">
            <Modal.CloseTrigger />
            <Modal.Header><Modal.Heading>{title}</Modal.Heading></Modal.Header>
            <Modal.Body className="gap-4 text-sm leading-6">
              {running ? (
                <>
                  <div role="status" className="flex items-center justify-between gap-2">
                    <span>{t("正在监听设备通信")}</span>
                    <span className="tabular-nums">{time}</span>
                  </div>
                  <TrafficCounts data={usb.progress} />
                  <p className="text-muted">{usb.watching ? t("持续监听中，客户端可随时停止并分析。") : t("保持接收器连接，在厂商软件中打开设备页。检测到重复通信后会自动结束，最长 60 秒。")}</p>
                </>
              ) : finished && usb.error ? <p role="alert">{localizeMessage(usb.error)}</p>
                : finished && result ? (
                  <>
                    {result.latest && <>
                      <div className="font-medium">{t("本轮记录")} · #{result.latest.seq}</div>
                      <TrafficCounts data={result.latest} />
                      {result.latest.status !== "paired" && <p>{captureHint(result.latest.status)}</p>}
                    </>}
                    {(!result.latest || usb.traces.length > 1) && <>
                    <div className="font-medium">{t("近期记录")} · {usb.traces.length}</div>
                    <TrafficCounts data={result} />
                    </>}
                    {(!result.latest || result.latest.status === "paired") && <p>{nextStep(result.next)}</p>}
                    {result.sequences?.map(({sequence:s,trace},i)=><p key={i} className="text-xs text-muted">
                      #{trace} · {t("序号候选")} · OUT #{s.offset} → IN #{s.echo} {s.checksum?.type}
                    </p>)}
                    {result.groups.map((g, index) => <div key={index} className="border-t border-separator pt-2 text-xs leading-5 text-muted">
                      <strong className="font-medium text-foreground">{g.kind} · ID {g.reportId.toString(16).toUpperCase().padStart(2,"0")} · ×{g.count}</strong>
                      {g.medianIntervalMs != null && <> · {g.medianIntervalMs} ms</>}
                      <FieldEvidence group={g} />
                    </div>)}
                  </>
                ) : (
                  <>
                    <p>{t("开始后，打开厂商软件的设备页，或保持页面打开等待自动更新。")}</p>
                    <p className="text-muted">{t("仅监听已授权的接口，最长 60 秒。检测到重复通信后自动分析，不会向设备发送命令。")}</p>
                  </>
                )}
              {!running && (
                <>
                <TextField value={label} onChange={setLabel} isDisabled={busy}>
                  <Label>{t("本轮实测值（可选）")}</Label>
                  <Input className="border border-separator shadow-none" maxLength={80}
                    placeholder={t("例如 78% 或 p1=78% p2=3/5 p1.charge=1")} />
                </TextField>
                <LabelHelp />
                </>
              )}
            </Modal.Body>
            <Modal.Footer className="flex-wrap">
              <Button slot="close" variant="tertiary">{running ? t("后台监听") : t("关闭")}</Button>
              {running ? <Button isDisabled={starting} onPress={stop}>{end}</Button> : <Button isDisabled={!ready} onPress={start}>{listen}</Button>}
            </Modal.Footer>
          </Modal.Dialog>
        </Modal.Container>
      </Modal.Backdrop>
      {!!usb.traces.length && (
        <details>
          <summary>{t("厂商通信记录")} · {usb.traces.length}</summary>
          <div className="mt-2 max-h-72 space-y-2 overflow-auto">
            {usb.traces.slice().reverse().map((trace) => (
              <details key={trace.seq} className="rounded-lg bg-surface-secondary p-3">
                <summary className="text-foreground">
                  #{trace.seq}{trace.label && <> · <bdi>{trace.label}</bdi></>} · {trace.events.length
                    ? t("消息数量") + " · " + trace.events.length
                    : t("无匹配通信")}
                </summary>
                {!trace.events.length && <p>{nextStep("openPage")}</p>}
                {trace.events.map((event, index) => (
                  <div key={index} dir="ltr" className="mt-2 select-text text-xs leading-5 tabular-nums">
                    <strong className="text-foreground">{event.incoming ? "IN" : "OUT"}</strong>
                    {" · "}{event.kind === "feature" ? event.incoming ? "Get Feature" : "Set Feature"
                      : event.kind === "input" ? "Input" : "Output"} · +{event.ms} ms
                    <code className="block text-foreground">{event.hex}</code>
                  </div>
                ))}
              </details>
            ))}
          </div>
        </details>
      )}
    </div>
  )
}
