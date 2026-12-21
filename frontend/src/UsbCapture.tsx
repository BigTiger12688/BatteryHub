import { useId, useState } from "react"
import { Button, Checkbox } from "@heroui/react"
import { ExternalLink, Usb } from "lucide-react"
import { action } from "./model"
import { localizeMessage } from "./i18n"
import { local } from "./multiProfile"

export type UsbCapability = { available: boolean; reason: "missing" | "access" | "unsupported" | "ready" }
export type UsbSession = {
  remaining: number
  running: boolean
  traces: {
    seq: number
    label: string
    events: { ms: number; kind: "input" | "output" | "feature"; incoming: boolean; hex: string }[]
  }[]
}

export function UsbConsent({ capability, selected, change }: {
  capability: UsbCapability
  selected: boolean
  change: (enabled: boolean) => void
}) {
  const [error, setError] = useState("")
  const description = useId()
  const missing = capability.reason === "missing"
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
              "If the vendor app shows a battery level, AI can use USBPcap to observe its queries up to 6 times, for 2–10 seconds each.",
            )}</p>
            <p className={selected ? "text-foreground" : ""}>{local(
              "驱动可能接触此设备的其他通信，无法区分发送程序。仅向所选 AI 分享同一接口的厂商命令（Output / Set Feature）和勾选的回包，可能包含设备标识。不会自动重发命令。",
              "驅動程式可能接觸此裝置的其他通訊，無法區分傳送程式。僅向所選 AI 分享同一介面的廠商命令（Output / Set Feature）與勾選的回覆，可能包含裝置識別碼。不會自動重送命令。",
              "The driver may see other traffic on this device and cannot identify the sending app. Only vendor commands (Output / Set Feature) on this interface and the selected replies are shared with this AI. They may include device identifiers. Commands are never replayed automatically.",
            )}</p>
          </div>
        </>
      ) : missing ? (
        <>
          <p>{local(
            "如需观察厂商软件如何查询电量，可另装 USBPcap 驱动。安装后可能需要重启电脑和管理员权限。普通读取无需安装。",
            "如需觀察廠商軟體如何查詢電量，可另裝 USBPcap 驅動程式。安裝後可能需要重新啟動電腦和系統管理員權限。一般讀取無需安裝。",
            "To observe battery queries from the vendor app, install the optional USBPcap driver. You may need to restart Windows and grant administrator access. Regular reads work without it.",
          )}</p>
          <Button size="sm" variant="ghost" onPress={() => {
            setError("")
            void action("usbpcap").catch((e) => setError(localizeMessage(e)))
          }}>
            {local("USBPcap 官网", "USBPcap 官網", "USBPcap website")}<ExternalLink size={13} />
          </Button>
          {error && <p role="alert">{error}</p>}
        </>
      ) : <p>{capability.reason === "access" ? local(
        "无法访问 USBPcap。请检查驱动和管理员权限。仍可正常读取报告。",
        "無法存取 USBPcap。請檢查驅動程式與系統管理員權限。仍可正常讀取報告。",
        "Cannot access USBPcap. Check the driver and administrator permissions. Regular reads are still available.",
      ) : local(
        "当前设备不支持观察厂商通信，仍可读取已选报告。",
        "目前裝置不支援觀察廠商通訊，仍可讀取所選報告。",
        "Vendor traffic capture is unavailable for this device. You can still read the selected reports.",
      )}</p>}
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
