import { useEffect, useId, useState } from "react"
import { Button, Checkbox, Input, Label, Modal, TextField } from "@heroui/react"
import { Usb } from "lucide-react"
import { action } from "./model"
import { localizeMessage } from "./i18n"
import { local } from "./multiProfile"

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
    <summary className="cursor-pointer">{local("怎么标注？", "怎麼標註？", "How to label readings")}</summary>
    <p>{local(
      "按部件顺序用 p1、p2 等标注厂商软件或设备显示的值。只填已知项，每轮只改变一个条件。",
      "依部件順序用 p1、p2 等標註廠商軟體或裝置顯示的值。只填已知項目，每輪只改變一個條件。",
      "Use p1, p2 and so on in part order. Record only values shown on the device or in its app. Change one condition at a time.",
    )}</p>
    <p>{local("百分比、格数、充电（1 是，0 否）", "百分比、格數、充電（1 是，0 否）", "Percent, bars, charging (1 on, 0 off)")} · <code dir="ltr">p1=78% p2=3/5 p1.charge=1</code></p>
    <p>{local("低电、休眠、电压", "低電、休眠、電壓", "Low, sleeping, voltage")} · <code dir="ltr">p1=low p2.status=status:sleeping V=3810mV</code></p>
  </details>
}

export function FieldEvidence({ group }: { group: ReportEvidence }) {
  const units = {
    percent: "%", bars: local("格数", "格數", "Bars"), flag: local("标志位", "旗標", "Flag"),
    state: local("电量档位", "電量級別", "Level"), status: local("状态", "狀態", "Status"), mV: "mV",
  }
  return <>
    {group.occurrence > 0 && <p>{local("同 ID 的第 ", "同 ID 的第 ", "Same ID, reply #")}{group.occurrence + 1}{local(" 份回包，需核对前缀", " 份回覆，需核對前綴", " — verify the prefix")}</p>}
    {!!group.changed.length && <p className="wrap-anywhere">{local("变化位置", "變化位置", "Changed offsets")} · {group.changed.join(", ")}</p>}
    {group.fields.map((f, i) => <div key={i} className="wrap-anywhere">
      <bdi className="font-medium text-foreground">{f.name}</bdi> · {units[f.unit]} · {f.distinct < 2
        ? local("还需要一个不同的读数", "還需要一個不同的讀數", "Need a different reading")
        : !f.matches ? local("未找到匹配", "未找到符合項目", "No match")
        : f.matches > 1 ? local("多个可能位置，请再对照", "多個可能位置，請再比對", "Ambiguous, collect another reading") + " (" + f.matches + ")"
        : local("候选位置", "候選位置", "Candidate offset")}
      {f.positions.slice(0, 3).map((p, j) => <div key={j} className="select-text">
        <code dir="ltr">#{p.offset} · 0x{p.mask.toString(16).toUpperCase()}{p.encoding && " · " + p.encoding}
          {(p.scaled || f.unit === "bars") && " · 0–" + p.max}
          {p.states?.map(s => " · " + s.raw + "→" + s.label)}
        </code>
        {p.inverted && local(" · 反向", " · 反向", " · Inverted")}
        {p.calibrationRequired && local(" · 估算前需校准", " · 估算前須校準", " · Calibrate before estimating")}
      </div>)}
    </div>)}
  </>
}

