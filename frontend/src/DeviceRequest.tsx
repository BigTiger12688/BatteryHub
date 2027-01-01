import { useEffect, useMemo, useState } from "react"
import { Button, Input, Modal } from "@heroui/react"
import { Check, Copy, ExternalLink, MessageSquarePlus, RefreshCw } from "lucide-react"
import { action } from "./model"
import { t, localizeMessage } from "./i18n"
import { Choice } from "./Settings"
import { DeviceTrial } from "./DeviceTrial"
import { copy } from "./clipboard"
import { deviceKinds, kindHint } from "./PartsPicker"

type Candidate = { model: string; connection: string; ids: string; info: string; suggested: boolean }

function requestChoices(items: Candidate[]) {
  const counts = new Map<string, number>()
  const seen = new Map<string, number>()
  const key = (d: Candidate) => d.connection + "/" + d.ids
  for (const d of items) counts.set(key(d), (counts.get(key(d)) ?? 0) + 1)
  return items.map(d => {
    const ambiguous = !!d.ids && (counts.get(key(d)) ?? 0) > 1
    const number = (seen.get(key(d)) ?? 0) + 1
    seen.set(key(d), number)
    const release = d.info.match(/^HID release: ([\dA-F]{4})$/m)?.[1]
    const parts = ambiguous
      ? ["#" + number, d.ids, release && "REV_" + release, d.model, d.connection]
      : [d.model, d.connection, d.ids]
    return { ambiguous, label: parts.filter(Boolean).join(" · ") }
  })
}

