import { useEffect, useId, useState } from "react"
import { Button, Checkbox, Modal } from "@heroui/react"
import { ConfirmAction } from "./Feedback"
import { Usb } from "lucide-react"
import { action } from "./model"
import { localizeMessage } from "./i18n"
import { local } from "./multiProfile"

type DriverStatus = "missing" | "access" | "inactive" | "ready"
export type UsbCapability = { available: boolean; reason: DriverStatus | "unsupported" }
export type UsbSession = {
  remaining: number
  running: boolean
  traces: {
    seq: number
    localQuery?: "HEART_GET"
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
    "USBPcap 已就绪。可在 AI 的「完整报告 → 选择报告」中单独授权观察厂商通信。",
    "USBPcap 已就緒。可在 AI 的「完整報告 → 選擇報告」中另外授權觀察廠商通訊。",
    "USBPcap is ready. To allow vendor traffic capture, open Full reports → Select reports in your AI task.",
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
              "允许 AI 用 USBPcap 观察厂商软件的电量查询，最多 6 次，每次 2–30 秒。",
              "允許 AI 用 USBPcap 觀察廠商軟體的電量查詢，最多 6 次，每次 2–30 秒。",
              "Allow AI to use USBPcap to observe battery queries up to 6 times for 2–30 seconds each.",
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

export type UsbCaptureMode = "lark" | 15000 | 30000

export function UsbControls({ usb, busy, starting, capture, lark }: {
  usb: UsbSession
  busy: boolean
  starting: boolean
  lark: boolean
  capture: (mode: UsbCaptureMode) => void
}) {
  const running = starting || usb.running
  const disabled = busy || running || usb.remaining <= 0
  const queryTitle = local("查询并抓取", "查詢並擷取", "Query and capture")
  const passiveTitle = local("抓取厂商通信", "擷取廠商通訊", "Capture vendor traffic")
  return (
    <div className="space-y-2 border-t border-separator pt-3">
      <div className="bh-bar">
        {lark && (
          <ConfirmAction title={"LARK A2 · " + queryTitle} accept={queryTitle} disabled={disabled}
            description={local(
              "BatteryHub 将向此接收器发送两次只读电量查询（HEART_GET），间隔 3 秒。抓取持续 5 秒，占用 1 次。所选 AI 可查看请求和已授权的回包。",
              "BatteryHub 將向此接收器傳送兩次唯讀電量查詢（HEART_GET），間隔 3 秒。擷取持續 5 秒，占用 1 次。所選 AI 可檢視請求和已授權的回覆。",
              "BatteryHub will send two read-only battery queries (HEART_GET) three seconds apart. This uses one 5-second capture. Your selected AI can see requests and authorized replies.",
            )} onConfirm={() => capture("lark")}>
            <Button size="sm" isDisabled={disabled}><Usb size={15} />{queryTitle}</Button>
          </ConfirmAction>
        )}
        <Modal>
          <Button size="sm" variant="secondary" isDisabled={disabled}>
            {!lark && <Usb size={15} />}{passiveTitle}
          </Button>
          <Modal.Backdrop>
            <Modal.Container scroll="inside">
              <Modal.Dialog className="max-w-md">
                <Modal.CloseTrigger />
                <Modal.Header><Modal.Heading>{passiveTitle}</Modal.Heading></Modal.Header>
                <Modal.Body className="text-sm leading-6 text-muted">
                  <p>{local(
                    "保持接收器连接。开始后，打开厂商软件的设备页，或保持页面打开，等待自动上报。",
                    "保持接收器連線。開始後，開啟廠商軟體的裝置頁，或保持頁面開啟，等待自動回報。",
                    "Keep the receiver connected. Once capture starts, open the device page in the vendor app or leave it open for automatic updates.",
                  )}</p>
                  <p>{local(
                    "只监听，不发送命令。更新较慢时可选 30 秒。",
                    "只監聽，不傳送指令。更新較慢時可選 30 秒。",
                    "No commands will be sent. Choose 30 seconds for slower updates.",
                  )}</p>
                </Modal.Body>
                <Modal.Footer className="flex-wrap">
                  {([30000, 15000] as const).map((ms) => (
                    <Button key={ms} variant={ms === 15000 ? "primary" : "tertiary"} slot="close"
                      isDisabled={disabled} onPress={() => capture(ms)}>
                      {local("监听", "監聽", "Listen")} {ms / 1000} {local("秒", "秒", "s")}
                    </Button>
                  ))}
                </Modal.Footer>
              </Modal.Dialog>
            </Modal.Container>
          </Modal.Backdrop>
        </Modal>
        <span className="tabular-nums">{local("剩余次数", "剩餘次數", "Sessions left")} {usb.remaining} / 6</span>
      </div>
      <p role="status">{running
        ? local("正在抓取通信…", "正在擷取通訊…", "Capturing traffic…")
        : usb.remaining === 0
          ? local("本次授权的抓取次数已用完。", "本次授權的擷取次數已用完。", "No captures left for this grant.")
          : lark ? local(
            "LARK A2 需要先收到查询。选择「查询并抓取」即可读取，无需打开厂商软件。",
            "LARK A2 需要先收到查詢。選擇「查詢並擷取」即可讀取，無需開啟廠商軟體。",
            "LARK A2 requires a query. Use Query and capture without opening the vendor app.",
          ) : local(
            "可监听厂商软件自动查询电量，也可在抓取期间打开设备页。",
            "可監聽廠商軟體自動查詢電量，也可在擷取期間開啟裝置頁。",
            "Listen for automatic battery queries or open the device page during capture.",
          )}
      </p>
      {!!usb.traces.length && (
        <details>
          <summary>{local("厂商通信记录", "廠商通訊紀錄", "Vendor traffic")} · {usb.traces.length}</summary>
          <div className="mt-2 max-h-72 space-y-2 overflow-auto">
            {usb.traces.slice().reverse().map((trace) => (
              <details key={trace.seq} className="rounded-lg bg-surface-secondary p-3">
                <summary className="text-foreground">
                  #{trace.seq}{trace.localQuery && " · BatteryHub HEART_GET"}{trace.label && <> · <bdi>{trace.label}</bdi></>} · {trace.events.length
                    ? trace.events.length + local(" 条消息", " 則訊息", trace.events.length === 1 ? " message" : " messages")
                    : local("无匹配通信", "無符合的通訊", "No matching traffic")}
                </summary>
                {!trace.events.length && <p>{lark && !trace.localQuery
                  ? local("可直接使用「查询并抓取」。", "可直接使用「查詢並擷取」。", "Try Query and capture.")
                  : local("请检查设备连接和所选报告。", "請檢查裝置連線和所選報告。", "Check the device connection and selected reports.")}</p>}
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
