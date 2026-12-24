import { useState, useRef, useEffect } from "react"
import { Button, Card, TextArea, Label, TextField } from "@heroui/react"
import { Activity, RefreshCw, Copy, Send, Square, CornerDownLeft } from "lucide-react"
import { listen } from "@tauri-apps/api/event"
import { copy } from "./clipboard"
import { Feedback } from "./Feedback"
import { localizeMessage, t } from "./i18n"
import { action } from "./model"
import { UsbStatus } from "./UsbCapture"
import { RuleChoice } from "./RuleChoice"

type Channel = { interface: number; kind: string; id: number; length: number; release: number }
type Packet = { ms: number; interface: number; kind: string; incoming: boolean; hex: string }
type Progress = { session: string; progress: { elapsed: number; packets: Packet[] } }
const hex = (v: number) => v.toString(16).padStart(2, "0").toUpperCase()
function channel(e: Channel) {
  return [e.interface === 255 ? "HID" : "IF " + e.interface, e.kind, "ID " + hex(e.id), e.length + " B (ID + " + (e.length - 1) + " B)"].join(" · ")
}
function packetInfo(p: Packet) {
  return [p.ms + " ms", p.interface === 255 ? "HID" : "IF " + p.interface].join(" · ")
}
const direction = (p: Packet) => (p.incoming ? "USB → PC" : "PC → USB")
const header = (p: Packet) => [packetInfo(p), direction(p), p.kind].join(" · ")
function parse(text: string) {
  const s = text.trim().replace(/\s/g, "")
  if (!/^(?:[0-9a-f]{2})+$/i.test(s)) return []
  return s.match(/../g)!.map((v) => Number.parseInt(v, 16))
}
function timer(seconds: number) {
  return [Math.floor(seconds / 60), seconds % 60].map((n) => String(n).padStart(2, "0")).join(":")
}
type Target = { key: string; title: string }
export function CapturePage({ preference, demo }: { preference: { product?: string }; demo: boolean }) {
  const [driver, setDriver] = useState("")
  const [check, again] = useState(0)
  const [targets, update] = useState<Target[]>([])
  const [key, choose] = useState("")
  const [busy, block] = useState(false)
  const [loading, load] = useState(false)
  const [error, tell] = useState("")
  const scanId = useRef(0)
  async function scan(preferred?: string) {
    if (busy || demo) return
    const scan = ++scanId.current
    load(true)
    tell("")
    try {
      const list = await action<Target[]>("deviceTargets")
      if (scan !== scanId.current) return
      update(list)
      // Never switch the send target to an unrelated device after a disconnect.
      const match = preferred
        ? list.find((x) => x.key.startsWith(preferred + "-"))
        : key
          ? list.find((x) => x.key === key)
          : list[0]
      choose(match?.key ?? "")
      if (!match && (preferred || key)) tell(t("未找到设备"))
    } catch (e) {
      if (scan === scanId.current) tell(localizeMessage(e))
    } finally {
      if (scan === scanId.current) load(false)
    }
  }
  useEffect(() => {
    void scan(preference.product)
  }, [preference, demo])
  const device = targets.find((x) => x.key === key)
  return (
    <div className="bh-stack usb-page">
      {!demo && (
        <div hidden={driver === "ready"}>
          <Card className="bh-panel text-sm leading-6 text-muted">
            <UsbStatus key={check} onStatus={setDriver} />
          </Card>
        </div>
      )}
      <Card className="bh-panel">
        <div className="usb-source">
          <div className="min-w-0">
            {targets.length > 0 ? (
              <RuleChoice
                label={t("选择设备")}
                value={key}
                options={targets.map((x) => [x.key, x.title])}
                change={(v) => {
                  choose(v)
                  tell("")
                }}
                disabled={busy || loading}
              />
            ) : (
              <p className="text-sm text-muted">{loading ? t("正在读取设备…") : t("未找到设备")}</p>
            )}
          </div>
          <Button
            variant="secondary"
            isDisabled={busy || loading || demo}
            onPress={() => {
              again((n) => n + 1)
              void scan()
            }}
          >
            <RefreshCw size={15} className={loading ? "animate-spin" : ""} />
            {t("重新扫描")}
          </Button>
        </div>
        <Feedback message={error} />
      </Card>
      {device && !loading && <DeviceCapture key={key} device={device} ready={driver === "ready"} block={block} />}
    </div>
  )
}
function DeviceCapture({ device, block, ready }: { device: Target; ready: boolean; block: (v: boolean) => void }) {
  const [seconds, duration] = useState(0)
  const [busy, wait] = useState(false)
  const [sending, writing] = useState(false)
  const [packets, setPackets] = useState<Packet[]>([])
  const [channels, setChannels] = useState<Channel[]>([])
  const [selected, select] = useState(0)
  const [text, edit] = useState("")
  const [elapsed, clock] = useState(0)
  const [count, add] = useState(0)
  const [error, fail] = useState("")
  const [message, tell] = useState("")
  const token = useRef("")
  const stopping = useRef(false)
  async function stop() {
    stopping.current = true
    try {
      await action("deviceStop")
    } catch (e) {
      tell(localizeMessage(e))
    }
  }
  const list = useRef<HTMLOListElement>(null)
  const follow = useRef(true)
  const logSize = useRef("")
  useEffect(() => {
    const log = list.current
    if (!log) return
    const observer = new ResizeObserver(() => {
      if (!log.clientHeight) return
      logSize.current = [log.clientWidth, log.clientHeight].join("/")
      if (follow.current) log.scrollTop = log.scrollHeight
    })
    observer.observe(log)
    return () => observer.disconnect()
  }, [])
  useEffect(() => {
    if (follow.current && list.current) list.current.scrollTop = list.current.scrollHeight
  }, [packets])
  useEffect(() => {
    let alive = true
    select(0)
    setChannels([])
    fail("")
    tell("")
    void action<Channel[]>("deviceReports", { key: device.key })
      .then((v) => {
        if (alive) setChannels([...v].sort((a, b) => a.interface - b.interface ||
          Number(a.kind === "feature") - Number(b.kind === "feature") || a.id - b.id))
      })
      .catch((e) => {
        if (alive) tell(localizeMessage(e))
      })
    return () => {
      alive = false
      if (token.current) {
        token.current = ""
        void action("deviceStop").catch(() => {})
      }
    }
  }, [device.key])
  useEffect(() => {
    block(busy || sending)
  }, [busy, sending, block])
  const current = channels[selected]
  const payload = parse(text)
  const capacity = current ? current.length - 1 : 0
  const overflow = payload.length > capacity
  const valid = !!current && payload.length > 0 && !overflow
  const padding = Math.max(0, capacity - payload.length)
  async function send() {
    if (!valid || sending) return
    writing(true)
    tell("")
    try {
      const n = await action<number>("deviceSend", { key: device.key, send: { endpoint: current, payload } })
      tell(t("已发送") + " · " + n + " B")
    } catch (e) {
      tell(localizeMessage(e))
    } finally {
      writing(false)
    }
  }
  async function start() {
    if (token.current) return
    const session = crypto.randomUUID()
    token.current = session
    stopping.current = false
    wait(true)
    clock(0)
    add(0)
    setPackets([])
    fail("")
    follow.current = true
    let off: (() => void) | undefined
    try {
      off = await listen<Progress>("usb-detail", ({ payload: p }) => {
        if (token.current !== p.session) return
        if (stopping.current) void stop()
        clock(Math.floor(p.progress.elapsed / 1000))
        const next = p.progress.packets
        if (next.length) {
          setPackets((rows) => [...rows, ...next].slice(-1000))
          add((n) => n + next.length)
        }
      })
      if (token.current !== session || stopping.current) return
      const result = await action<Packet[]>("deviceCapture", { key: device.key, ms: seconds * 1000, session })
      setPackets(result)
      add((n) => Math.max(n, result.length))
    } catch (e) {
      fail(localizeMessage(e))
    } finally {
      off?.()
      token.current = ""
      wait(false)
    }
  }
  function reuse(p: Packet) {
    const [id, ...bytes] = parse(p.hex)
    const i = channels.findIndex(
      (c) => c.interface === p.interface && c.kind === p.kind && c.id === id && c.length === bytes.length + 1,
    )
    if (i !== -1) {
      select(i)
      edit(bytes.map(hex).join(" "))
    }
  }
  return (
    <>
      <Card className="bh-panel usb-monitor" hidden={!ready && !busy && !error && !packets.length}>
        <div className="usb-controls">
          <div className="min-w-32 flex-1">
            <RuleChoice
              label={t("抓包时长")}
              disabled={busy}
              value={String(seconds)}
              options={[0, 5, 15, 30].map((n) => [String(n), n === 0 ? t("手动停止") : n + " s"])}
              change={(v) => duration(Number(v))}
            />
          </div>
          <span dir="ltr" className="text-sm tabular-nums">
            {timer(seconds ? Math.max(0, seconds - elapsed) : elapsed)} · {count}
          </span>
          <Button
            isDisabled={!packets.length}
            variant="secondary"
            isIconOnly
            aria-label={t("复制") + " · " + packets.length}
            onPress={() =>
              void copy(packets.map((p) => header(p) + "\n" + p.hex).join("\n\n"))
                .then(() => tell(t("已复制")))
                .catch((e) => tell(localizeMessage(e)))
            }
          >
            <Copy size={15} />
          </Button>
          {busy ? (
            <Button onPress={() => void stop()}>
              <Square size={15} fill="currentColor" />
              {t("停止抓包")}
            </Button>
          ) : (
            <Button isDisabled={!ready} onPress={() => void start()}>
              <Activity size={17} />
              {t("开始抓包")}
            </Button>
          )}
        </div>
        {error && (
          <div role="alert" className="text-sm">
            {error}
          </div>
        )}
        <ol
          ref={list}
          onScroll={(e) => {
            const el = e.currentTarget
            if (logSize.current !== [el.clientWidth, el.clientHeight].join("/")) return
            follow.current = el.scrollHeight - el.scrollTop - el.clientHeight < 32
          }}
          dir="ltr"
          className="usb-trace space-y-2 select-text rounded-xl bg-surface-secondary p-2 overflow-y-auto"
        >
          {packets.map((p, i) => (
            <li key={count - packets.length + i} data-flow={p.incoming ? "in" : "out"} className="usb-packet min-w-0">
              <div className="flex gap-2 items-center justify-between text-xs text-muted">
                <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                  <strong className="usb-direction">{direction(p)}</strong>
                  <span className="tabular-nums">
                    #{count - packets.length + i + 1} · {packetInfo(p)} · {p.kind}
                  </span>
                </div>
                {!p.incoming && (
                  <Button variant="ghost" size="sm" isIconOnly aria-label={t("填入发送区")} onPress={() => reuse(p)}>
                    <CornerDownLeft size={14} />
                  </Button>
                )}
              </div>
              <code className="text-xs wrap-anywhere">{p.hex}</code>
            </li>
          ))}
        </ol>
        {count > 1000 && <small>{t("仅保留最近 1000 条报告。")}</small>}
      </Card>
      {current && (
        <Card className="bh-panel usb-sender">
          <RuleChoice
            label="HID"
            disabled={sending}
            options={channels.map((c, i) => [String(i), channel(c)])}
            value={String(selected)}
            change={(v) => {
              select(Number(v))
              tell("")
            }}
          />
          <TextField isDisabled={sending} value={text} onChange={edit} isInvalid={!!text && !valid}>
            <Label>{t("发送数据")} · HEX</Label>
            <TextArea dir="ltr" className="font-mono text-sm" rows={2} maxLength={1024} placeholder="AA 01 00 …" />
          </TextField>
          {(valid || !text.trim()) && (
            <div className="usb-frame" dir="ltr">
              <span className="usb-frame-label">PC → USB · {current.length} B</span>
              <code className="select-text">
                <b>{hex(current.id)}</b>
                {payload.length > 0 && " " + payload.map(hex).join(" ")}
                {padding > 0 && <span>{" " + "00 ".repeat(padding).trimEnd()}</span>}
              </code>
            </div>
          )}
          <div className="usb-actions">
            <p className="text-xs leading-5 text-muted flex-1 basis-48">
              {t("仅输入数据，自动添加报告 ID 并补零。未知命令可能改变设备设置。")}
            </p>
            <span dir="ltr" className="text-xs font-mono" data-overflow={overflow}>
              {overflow ? payload.length + " B > " + capacity + " B" : payload.length + "/" + capacity + " B"}
            </span>
            <Button variant="secondary" isDisabled={!valid || sending} onPress={() => void send()}>
              <Send size={15} />
              {t("发送")}
            </Button>
          </div>
        </Card>
      )}
      <Feedback message={message} />
    </>
  )
}
