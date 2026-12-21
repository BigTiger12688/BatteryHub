import { Button, Card, Input, Label, TextField } from "@heroui/react"
import { ScanLine } from "lucide-react"
import { t } from "./i18n"
import { local, type Profile, type Report } from "./multiProfile"
import { FieldEvidence, LabelHelp, type ReportEvidence, UsbControls, type UsbSession, type UsbCapability } from "./UsbCapture"

export type LiveReports = {
  recipient: "client"
  reports: number[]
  canCapture: boolean
  canTestQueries: boolean
  historyCapacity: number
  usb?: UsbSession | null
  analysis?: (ReportEvidence & {report: number; source: "read" | "query"})[]
  captures: { seq: number; reports: number[]; hex: string[]; label: string; source: "read" | "query" }[]
}
type Device = {
  name: string
  vid: number
  pid: number
  canSample?: boolean
  reportOptions?: (Report & { outputIds?: number[]; featureIds?: number[] })[]
  profile: Profile | null
  live?: LiveReports | null
  usb?: UsbCapability
}

const hex = (n: number, width = 4) => n.toString(16).toUpperCase().padStart(width, "0")
const collection = (r: Report) => hex(r.usagePage) + ":" + hex(r.usage)
const reportName = (r: Report) => (r.type === "input" ? "Input" : "Feature") + " · ID " + hex(r.reportId, 2) + " · " + r.length + " B"
const heading = () => local("完整报告", "完整報告", "Full reports")
export function sharesQuery(device: Device) {
  const { live, profile, reportOptions = [] } = device
  if (!live || !profile) return false
  const source = profile.source
  const replies = [source, ...(source.reports ?? [])]
  return replies.some((r) => !!r.query) && live.reports.some((index) => {
    const option = reportOptions[index]
    return option && collection(option) === collection(source) &&
      replies.some((r) => r.type === option.type && r.reportId === option.reportId && r.length === option.length)
  })
}

export function queryDisclosure(label: string) {
  const notice = local("已授权的完整回包将提供给本机 AI 客户端。", "已授權的完整回覆將提供給本機 AI 用戶端。", "Your local AI client can access the selected replies.")
  return label ? notice + " · " + label : notice
}

function History({ live, options }: { live: LiveReports; options: Report[] }) {
  return (
    <details>
      <summary>{local("查看记录", "查看紀錄", "View captures")} · {live.captures.length}</summary>
      <div className="mt-2 max-h-72 space-y-2 overflow-auto">
        {live.captures.slice().reverse().map((item) => (
          <details key={item.seq} className="rounded-lg bg-surface-secondary p-3">
            <summary className="text-foreground">
              #{item.seq} · {item.source === "query"
                ? local("查询回包", "查詢回覆", "Query reply")
                : local("直接读取", "直接讀取", "Direct read")}
              {item.label && <> · <bdi>{item.label}</bdi></>}
            </summary>
            {item.reports.map((index, i) => (
              <div key={i} className="mt-2 select-text text-xs leading-5">
                <span>{options[index] ? reportName(options[index]) : "#" + index}</span>
                <code dir="ltr" className="block text-foreground">{item.hex[i]}</code>
              </div>
            ))}
          </details>
        ))}
      </div>
    </details>
  )
}

export function CapturePanel({ device, busy, queryOnly, label, setLabel, capture, usbStarting, captureUsb, stopUsb, test }: {
  device: Device
  busy: boolean
  queryOnly: boolean
  label: string
  setLabel: (text: string) => void
  capture: () => void
  usbStarting: boolean
  captureUsb: () => void
  stopUsb: () => void
  test: () => void
}) {
  const { reportOptions: options = [], live } = device
  const query = sharesQuery(device)
  if (!live) return null
  return (
    <Card className="bh-panel">
          <strong>{heading()} · {t("我的 AI 客户端")}</strong>
          <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted">
            {live.canTestQueries && <span>{local("支持自动试读","支援自動試讀","Automatic query tests available")}</span>}
            {options[live.reports[0]] && <code>{collection(options[live.reports[0]])}</code>}
            {live.reports.map((index) => options[index] && <span key={index}>{reportName(options[index])}</span>)}
            {(!queryOnly || !!query) && <strong role="status" className="ml-auto tabular-nums text-foreground">
              {local("近期采样","近期取樣","Recent samples")} · {live.captures.length}
            </strong>}
          </div>
          {(!queryOnly || !!query) && (
            <div className="flex flex-wrap items-end gap-2">
              <TextField className="min-w-44 flex-1" value={label} onChange={setLabel} isDisabled={busy}>
                <Label>{local("状态标注（可选）", "狀態標註（選填）", "State label (optional)")}</Label>
                <Input className="border border-separator shadow-none" maxLength={80} placeholder={local(
                  "例如 p1=3/5 p1.charge=1", "例如 p1=3/5 p1.charge=1", "e.g. p1=3/5 p1.charge=1",
                )} />
              </TextField>
              {!queryOnly && (
                <Button size="sm" variant="secondary" isDisabled={busy} onPress={capture}>
                  <ScanLine size={15} />{local("抓取一组", "擷取一組", "Capture reports")}
                </Button>
              )}
              {query && (
                <Button size="sm" variant="secondary" isDisabled={busy} onPress={test}>
                  {local("核对查询并试读", "核對查詢並試讀", "Review and test")}
                </Button>
              )}
            </div>
          )}
          <p>{queryOnly
              ? local(
                  "此接口无法直接读取。可先监听厂商软件的通信，分析回包。",
                  "此介面無法直接讀取。可先監聽廠商軟體的通訊，分析回覆。",
                  "Direct reads are unavailable. Observe the vendor app to analyze its traffic.",
                )
              : local(
                  "可让 AI 直接抓取。也可先抓一组，再改变一个状态并标注后重抓，让 AI 对比。",
                  "可讓 AI 直接擷取。也可先擷取一組，改變一個狀態並標註後再擷取，讓 AI 比對。",
                  "AI can capture reports directly. You can also capture a baseline, change one condition, label it and capture again.",
                )}</p>
          {(!queryOnly || !!query) && <LabelHelp />}
          {!!live.analysis?.length && <details>
            <summary className="cursor-pointer">{local("对比报告", "比對報告", "Compare reports")} · {live.analysis.length}</summary>
            <div className="mt-2 max-h-72 space-y-2 overflow-auto text-xs leading-5 text-muted">
              {live.analysis.map((g, i) => <div key={i} className="rounded-lg bg-surface-secondary p-3">
                <strong className="font-medium text-foreground">
                  {options[g.report] ? reportName(options[g.report]) : "#" + g.report}
                  {" · "}{g.source === "query" ? local("查询回包", "查詢回覆", "Query reply") : local("直接读取", "直接讀取", "Direct read")} · ×{g.count}
                </strong>
                <FieldEvidence group={g} />
              </div>)}
            </div>
          </details>}
          {!!live.captures.length && <History live={live} options={options} />}
          {live.usb && <UsbControls label={label} setLabel={setLabel} stop={stopUsb} usb={live.usb} busy={busy} starting={usbStarting} capture={captureUsb} />}
    </Card>
  )
}