export function DeviceRequest({ version, preferred, close }: { version: string; preferred: string; close: () => void }) {
  const [trial, setTrial] = useState(false)
  const [rows, list] = useState<Candidate[]>([])
  const [selected, select] = useState("manual")
  const [model, edit] = useState("")
  const [connection, connect] = useState("Other")
  const [scan, refresh] = useState(0)
  const [loading, load] = useState(true)
  const [busy, work] = useState(false)
  const [copied, mark] = useState(false)
  const [error, warn] = useState("")
  const device = rows[Number(selected)]
  const choices = useMemo(() => requestChoices(rows), [rows])
  const choosing = selected === "pending"
  const [kind, setKind] = useState<string | null>(null)
  const category = kind ?? kindHint(model)
  // Descriptor usages describe a USB collection, not necessarily the product.
  // Never attach the receiver's identifiers to a direct Bluetooth request.
  const sameBus = !!device && connection !== "Other" &&
    (connection === "Bluetooth") === (device.connection === "Bluetooth")
  const info = sameBus && device && (device.ids || connection === "Bluetooth")
    ? device.info + "\nDevice type: " + category
    : ["BatteryHub " + version + " · Windows", "Type: " + category,
        connection === "Bluetooth" ? "Bluetooth: manual entry (Windows battery property not checked)" : "Manual entry · HID metadata unavailable"].join("\n")
  function choose(key: string, options: Candidate[]) {
    const item = options[Number(key)]
    select(key)
    setKind(null)
    edit(item?.model.slice(0, 64).replace(/[\uD800-\uDBFF]$/, "") ?? "")
    connect(item?.connection ?? "Other")
    warn("")
  }
  useEffect(() => {
    let closed = false
    load(true)
    warn("")
    action<Candidate[]>("requestDevices").then(items => {
      if (closed) return
      list(items)
      const index = preferred ? items.findIndex(item => item.ids === preferred && item.connection !== "Bluetooth") : items.findIndex(item => item.suggested)
      const ambiguous = index >= 0 && requestChoices(items)[index].ambiguous
      choose(ambiguous ? "pending" : index < 0 ? "manual" : String(index), items)
    }).catch(e => {
      if (closed) return
      list([])
      select("manual")
      warn(localizeMessage(e))
    })
      .finally(() => { if (!closed) load(false) })
    return () => { closed = true }
  }, [scan, preferred])
  useEffect(() => { mark(false) }, [model, connection, selected, info])
  async function run(type: "copy" | "requestDraft" | "requestList") {
    warn("")
    work(true)
    try {
      if (type === "copy") {
        await copy([model.trim(), connection, info].join("\n"))
        mark(true)
      } else if (type === "requestList") {
        await action(type)
      } else {
        await action(type, { model: model.trim(), connection, info })
      }
    } catch (e) {
      warn(localizeMessage(e))
    } finally {
      work(false)
    }
  }
  if (trial) return <DeviceTrial version={version} back={() => setTrial(false)} close={close} />
  return <Modal>
    <Modal.Backdrop isOpen onOpenChange={v => { if (!v) close() }}>
      <Modal.Container scroll="inside">
        <Modal.Dialog className="device-dialog request-dialog sm:max-w-[550px]">
          <Modal.CloseTrigger />
          <Modal.Header>
            <Modal.Heading className="flex items-center gap-3 pe-7">
              <MessageSquarePlus size={21} className="shrink-0" />{t("申请设备支持")}
            </Modal.Heading>
          </Modal.Header>
          <Modal.Body>
            <div className="grid min-w-0 grid-cols-1 gap-4">
              <div>
                <div className="mb-3 flex flex-wrap items-center justify-between gap-2">
                  <Button size="sm" variant="secondary" isDisabled={busy} onPress={() => setTrial(true)}>
                    {t("试用候选配置")}
                  </Button>
                  <Button size="sm" variant="ghost" isDisabled={busy} onPress={() => void run("requestList")}>
                    {t("查看已有申请")}
                  </Button>
                </div>
                <div className="mb-1 flex items-center justify-between">
                  <span className="text-sm font-medium">{t("选择设备")}</span>
                  <Button size="sm" variant="ghost" isDisabled={loading} onPress={() => refresh(scan + 1)}>
                    <RefreshCw size={14} className={loading ? "animate-spin" : ""}/>{t("重新扫描")}
                  </Button>
                </div>
                <Choice wide label={t("选择设备")} disabled={loading} value={choosing ? null : selected} set={key => choose(key,rows)}
                  options={[["manual",loading ? t("正在扫描设备…") : t("手动填写型号")],
                    ...choices.map((d, i): [string,string] => [String(i), d.label])]} />
              </div>
              <div className="grid grid-cols-[minmax(0,1fr)_minmax(130px,35%)] items-end gap-3">
                <div className="min-w-0">
                  <label className="mb-2 block text-sm font-medium" htmlFor="request-model">{t("品牌和型号")}</label>
                  <Input id="request-model" value={model} disabled={loading || choosing} maxLength={64} className="w-full"
                    placeholder={t("品牌和型号")} onChange={e => edit(e.target.value)} />
                </div>
                <div className="min-w-0">
                  <div className="mb-2 text-sm font-medium">{t("连接方式")}</div>
                  <Choice wide label={t("连接方式")} disabled={loading || choosing} value={connection} set={connect}
                    options={[["Other",t("其他")],["Bluetooth","Bluetooth"],["2.4 GHz","2.4 GHz"],["USB HID","USB HID"]]} />
                </div>
              </div>
              {!loading && !choosing && (
                <div>
                  <div className="mb-2 text-sm font-medium">{t("设备类型")}</div>
                  <Choice wide label={t("设备类型")} value={category} set={setKind}
                    options={deviceKinds().map(([key, name]) => [key, name])} />
                </div>
              )}
              {!loading && !choosing && <div className="rounded-xl bg-surface-secondary p-3">
                <pre dir="ltr" className="max-h-36 select-text overflow-auto whitespace-pre-wrap break-all font-mono text-xs leading-5">{info}</pre>
              </div>}
              <p className="text-sm leading-5 text-muted">{t("请移除名称中的个人信息。打开草稿会将以上内容传给 GitHub，提交后公开。")}</p>
              {error && <p role="alert" className="break-words text-sm">{error}</p>}
            </div>
          </Modal.Body>
          <Modal.Footer className="flex-wrap gap-2">
            <Button size="sm" variant="secondary" isDisabled={busy || loading || !model.trim()} onPress={() => void run("copy")}>
              {copied ? <Check size={15} /> : <Copy size={15} />}{copied ? t("已复制") : t("复制信息")}
            </Button>
            <Button size="sm" isDisabled={busy || loading || !model.trim()} onPress={() => void run("requestDraft")}>
              {t("打开 GitHub 草稿")}<ExternalLink size={14}/>
            </Button>
          </Modal.Footer>
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  </Modal>
}
