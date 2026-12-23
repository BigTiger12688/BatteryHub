import { useState } from "react"
import { Button, Modal, Spinner } from "@heroui/react"
import { ChevronRight, Copy, RefreshCw, ScanLine, Usb } from "lucide-react"
import { copy } from "./clipboard"
import { Feedback } from "./Feedback"
import { localizeMessage, t } from "./i18n"
import { action, type Device } from "./model"
import { UsbSetup } from "./UsbCapture"

type Packet = { ms: number; interface: number; kind: string; incoming: boolean; hex: string }
function header(p: Packet) {
  return [
    p.ms + " ms",
    p.interface === 255 ? "HID" : "IF " + p.interface,
    p.incoming ? "USB → PC" : "PC → USB",
    p.kind,
  ].join(" · ")
}

export function DeviceCapture({ device }: { device: Device }) {
  const [open, show] = useState(false)
  const [seconds, duration] = useState(15)
  const [refreshing, refresh] = useState(false)
  const [busy, wait] = useState(false)
  const [packets, setPackets] = useState<Packet[]>()
  const [error, fail] = useState("")
  const [message, tell] = useState("")
  async function start() {
    wait(true)
    setPackets(undefined)
    fail("")
    tell("")
    try {
      setPackets(await action<Packet[]>("deviceCapture", { key: device.key, ms: seconds * 1000 }))
    } catch (e) {
      fail(localizeMessage(e))
    } finally {
      wait(false)
    }
  }
  async function copyAll() {
    try {
      await copy(packets!.map((p) => header(p) + "\n" + p.hex).join("\n\n"))
      tell(t("已复制"))
    } catch (e) {
      tell(localizeMessage(e))
    }
  }
  return (
    <>
      <Button className="w-full justify-start" variant="tertiary" onPress={() => show(true)}>
        <Usb size={16} />
        {t("USB 抓包")}
        <ChevronRight size={15} className="ms-auto" />
      </Button>
      {open && (
        <Modal.Backdrop
          isOpen
          isDismissable={!busy}
          onOpenChange={(v) => {
            if (!busy) show(v)
          }}
        >
          <Modal.Container scroll="inside">
            <Modal.Dialog className="sm:max-w-[560px]">
              <Modal.Header>
                <Modal.Heading>{t("USB 抓包")}</Modal.Heading>
                <p className="text-sm text-muted wrap-anywhere">{device.title} · USBPcap</p>
              </Modal.Header>
              <Modal.Body className="flex flex-col gap-3">
                <p className="text-sm text-muted">{t("仅读取此设备的厂商报告，不发送命令。")}</p>
                <div className="flex gap-2">
                  {[5, 15, 30].map((n) => (
                    <Button
                      key={n}
                      size="sm"
                      variant={n === seconds ? "primary" : "secondary"}
                      aria-pressed={n === seconds}
                      isDisabled={busy}
                      onPress={() => duration(n)}
                    >
                      {n} s
                    </Button>
                  ))}
                </div>
                {busy && (
                  <div className="flex flex-wrap gap-3 items-center py-4" role="status">
                    <Spinner size="sm" /> USBPcap · {seconds} s
                    <Button
                      size="sm"
                      variant="secondary"
                      isDisabled={refreshing}
                      onPress={() => {
                        refresh(true)
                        void action("refresh")
                          .catch((e) => tell(localizeMessage(e)))
                          .finally(() => setTimeout(() => refresh(false), 1500))
                      }}
                    >
                      <RefreshCw size={14} />
                      {t("刷新设备")}
                    </Button>
                  </div>
                )}
                {error && (
                  <div role="alert" className="text-sm">
                    {error}
                    <UsbSetup />
                  </div>
                )}
                {packets &&
                  (packets.length ? (
                    <ol dir="ltr" className="space-y-2 select-text">
                      {packets.map((p, i) => (
                        <li key={i} className="rounded-xl p-3 bg-surface-secondary min-w-0">
                          <div className="text-xs text-muted">
                            #{i + 1} · {header(p)}
                          </div>
                          <code className="text-xs wrap-anywhere">{p.hex}</code>
                        </li>
                      ))}
                    </ol>
                  ) : (
                    <p role="status">{t("未捕获到匹配的报告，请延长抓包时间或在抓包时刷新设备。")}</p>
                  ))}
                <Feedback message={message} />
              </Modal.Body>
              <Modal.Footer className="flex-wrap">
                {!!packets?.length && (
                  <Button variant="secondary" className="me-auto" onPress={() => void copyAll()}>
                    <Copy size={15} />
                    {t("复制")} · {packets.length}
                  </Button>
                )}
                <Button variant="ghost" isDisabled={busy} onPress={() => show(false)}>
                  {t("关闭")}
                </Button>
                <Button isDisabled={busy} onPress={() => void start()}>
                  <ScanLine size={15} />
                  {t("开始抓包")}
                </Button>
              </Modal.Footer>
            </Modal.Dialog>
          </Modal.Container>
        </Modal.Backdrop>
      )}
    </>
  )
}
