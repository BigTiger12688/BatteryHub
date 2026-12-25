import { useLayoutEffect, useState, useRef, useEffect, useMemo } from "react"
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
type Packet = {
  ms: number; interface: number; kind: string; incoming: boolean
  hex: string; reportId: number; byteLength: number; setup: string | null
}
type Progress = { session: string; progress: { elapsed: number; packets: Packet[] } }
const hex = (v: number) => v.toString(16).padStart(2, "0").toUpperCase()
const wireSize = (e: Channel) => e.length - Number(e.id === 0)
function channel(e: Channel) {
  return [e.interface === 255 ? "HID" : "IF " + e.interface, e.kind, e.id ? "ID " + hex(e.id) : "ID —", wireSize(e) + " B"].join(" · ")
}
function packetInfo(p: Packet) {
  return [p.ms + " ms", p.interface === 255 ? "HID" : "IF " + p.interface].join(" · ")
}
const direction = (p: Packet) => (p.incoming ? "USB → PC" : "PC → USB")
function reportInfo(p: Packet) {
  return [p.kind, p.reportId ? "ID " + hex(p.reportId) : "ID —", p.byteLength + " B"].join(" · ")
}
function copyPacket(p: Packet) {
  const header = [packetInfo(p), direction(p), reportInfo(p)].join(" · ")
  return [header, ...(p.setup ? ["SETUP PC → USB · 8 B    " + p.setup] : []), p.hex].join("\n")
}
function replayIndex(channels: Channel[], p: Packet) {
  if (p.incoming) return -1
  return channels.findIndex((c) => c.interface === p.interface && c.kind === p.kind &&
    c.id === p.reportId && wireSize(c) === p.byteLength)
}
function parse(text: string) {
  const groups = text.trim().split(/\s+/)
  if (groups.some((s) => !s || s.length % 2 || /[^0-9a-f]/i.test(s))) return []
  return groups.join("").match(/../g)!.map((v) => Number.parseInt(v, 16))
}
function timer(seconds: number) {
  return [Math.floor(seconds / 60), seconds % 60].map((n) => String(n).padStart(2, "0")).join(":")
}
type Target = { key: string; title: string }
export function CapturePage({ preference, demo, onLocked, active, retain }: {
  active: boolean
  retain: (dirty: boolean) => void
  preference: { product?: string }
  demo: boolean
  onLocked?: (key: string) => void
}) {
  const [changed, setChanged] = useState(false)
  const [draft, setDraft] = useState(false)
  const [driver, setDriver] = useState("")
  const [check, again] = useState(0)
  const [targets, update] = useState<Target[]>([])
  const [key, choose] = useState("")
  const [busy, block] = useState(false)
  const [loading, load] = useState(false)
  const [error, tell] = useState("")
  const scanId = useRef(0)
  // Keep the requested identity even when the scan fails or the receiver
  // disappears. Repeated scans must not fall back to the first listed device.
  const intended = useRef<{ product?: string; key?: string }>({})
  async function scan(preferred?: string) {
    if (busy || demo) return
    if (preferred) intended.current = { product: preferred }
    const target = intended.current
    const scan = ++scanId.current
    load(true)
    tell("")
    try {
      const list = await action<Target[]>("deviceTargets")
      if (scan !== scanId.current) return
      update(list)
      // Never switch the send target to an unrelated device after a disconnect.
      const match = target.product
        ? list.find((x) => x.key.startsWith(target.product + "-"))
        : target.key
          ? list.find((x) => x.key === target.key)
          : list[0]
      if (match) intended.current = { key: match.key }
      choose(match?.key ?? "")
      if (!match && (target.product || target.key)) tell(t("未找到设备"))
    } catch (e) {
      if (scan === scanId.current) {
        // Never expose stale send channels after a failed discovery.
        update([])
        tell(localizeMessage(e))
      }
    } finally {
      if (scan === scanId.current) load(false)
    }
  }
  const device = targets.find((x) => x.key === key)
  useEffect(() => { onLocked?.(busy ? key : "") }, [busy, key, onLocked])
  useLayoutEffect(() => {
    retain(changed || busy || draft || !!preference.product)
  }, [changed, busy, draft, preference.product, retain])
  const applied = useRef<typeof preference | null>(null)
  useEffect(() => {
    if (demo || busy || applied.current === preference) return
    applied.current = preference
    // Returning to this same receiver must preserve the trace and input.
    if (!loading && preference.product && device?.key.startsWith(preference.product + "-")) return
    void scan(preference.product)
  }, [preference, demo, busy])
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
                  setChanged(true)
                  intended.current = { key: v }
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
      {device && !loading && <DeviceCapture active={active} retain={setDraft} key={key} device={device} ready={driver === "ready"} block={block} />}
    </div>
  )
}
function DeviceCapture({ device, block, ready, active, retain }: {
  device: Target
  ready: boolean
  block: (v: boolean) => void
  active: boolean
  retain: (dirty: boolean) => void
}) {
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
  const [visible, setVisible] = useState(!document.hidden)
  const showTrace = active && visible
  const dirty = !!(busy || sending || packets.length || text || seconds || selected)
  useLayoutEffect(() => { retain(dirty) }, [retain, dirty])
  useEffect(() => {
    const visibility = () => setVisible(!document.hidden)
    document.addEventListener("visibilitychange", visibility)
    return () => document.removeEventListener("visibilitychange", visibility)
  }, [])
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
  const scroll = useRef(0)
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
  useLayoutEffect(() => {
    const log = list.current
    if (showTrace && log) log.scrollTop = follow.current ? log.scrollHeight : scroll.current
  }, [packets, showTrace])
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
  const frame = useMemo(() => parse(text), [text])
  const size = current ? wireSize(current) : 0
  // This read-only example never participates in validation or sending.
  const exampleData = useMemo(() => "00 ".repeat(current ? current.length - 1 : 0).trimEnd(), [current])
  const wrongId = !!current?.id && frame.length > 0 && frame[0] !== current.id
  const valid = !!current && frame.length === size && !wrongId
  const matches = valid ? [] : channels.filter((c) =>
    c.id !== 0 && frame[0] === c.id && frame.length === wireSize(c))
  function reuse(p: Packet) {
    const index = replayIndex(channels, p)
    if (index === -1) return
    select(index)
    edit(p.hex)
    tell("")
  }
  async function send() {
    if (!valid || sending) return
    writing(true)
    tell("")
    try {
      const n = await action<number>("deviceSend", { key: device.key, send: { endpoint: current, frame } })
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
              void copy(packets.map(copyPacket).join("\n\n"))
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
            if (!showTrace || !el.clientHeight) return
            scroll.current = el.scrollTop
            follow.current = el.scrollHeight - el.scrollTop - el.clientHeight < 32
          }}
          dir="ltr"
          className="usb-trace space-y-2 select-text rounded-xl bg-surface-secondary p-2 overflow-y-auto"
        >
          {showTrace && packets.map((p, i) => (
            <li key={count - packets.length + i} data-flow={p.incoming ? "in" : "out"} className="usb-packet min-w-0">
              <div className="flex gap-2 items-center justify-between text-xs text-muted">
                <div className="flex flex-wrap items-center gap-x-2 gap-y-1">
                  <strong className="usb-direction">{direction(p)}</strong>
                  <span className="tabular-nums">
                    #{count - packets.length + i + 1} · {packetInfo(p)} · {reportInfo(p)}
                  </span>
                </div>
                {replayIndex(channels, p) >= 0 && (
                  <Button variant="ghost" size="sm" isIconOnly isDisabled={sending} aria-label={t("填入发送区")}
                    onPress={() => reuse(p)}>
                    <CornerDownLeft size={14} />
                  </Button>
                )}
              </div>
              {p.setup && <div className="usb-setup">SETUP PC → USB · 8 B　{p.setup}</div>}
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
            <Label>{t("发送数据")} · HEX · {current.id ? "ID + DATA" : "DATA"}</Label>
            <TextArea dir="ltr" className="font-mono text-sm" rows={3} placeholder={current.id ? hex(current.id) + " …" : "HEX"} />
          </TextField>
          <div className="usb-example" dir="ltr">
            <span dir="auto">{t("格式示例")} · {size} B</span>
            <code className="select-text" key={channel(current)}>
              {current.id !== 0 && <b>{hex(current.id)} </b>}{exampleData}
            </code>
          </div>
          {matches.length > 0 && (
            <div className="flex flex-wrap gap-1">
              {matches.map((c) => (
                <Button key={channel(c)} variant="secondary" size="sm" isDisabled={sending} onPress={() => select(channels.indexOf(c))}>
                  <CornerDownLeft size={14} />{channel(c)}
                </Button>
              ))}
            </div>
          )}
          <div className="usb-actions">
            <p className="text-xs leading-5 text-muted flex-1 basis-48">
              {t("输入完整报文，保留报告 ID 和所有零字节。未知命令可能改变设备设置。")}
            </p>
            <span dir="ltr" className="text-xs font-mono" aria-live="polite" data-invalid={!!text && !valid}>
              {text.trim() && !frame.length ? "HEX · 00–FF" : (
                <>
                  {wrongId && <span>ID {hex(frame[0])} ≠ {hex(current.id)} · </span>}
                  {frame.length} B{!valid && " / " + size + " B"}
                </>
              )}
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