export type UsbSession = {
  progress?: Counts & { elapsedMs: number }
  analysis?: Evidence
  error?: string
  remaining: number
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
      <strong className="text-sm font-medium text-foreground">{local(
        "观察厂商通信（可选）", "觀察廠商通訊（選用）", "Optional vendor traffic capture",
      )}</strong>
      <p>{local(
        "USBPcap 用于抓取厂商软件的电量查询和回包。日常监测无需安装。",
        "USBPcap 用於擷取廠商軟體的電量查詢和回覆。日常監測無需安裝。",
        "USBPcap captures battery queries and replies from the vendor app. It’s optional for everyday monitoring.",
      )}</p>
      <p id={warning}>{local(
        "安装需要管理员权限，完成后可能需要重启电脑。",
        "安裝需要系統管理員權限，完成後可能需要重新啟動電腦。",
        "Installation requires administrator rights and may require a restart.",
      )}</p>
      <Button type="button" size="sm" variant="outline" aria-describedby={warning}
        isDisabled={launching} onPress={() => void install()}>
        {local("安装 USBPcap", "安裝 USBPcap", "Install USBPcap")}
      </Button>
      {error && <p role="alert" className="text-foreground">{error}</p>}
      {finished && <p role="status">{local(
        "安装程序已结束，尚未检测到驱动。若安装程序提示重启，请保存工作后重启电脑。",
        "安裝程式已結束，尚未偵測到驅動程式。若安裝程式提示重新啟動，請儲存工作後重新啟動電腦。",
        "Setup closed but the driver is not yet available. If prompted by the installer, save your work and restart Windows.",
      )}</p>}
    </div>
  )
}

function driverMessage(status: UsbCapability["reason"]) {
  if (status === "ready") return local(
    "USBPcap 已就绪。选择设备后，可授权 AI 客户端自动监听厂商通信。",
    "USBPcap 已就緒。選取裝置後，可授權 AI 用戶端自動監聽廠商通訊。",
    "USBPcap is ready. Select a device to allow your AI client to observe vendor traffic.",
  )
  if (status === "inactive") return local(
    "USBPcap 已安装，但驱动尚未生效。请按安装向导的提示重启电脑，无需重复安装。普通读取不受影响。",
    "USBPcap 已安裝，但驅動程式尚未生效。請依安裝精靈的提示重新啟動電腦，無需重複安裝。一般讀取不受影響。",
    "USBPcap is installed but the driver is inactive. Restart Windows as directed by the installer. You don’t need to reinstall it. Regular reads are still available.",
  )
  if (status === "access") return local(
    "无法访问 USBPcap。请从托盘退出 BatteryHub，重新打开并确认管理员权限。",
    "無法存取 USBPcap。請從系統匣結束 BatteryHub，重新開啟並確認系統管理員權限。",
    "Cannot access USBPcap. Exit BatteryHub from the tray, reopen it and accept the administrator prompt.",
  )
  return local(
    "当前设备不支持观察厂商通信，仍可读取已选报告。",
    "目前裝置不支援觀察廠商通訊，仍可讀取所選報告。",
    "Vendor traffic capture is unavailable for this device. You can still read the selected reports.",
  )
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
              <Button slot="close" variant="secondary">{local("关闭", "關閉", "Close")}</Button>
            </Modal.Footer>
          </Modal.Dialog>
        </Modal.Container>
      </Modal.Backdrop>
    </Modal>
  )
}

// Mounted only when the user opens the shortcut. This check never creates
// a device task, grants report access, or starts the installer.
function UsbStatus() {
  const [status, setStatus] = useState<DriverStatus>()
  const [error, setError] = useState("")
  async function refresh() {
    setStatus(await action<DriverStatus>("usbpcapStatus"))
  }
  useEffect(() => {
    void refresh().catch((e) => setError(localizeMessage(e)))
  }, [])
  return (
    <>
      {error ? <p role="alert">{error}</p> : status === "missing" ? (
        <UsbInstaller refresh={refresh} />
      ) : <p role="status">{status ? driverMessage(status) : local(
        "正在检查 USBPcap…", "正在檢查 USBPcap…", "Checking USBPcap…",
      )}</p>}
    </>
  )
}

