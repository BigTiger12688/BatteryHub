import { useEffect, useId, useState } from "react"
import { Button, Card, Checkbox } from "@heroui/react"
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
        "未检测到 USBPcap。只有观察厂商软件如何查询电量时才需要它。普通读取无需安装驱动或管理员权限。",
        "未偵測到 USBPcap。只有觀察廠商軟體如何查詢電量時才需要它。一般讀取無需安裝驅動程式或系統管理員權限。",
        "USBPcap is missing. You only need it to observe battery queries from the vendor app. Regular reads require no extra drivers or administrator rights.",
      )}</p>
      <p id={warning}>{local(
        "BatteryHub 已内置安装包，无需安装 Wireshark。USBPcap 是第三方内核驱动，安装需管理员权限，可能要重启电脑。USBPcap 项目未声明支持 Windows 11。下一步需再次确认，可取消。安装后仍需单独授权。",
        "BatteryHub 已內附安裝程式，無需安裝 Wireshark。USBPcap 是第三方核心驅動程式，安裝需系統管理員權限，可能要重新啟動電腦。USBPcap 專案未聲明支援 Windows 11。下一步需再次確認，可取消。安裝後仍需另外授權。",
        "BatteryHub includes the installer. You don’t need Wireshark. USBPcap is a third-party kernel driver. Installation requires administrator rights and may require a restart. USBPcap does not list Windows 11 as supported. You can confirm or cancel at the next prompt. Capture still requires separate permission.",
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
    "无法访问 USBPcap。安装授权只对安装程序生效。要观察厂商通信，请从托盘菜单「退出 BatteryHub」，再右键单击 BatteryHub.exe，选择「以管理员身份运行」。普通监测无需管理员权限。",
    "無法存取 USBPcap。安裝授權只對安裝程式生效。要觀察廠商通訊，請從系統匣選單「結束 BatteryHub」，再於 BatteryHub.exe 上按右鍵，選擇「以系統管理員身分執行」。一般監測無需系統管理員權限。",
    "Cannot access USBPcap. Installation grants rights only to the installer. To observe vendor traffic, choose Exit BatteryHub from the tray menu. Right-click BatteryHub.exe and choose Run as administrator. Normal monitoring requires no administrator rights.",
  )
  return local(
    "当前设备不支持观察厂商通信，仍可读取已选报告。",
    "目前裝置不支援觀察廠商通訊，仍可讀取所選報告。",
    "Vendor traffic capture is unavailable for this device. You can still read the selected reports.",
  )
}

// Mounted only when the user opens the shortcut. This check never creates
// a device task, grants report access, or starts the installer.
export function UsbSetup({ id }: { id: string }) {
  const [status, setStatus] = useState<DriverStatus>()
  const [error, setError] = useState("")
  async function refresh() {
    setStatus(await action<DriverStatus>("usbpcapStatus"))
  }
  useEffect(() => {
    void refresh().catch((e) => setError(localizeMessage(e)))
  }, [])
  return (
    <Card id={id} className="bh-panel">
      {error ? <p role="alert">{error}</p> : status === "missing" ? (
        <UsbInstaller refresh={refresh} />
      ) : <p role="status">{status ? driverMessage(status) : local(
        "正在检查 USBPcap…", "正在檢查 USBPcap…", "Checking USBPcap…",
      )}</p>}
    </Card>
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
              "允许 AI 用 USBPcap 观察厂商软件的电量查询，最多 6 次，每次 2–10 秒。",
              "允許 AI 用 USBPcap 觀察廠商軟體的電量查詢，最多 6 次，每次 2–10 秒。",
              "Allow AI to use USBPcap to observe battery queries up to 6 times for 2–10 seconds each.",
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

export function UsbControls({ usb, busy, starting, capture }: {
  usb: UsbSession
  busy: boolean
  starting: boolean
  capture: () => void
}) {
  const running = starting || usb.running
  return (
    <div className="space-y-2 border-t border-separator pt-3">
      <div className="bh-bar">
        <Button size="sm" variant="secondary" isDisabled={busy || running || usb.remaining <= 0} onPress={capture}>
          <Usb size={15} />{local("抓取厂商通信", "擷取廠商通訊", "Capture vendor traffic")}
        </Button>
        <span className="tabular-nums">{local("剩余次数", "剩餘次數", "Sessions left")} {usb.remaining} / 6</span>
      </div>
      <div role="status">{running ? (
        <strong>{local(
          "正在抓取，请立即在厂商软件中刷新电量。", "正在擷取，請立即在廠商軟體中重新整理電量。",
          "Capturing now. Refresh the battery level in the vendor app.",
        )}</strong>
      ) : usb.remaining > 0 && <p>{local(
        "先打开厂商软件。点击抓取后，在 5 秒内切回厂商软件刷新电量。AI 也可主动抓取，提交查询前需观察到两次相同命令和对应回包。",
        "先開啟廠商軟體。點選擷取後，在 5 秒內切回廠商軟體重新整理電量。AI 也可主動擷取，提交查詢前需觀察到兩次相同命令及其回覆。",
        "Open the vendor app first. After clicking capture, refresh the battery level there within 5 seconds. AI can also start captures. It needs to see the same command twice, each time with a matching reply, before proposing a query.",
      )}</p>}</div>
      {!!usb.traces.length && (
        <details>
          <summary>{local("厂商通信记录", "廠商通訊紀錄", "Vendor traffic")} · {usb.traces.length}</summary>
          <div className="mt-2 max-h-72 space-y-2 overflow-auto">
            {usb.traces.slice().reverse().map((trace) => (
              <details key={trace.seq} className="rounded-lg bg-surface-secondary p-3">
                <summary className="text-foreground">
                  #{trace.seq}{trace.label && <> · <bdi>{trace.label}</bdi></>} · {trace.events.length
                    ? trace.events.length + local(" 条消息", " 則訊息", trace.events.length === 1 ? " message" : " messages")
                    : local(
                        "没有匹配的报告，请在厂商软件中刷新电量再试。",
                        "沒有符合的報告，請在廠商軟體中重新整理電量後再試。",
                        "No matching reports. Try refreshing the battery level in the vendor app during capture.",
                      )}
                </summary>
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
