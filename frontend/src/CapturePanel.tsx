import { Button, Card, Input, Label, TextField } from "@heroui/react"
import { ScanLine } from "lucide-react"
import { t } from "./i18n"
import { type Profile, type Report } from "./multiProfile"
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
const heading = () => t("完整报告")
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
  const notice = t("已授权的完整回包将提供给本机 AI 客户端。")
  return label ? notice + " · " + label : notice
}

function History({ live, options }: { live: LiveReports; options: Report[] }) {
  return (
    <details>
      <summary>{t("查看记录")} · {live.captures.length}</summary>
      <div className="mt-2 max-h-72 space-y-2 overflow-auto">
        {live.captures.slice().reverse().map((item) => (
          <details key={item.seq} className="rounded-lg bg-surface-secondary p-3">
            <summary className="text-foreground">
              #{item.seq} · {item.source === "query"
                ? t("查询回包")
                : t("直接读取")}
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
            {live.canTestQueries && <span>{t("支持自动试读")}</span>}
            {options[live.reports[0]] && <code>{collection(options[live.reports[0]])}</code>}
            {live.reports.map((index) => options[index] && <span key={index}>{reportName(options[index])}</span>)}
            {(!queryOnly || !!query) && <strong role="status" className="ml-auto tabular-nums text-foreground">
              {t("近期采样")} · {live.captures.length}
            </strong>}
          </div>
          {(!queryOnly || !!query) && (
            <div className="flex flex-wrap items-end gap-2">
              <TextField className="min-w-44 flex-1" value={label} onChange={setLabel} isDisabled={busy}>
                <Label>{t("状态标注（可选）")}</Label>
                <Input className="border border-separator shadow-none" maxLength={80} placeholder={t("例如 p1=3/5 p1.charge=1")} />
              </TextField>
              {!queryOnly && (
                <Button size="sm" variant="secondary" isDisabled={busy} onPress={capture}>
                  <ScanLine size={15} />{t("抓取一组")}
                </Button>
              )}
              {query && (
                <Button size="sm" variant="secondary" isDisabled={busy} onPress={test}>
                  {t("核对查询并试读")}
                </Button>
              )}
            </div>
          )}
          <p>{queryOnly
              ? t("此接口无法直接读取。可先监听厂商软件的通信，分析回包。")
              : t("可让 AI 直接抓取。也可先抓一组，再改变一个状态并标注后重抓，让 AI 对比。")}</p>
          {(!queryOnly || !!query) && <LabelHelp />}
          {!!live.analysis?.length && <details>
            <summary className="cursor-pointer">{t("对比报告")} · {live.analysis.length}</summary>
            <div className="mt-2 max-h-72 space-y-2 overflow-auto text-xs leading-5 text-muted">
              {live.analysis.map((g, i) => <div key={i} className="rounded-lg bg-surface-secondary p-3">
                <strong className="font-medium text-foreground">
                  {options[g.report] ? reportName(options[g.report]) : "#" + g.report}
                  {" · "}{g.source === "query" ? t("查询回包") : t("直接读取")} · ×{g.count}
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