export function UsbConsent({ capability, selected, change, refresh }: {
  capability: UsbCapability
  selected: boolean
  change: (enabled: boolean) => void
  refresh: () => Promise<void>
}) {
  const description = useId()
  return (
    <div className="space-y-1 border-t border-separator pt-3 text-xs leading-5 text-muted">
      {capability.available && capability.reason === "ready" ? (
        <>
          <Checkbox isSelected={selected} onChange={change} aria-describedby={description}>
            <Checkbox.Content>
              <Checkbox.Control><Checkbox.Indicator /></Checkbox.Control>
              <span className="text-sm font-medium text-foreground">{local(
                "同时观察厂商通信", "同時觀察廠商通訊", "Include vendor traffic",
              )}</span>
            </Checkbox.Content>
          </Checkbox>
          <div id={description} className="space-y-1">
            <p>{local(
              "允许 AI 用 USBPcap 观察厂商软件的电量查询，最多 6 次，每次最多 60 秒。",
              "允許 AI 用 USBPcap 觀察廠商軟體的電量查詢，最多 6 次，每次最多 60 秒。",
              "Allow AI to use USBPcap to observe battery queries up to 6 times for up to 60 seconds each.",
            )}</p>
            <p className={selected ? "text-foreground" : ""}>{local(
              "驱动可能看到此设备的其他通信，无法识别发送进程。BatteryHub 在本机内存中过滤，不将记录写入磁盘。仅向所选 AI 分享此接口的厂商命令和勾选的回包，可能含设备标识。不会自动重发命令。",
              "驅動程式可能看到此裝置的其他通訊，無法識別傳送程序。BatteryHub 在本機記憶體中篩選，不將紀錄寫入磁碟。僅向所選 AI 分享此介面的廠商命令和勾選的回覆，可能含裝置識別碼。不會自動重送命令。",
              "The driver may see other traffic on this device and cannot identify the sending process. BatteryHub filters in memory and writes no trace files. Your AI receives only vendor commands on this interface and the replies you select. Reports may include device IDs. Commands are never resent automatically.",
            )}</p>
          </div>
        </>
      ) : capability.reason === "missing" ? (
        <UsbInstaller refresh={refresh} />
      ) : <p role="status">{driverMessage(capability.reason)}</p>}
    </div>
  )
}

function nextStep(next: Evidence["next"]) {
  switch (next) {
    case "sequence": return local("发现可能的递增序号。请核对三组请求与回显，并独立确认命令用途。","發現可能的遞增序號。請核對三組請求與回顯，並獨立確認指令用途。","Possible counter. Verify three request/echo pairs and independently confirm the command purpose.")
    case "openPage": return local("未收到通信。再次监听时打开厂商软件的设备页。", "未收到通訊。再次監聽時開啟廠商軟體的裝置頁。", "No traffic. Open the device page in the vendor app during the next capture.")
    case "checkReports": return local("只看到发送数据，请检查所选回包和接口。", "只看到傳送資料，請檢查所選回覆和介面。", "Only requests seen. Check the selected replies and interface.")
    case "repeat": return local("重复样本不足。保持状态不变，再监听一次。", "重複樣本不足。保持狀態不變，再監聽一次。", "Capture again under the same conditions to check for repeats.")
    case "verify": return local("发现候选电量字段。请用第三个读数验证，并让 AI 回放。", "發現候選電量欄位。請用第三個讀數驗證，並讓 AI 重播。", "Possible battery field. Verify with a third reading and ask AI to replay.")
    case "changeState": return local("标注实际电量或充电状态，每次只改变一项再监听。", "標註實際電量或充電狀態，每次只改變一項再監聽。", "Label the actual level or charging state, change one condition and capture again.")
  }
}

function captureHint(status: Latest["status"]) {
  switch (status) {
    case "empty": return local(
      "本轮没有匹配的收发记录。先开始监听，再让厂商软件或网页连接设备。确认它能显示实时电量。只有 BatteryHub 在运行时，监听不会主动发出查询。",
      "本輪沒有相符的收發紀錄。先開始監聽，再讓廠商軟體或網頁連接裝置。確認能顯示即時電量。只有 BatteryHub 執行時，監聽不會主動發出查詢。",
      "No matching traffic this time. Start listening before connecting in the vendor app or website. Check that it shows live readings. Listening alone sends no queries.")
    case "requestsOnly": return nextStep("checkReports")
    case "inputOnly": return local("仅收到上报。设备可能主动推送，请让 AI 比较不同状态下的报告。","僅收到回報。裝置可能主動推送，請讓 AI 比較不同狀態的報告。","Only incoming reports. The device may push data. Compare reports under different conditions.")
    case "unpaired": return local("收发记录没有按时序配对。请核对接口，并从厂商软件连接设备前开始监听。","收發紀錄未依時序配對。請核對介面，並從廠商軟體連接裝置前開始監聽。","No timed request/reply pairs. Verify the interface and start listening before the vendor app connects.")
    case "paired": return local("已找到可能的请求与回复，还需要对照实际电量。","已找到可能的請求與回覆，還需要比對實際電量。","Possible pairs found. Check them against independent battery readings.")
  }
}

