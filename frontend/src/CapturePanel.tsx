import { useEffect, useState } from "react"
import { Button, Card, Checkbox, CheckboxGroup, Input, Label, ListBox, Modal, Select, TextField } from "@heroui/react"
import { ScanLine, ShieldCheck } from "lucide-react"
import { t } from "./i18n"
import { hasQuery } from "./ReportPlan"
import { local, type Profile, type Report } from "./multiProfile"
import { FieldEvidence, LabelHelp, type ReportEvidence, UsbConsent, UsbControls, type UsbSession, type UsbCapability } from "./UsbCapture"

export type LiveReports = {
  recipient: "client"
  reports: number[]
  canCapture: boolean
  remaining: number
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
const selectTitle = () => local("选择报告", "選擇報告", "Select reports")
export const tokenChanged = () => local(
  "任务码已更新。使用本机 AI 客户端时，请重新复制提示词。",
  "工作碼已更新。使用本機 AI 用戶端時，請重新複製提示詞。",
  "The task code changed. Copy the prompt again for your local AI client.",
)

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

export function Consent({ device, localOnly, handoff, close, grant, refresh }: {
  device: Device
  localOnly?: boolean
  handoff?: boolean
  close: () => void
  refresh: () => Promise<void>
  grant: (ids: number[], usb: boolean) => void
}) {
  const reports = device.reportOptions ?? []
  const interfaces = [...new Set(reports.map(collection))]
  const preferred = device.profile && collection(device.profile.source)
  // Prefer a collection that can carry requests as well as replies. This
  // suggests an authorization scope, not a battery field or query command.
  const duplex = reports.find(r => r.outputIds?.length && r.type === "input")
    ?? reports.find(r => r.featureIds?.length || r.outputIds?.length)
  const initial = preferred && interfaces.includes(preferred) ? preferred
    : (handoff || localOnly) && duplex ? collection(duplex) : interfaces[0]
  const choices = (id: string) => reports.flatMap((r, i) => collection(r) === id ? [String(i)] : [])
  const [selected, setSelected] = useState(initial)
  const [ids, setIds] = useState(() => choices(initial).slice(0, 8))
  const [observe, setObserve] = useState(false)
  const ready = device.usb?.available === true && device.usb.reason === "ready"
  const usb = (localOnly || handoff || observe) && ready
  const requiresUsb = localOnly || handoff || (device.canSample === false && !hasQuery(device.profile))
  useEffect(() => {
    if (!ready) setObserve(false)
  }, [ready])
  const options = choices(selected)
  return (
    <Modal.Backdrop isOpen onOpenChange={(open) => { if (!open) close() }}>
      <Modal.Container>
        <Modal.Dialog className="sm:max-w-[540px]">
          <Modal.Header>
            <Modal.Heading>{handoff ? local("授权本机 AI 客户端","授權本機 AI 用戶端","Allow local AI client") : selectTitle()}</Modal.Heading>
          </Modal.Header>
          <Modal.Body className="min-w-0 space-y-3 overflow-y-auto text-sm leading-6 [overflow-wrap:anywhere]">
            <div className="space-y-1">
              <strong><bdi>{device.name}</bdi></strong> · <code>{hex(device.vid)}:{hex(device.pid)}</code>
              <div className="text-xs text-muted">{localOnly ? "USBPcap" : t("我的 AI 客户端")}</div>
            </div>
            <p>{localOnly ? local(
              "仅在本机内存中记录所选接口的请求和回复，可能包含设备标识。监听不会发送命令，另行授权前 AI 客户端无法读取记录。",
              "只在本機記憶體記錄所選介面的請求與回覆，可能包含裝置識別碼。監聽不會傳送命令，另行授權前 AI 用戶端無法讀取紀錄。",
              "Requests and replies may include device identifiers. Listening sends no commands. Records stay in memory and are unavailable to AI clients until you grant access.",
            ) : local(
              "完整报告可能包含设备标识。本机 AI 客户端可以读取报告和标注，也可能转发给模型服务商。",
              "完整報告可能包含裝置識別碼。本機 AI 用戶端可以讀取報告和標註，也可能轉傳給模型服務商。",
              "Full reports can include device identifiers. Your local AI client can read reports and labels and may forward them to its model provider.",
            )}</p>
            <details open={!handoff || !ids.length} className="space-y-3">
              <summary className="cursor-pointer">{local("授权范围","授權範圍","Scope")} · <bdi>{selected}</bdi> · {ids.length} {local("份报告","份報告","reports")}</summary>
            {interfaces.length > 1 ? (
              <Select value={selected} onChange={(key) => {
                if (typeof key !== "string" || key === selected) return
                setObserve(false)
                setSelected(key)
                setIds(choices(key).slice(0, 8))
              }}>
                <Label>{local("设备接口", "裝置介面", "Device interface")}</Label>
                <Select.Trigger className="border border-separator shadow-none">
                  <Select.Value /><Select.Indicator />
                </Select.Trigger>
                <Select.Popover><ListBox>
                  {interfaces.map((key) => (
                    <ListBox.Item key={key} id={key} textValue={key}>{key}<ListBox.ItemIndicator /></ListBox.Item>
                  ))}
                </ListBox></Select.Popover>
              </Select>
            ) : <span className="text-xs text-muted">Usage Page / Usage · {selected}</span>}
            <CheckboxGroup value={ids} onChange={setIds}>
              <Label>{local("同一接口最多 8 份", "同一介面最多 8 份", "Up to 8 reports on one interface")} · {ids.length} / {options.length}</Label>
              <div className="grid max-h-44 gap-2 overflow-auto p-1 sm:grid-cols-2">
                {options.map((id) => (
                  <Checkbox key={id} value={id} isDisabled={ids.length >= 8 && !ids.includes(id)}>
                    <Checkbox.Content>
                      <Checkbox.Control><Checkbox.Indicator /></Checkbox.Control>
                      <span className="text-xs tabular-nums">{reportName(reports[Number(id)])}</span>
                    </Checkbox.Content>
                  </Checkbox>
                ))}
              </div>
            </CheckboxGroup>
            </details>
            {!localOnly && !handoff && requiresUsb && <p role="status" className="font-medium">{local(
              "此接口不能直接采样。需要勾选下方的厂商通信，才能采集查询和回复。",
              "此介面不能直接取樣。請勾選下方的廠商通訊，才能擷取查詢和回覆。",
              "Direct sampling is unavailable. Enable vendor traffic below to capture requests and replies."
            )}</p>}
            {device.usb && !((localOnly || handoff) && ready) && <UsbConsent capability={device.usb} selected={usb} change={setObserve} refresh={refresh} />}
            {handoff && ready && <p>{local(
              "允许客户端用 USBPcap 监听此接口的厂商命令和所选回包，最多 6 次，每次最多 60 秒。可能包含设备标识。监听不会发送命令。",
              "允許用戶端用 USBPcap 監聽此介面的廠商命令與選定回覆，最多 6 次，每次最多 60 秒。可能包含裝置識別碼。監聽不會傳送命令。",
              "Allow the client to observe vendor commands and selected replies on this interface via USBPcap up to six times for 60 seconds each. Records may contain device IDs. Listening sends no commands."
            )}</p>}
            <p className="text-xs leading-5 text-muted">{localOnly ? local(
              "每次最多监听 60 秒。暂停、结束、清除或任务到期后删除记录。",
              "每次最多監聽 60 秒。暫停、結束、清除或工作到期後刪除紀錄。",
              "Listen for up to 60 seconds. Records are cleared on pause, completion, removal or expiry."
            ) : local(
              "允许 AI 主动抓取完整报告，普通采样最多 24 组。任务开始 30 分钟后、暂停、结束或撤销时失效。厂商查询仍须逐次确认。",
              "允許 AI 主動擷取完整報告，一般取樣最多 24 組。工作開始 30 分鐘後、暫停、結束或撤銷時失效。廠商查詢仍須逐次確認。",
              "AI can capture up to 24 sets of full reports. Access expires 30 minutes after task creation or sooner if paused, ended or revoked. Each vendor query needs separate approval.",
            )}</p>
          </Modal.Body>
          <Modal.Footer className="flex-wrap">
            <Button autoFocus variant="tertiary" onPress={close}>{t("取消")}</Button>
            <Button className="h-auto max-w-full whitespace-normal py-2 text-center" isDisabled={!ids.length || ids.length > 8 || (requiresUsb && !usb)} onPress={() => grant(options.filter((id) => ids.includes(id)).map(Number), usb)}>
              {handoff ? t("授权并复制提示词") : localOnly ? local("同意并开始监听","同意並開始監聽","Allow and start listening") : local("授权本次任务", "授權本次工作", "Allow for this task")}
            </Button>
          </Modal.Footer>
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  )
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

export function CapturePanel({ device, busy, revoking, queryOnly, label, setLabel, grant, revoke, refresh, capture, usbStarting, captureUsb, stopUsb, test }: {
  device: Device
  busy: boolean
  revoking: boolean
  queryOnly: boolean
  label: string
  setLabel: (text: string) => void
  grant: (reports: number[], usb: boolean) => void
  revoke: () => void
  refresh: () => Promise<void>
  capture: () => void
  usbStarting: boolean
  captureUsb: () => void
  stopUsb: () => void
  test: () => void
}) {
  const { reportOptions: options = [], live } = device
  const [review, setReview] = useState(false)
  const query = sharesQuery(device)
  if (!live && !options.length) return null
  return (
    <Card className="bh-panel">
      <div className="bh-bar">
        <ShieldCheck size={17} aria-hidden />
        <div className="mr-auto">
          <strong>{heading()}</strong>{" · "}
          {live ? t("我的 AI 客户端") : queryOnly ? local("厂商通信","廠商通訊","Vendor traffic") : local("可选", "選用", "Optional")}
        </div>
        {live ? (
          <Button size="sm" variant="outline" isDisabled={revoking} onPress={revoke}>
            {local("撤销授权", "撤銷授權", "Revoke access")}
          </Button>
        ) : (
          <Button size="sm" variant="secondary" isDisabled={busy}
            onPress={() => setReview(true)}>
            {selectTitle()}
          </Button>
        )}
      </div>
      {!live ? (
        <p>{queryOnly ? local(
          "仅授权完整报告无法触发设备回复。需由独立的厂商软件发起查询，监听不会替它发送命令。",
          "僅授權完整報告無法觸發裝置回覆。需由獨立的廠商軟體發起查詢，監聽不會替它傳送指令。",
          "A report grant cannot trigger a reply. The vendor app must issue its own queries while BatteryHub listens."
        ) : local(
          "默认只分享候选读数。AI 无法判断电量或充电状态时，可授权它读取所选报告的全部字节。",
          "預設只分享候選讀數。AI 無法判斷電量或充電狀態時，可授權它讀取所選報告的全部位元組。",
          "Only candidate readings are shared by default. If AI cannot identify battery levels or charging status, you can allow it to read the selected reports in full.",
        )}{!queryOnly && device.usb?.available && local(
          " 也可单独勾选观察厂商软件的电量查询。", " 也可另外勾選觀察廠商軟體的電量查詢。",
          " You can also opt in to observing battery queries from the vendor app.",
        )}{device.usb?.reason === "missing" && local(
          " 如需观察厂商软件的电量查询，可在「选择报告」中手动安装 USBPcap。",
          " 如需觀察廠商軟體的電量查詢，可在「選擇報告」中手動安裝 USBPcap。",
          " To observe vendor battery queries, open Select reports and install USBPcap manually.",
        )}</p>
      ) : (
        <>
          <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted">
            {options[live.reports[0]] && <code>{collection(options[live.reports[0]])}</code>}
            {live.reports.map((index) => options[index] && <span key={index}>{reportName(options[index])}</span>)}
            {(!queryOnly || !!query) && <strong role="status" className="ml-auto tabular-nums text-foreground">
              {local("剩余组数", "剩餘組數", "Captures left")} {live.remaining} / 24
            </strong>}
          </div>
          {live.remaining > 0 && (!queryOnly || !!query) && (
            <div className="flex flex-wrap items-end gap-2">
              <TextField className="min-w-44 flex-1" value={label} onChange={setLabel} isDisabled={busy}>
                <Label>{local("状态标注（可选）", "狀態標註（選填）", "State label (optional)")}</Label>
                <Input className="border border-separator shadow-none" maxLength={80} placeholder={local(
                  "例如 p1=3/5 p1.charge=1", "例如 p1=3/5 p1.charge=1", "e.g. p1=3/5 p1.charge=1",
                )} />
              </TextField>
              {live.remaining > 0 && !queryOnly && (
                <Button size="sm" variant="secondary" isDisabled={busy} onPress={capture}>
                  <ScanLine size={15} />{local("抓取一组", "擷取一組", "Capture reports")}
                </Button>
              )}
              {live.remaining > 0 && query && (
                <Button size="sm" variant="secondary" isDisabled={busy} onPress={test}>
                  {local("核对查询并试读", "核對查詢並試讀", "Review and test")}
                </Button>
              )}
            </div>
          )}
          <p>{live.remaining <= 0
            ? t("本次完整报告采样次数已用完。")
            : queryOnly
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
          {live.remaining > 0 && (!queryOnly || !!query) && <LabelHelp />}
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
          <p>{local(
            "撤销清除本机记录，已发送的数据无法收回。",
            "撤銷會清除本機紀錄，已傳送的資料無法收回。",
            "Revocation clears local captures. Data already shared cannot be recalled.",
          )}</p>
        </>
      )}
      {!live && review && <Consent device={device} refresh={refresh}
        close={() => setReview(false)} grant={(ids, usb) => {
          setReview(false)
          grant(ids, usb)
        }} />}
    </Card>
  )
}