function TrafficCounts({ data }: { data?: Counts }) {
  return <dl className="grid grid-cols-3 gap-2 rounded-xl bg-surface-secondary p-4 text-center">
    {[local("发送", "傳送", "Sent"), local("接收", "接收", "Received"), local("可能的配对", "可能的配對", "Possible pairs")].map((title, i) =>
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
  const finished = !running && (usb.traces.length > baseline || !!usb.error)
  const result = usb.analysis
  const title = local("通信分析", "通訊分析", "Traffic analysis")
  const listen = local("开始监听", "開始監聽", "Start listening")
  const end = local("结束并分析", "結束並分析", "Stop and analyze")
  const seconds = Math.floor((usb.progress?.elapsedMs ?? 0) / 1000)
  const time = String(Math.floor(seconds / 60)).padStart(2, "0") + ":" + String(seconds % 60).padStart(2, "0")
  const ready = !busy && !running && usb.remaining > 0
  function start() {
    setBaseline(usb.traces.length)
    capture()
  }
  return (
    <div className="space-y-2 border-t border-separator pt-3">
      <div className="bh-bar">
        {!running && usb.remaining > 0 && <Button size="sm" isDisabled={!ready} onPress={() => {show(true);start()}}>
          {listen}
        </Button>}
        <Button size="sm" variant="secondary" onPress={() => {
          setBaseline(usb.traces.length ? usb.traces.length - 1 : 0)
          show(true)
        }}>
          <Usb size={15} />{title}{running && " · " + time}
        </Button>
        <span className="tabular-nums">{local("剩余次数", "剩餘次數", "Sessions left")} {usb.remaining} / 6</span>
        {running && <Button size="sm" variant="ghost" onPress={stop} isDisabled={starting}>{end}</Button>}
      </div>
      {!running && usb.error ? <p role="alert">{localizeMessage(usb.error)}</p> : !running && result?.latest ? <p role="status">#{result.latest.seq} · {captureHint(result.latest.status)}</p>
        : <p>{local("先开始监听，再在厂商软件或网页中连接设备、查看电量。", "先開始監聽，再於廠商軟體或網頁連接裝置、查看電量。", "Start listening before connecting in the vendor app or website and checking the battery.")}</p>}
      <Modal.Backdrop isOpen={open} onOpenChange={show}>
        <Modal.Container scroll="inside">
          <Modal.Dialog className="max-w-md">
            <Modal.CloseTrigger />
            <Modal.Header><Modal.Heading>{title}</Modal.Heading></Modal.Header>
            <Modal.Body className="gap-4 text-sm leading-6">
              {running ? (
                <>
                  <div role="status" className="flex items-center justify-between gap-2">
                    <span>{local("正在监听设备通信", "正在監聽裝置通訊", "Listening for device traffic")}</span>
                    <span className="tabular-nums">{time}</span>
                  </div>
                  <TrafficCounts data={usb.progress} />
                  <p className="text-muted">{local("保持接收器连接，在厂商软件中打开设备页。检测到重复通信后会自动结束，最长 60 秒。", "保持接收器連線，在廠商軟體中開啟裝置頁。偵測到重複通訊後會自動結束，最長 60 秒。", "Keep the receiver connected and open its page in the vendor app. Listening ends after repeated traffic or 60 seconds.")}</p>
                </>
              ) : finished && usb.error ? <p role="alert">{localizeMessage(usb.error)}</p>
                : finished && result ? (
                  <>
                    {result.latest && <>
                      <div className="font-medium">{local("本轮记录","本輪紀錄","Latest capture")} · #{result.latest.seq}</div>
                      <TrafficCounts data={result.latest} />
                      {result.latest.status !== "paired" && <p>{captureHint(result.latest.status)}</p>}
                    </>}
                    {(!result.latest || usb.traces.length > 1) && <>
                    <div className="font-medium">{local("全部记录", "全部紀錄", "All captures")} · {usb.traces.length}</div>
                    <TrafficCounts data={result} />
                    </>}
                    {(!result.latest || result.latest.status === "paired") && <p>{nextStep(result.next)}</p>}
                    {result.sequences?.map(({sequence:s,trace},i)=><p key={i} className="text-xs text-muted">
                      #{trace} · {local("序号候选", "序號候選", "Possible counter")} · OUT #{s.offset} → IN #{s.echo} {s.checksum?.type}
                    </p>)}
                    {result.groups.map((g, index) => <div key={index} className="border-t border-separator pt-2 text-xs leading-5 text-muted">
                      <strong className="font-medium text-foreground">{g.kind} · ID {g.reportId.toString(16).toUpperCase()} · ×{g.count}</strong>
                      {g.medianIntervalMs != null && <> · {g.medianIntervalMs} ms</>}
                      <FieldEvidence group={g} />
                    </div>)}
                  </>
                ) : (
                  <>
                    <p>{local("开始后，打开厂商软件的设备页，或保持页面打开等待自动更新。", "開始後，開啟廠商軟體的裝置頁，或保持頁面開啟等待自動更新。", "Once listening starts, open the device page in the vendor app or wait for automatic updates.")}</p>
                    <p className="text-muted">{local("仅监听已授权的接口，最长 60 秒。检测到重复通信后自动分析，不会向设备发送命令。", "僅監聽已授權的介面，最長 60 秒。偵測到重複通訊後自動分析，不會向裝置傳送指令。", "Listen on the authorized interface for up to 60 seconds. Repeated traffic is analyzed automatically. No commands are sent.")}</p>
                  </>
                )}
              {!running && usb.remaining > 0 && (
                <>
                <TextField value={label} onChange={setLabel} isDisabled={busy}>
                  <Label>{local("本轮实测值（可选）", "本輪實測值（選填）", "Observed values for this capture (optional)")}</Label>
                  <Input className="border border-separator shadow-none" maxLength={80}
                    placeholder={local("例如 78% 或 p1=78% p2=3/5 p1.charge=1", "例如 78% 或 p1=78% p2=3/5 p1.charge=1", "e.g. 78% or p1=78% p2=3/5 p1.charge=1")} />
                </TextField>
                <LabelHelp />
                </>
              )}
            </Modal.Body>
            <Modal.Footer className="flex-wrap">
              <Button slot="close" variant="tertiary">{running ? local("后台监听", "背景監聽", "Run in background") : local("关闭", "關閉", "Close")}</Button>
              {running ? <Button isDisabled={starting} onPress={stop}>{end}</Button> : <Button isDisabled={!ready} onPress={start}>{listen}</Button>}
            </Modal.Footer>
          </Modal.Dialog>
        </Modal.Container>
      </Modal.Backdrop>
      {!!usb.traces.length && (
        <details>
          <summary>{local("厂商通信记录", "廠商通訊紀錄", "Vendor traffic")} · {usb.traces.length}</summary>
          <div className="mt-2 max-h-72 space-y-2 overflow-auto">
            {usb.traces.slice().reverse().map((trace) => (
              <details key={trace.seq} className="rounded-lg bg-surface-secondary p-3">
                <summary className="text-foreground">
                  #{trace.seq}{trace.label && <> · <bdi>{trace.label}</bdi></>} · {trace.events.length
                    ? trace.events.length + local(" 条消息", " 則訊息", trace.events.length === 1 ? " message" : " messages")
                    : local("无匹配通信", "無符合的通訊", "No matching traffic")}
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
