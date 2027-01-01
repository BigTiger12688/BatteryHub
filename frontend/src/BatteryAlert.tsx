import { useEffect, useLayoutEffect, useRef, useState } from "react"
import { Button, Card } from "@heroui/react"
import { effect } from "./interfaceMotion"
import { playParticles } from "./particleTransition"
import { listen } from "@tauri-apps/api/event"
import { BatteryLow, CircleAlert, CircleCheck, Clock3, Target, TriangleAlert, X } from "lucide-react"
import { call } from "./model"
import type { PaletteSettings } from "./palettes"
import { useAppTheme } from "./useAppTheme"
import { useAppMotion } from "./useMotion"
import type { MotionPreference } from "./motionPolicy"
import "./styles.css"
import "./battery-alert.css"

const badges = {
  low: BatteryLow,
  critical: CircleAlert,
  emergency: TriangleAlert,
  today: Clock3,
  full: CircleCheck,
  target: Target,
}

type CardData = {
  name: string
  title: string
  stage: keyof typeof badges
  percent: number | null
  reading?: string
  preview?: string
}
type AlertData = CardData & PaletteSettings & {
  motion?: MotionPreference
  id: number
  dismiss: string
  locale: string
}

function Gauge({ value }: { value: number }) {
  return (
    <span className="ba-gauge" data-three-digits={value >= 100}>
      <svg viewBox="0 0 56 56" aria-hidden>
        <circle cx="28" cy="28" r="25" />
        {value > 0 && (
          <circle cx="28" cy="28" r="25" pathLength="100" strokeDasharray={value + " 100"} />
        )}
      </svg>
      <span>{value}<small>%</small></span>
    </span>
  )
}

export function BatteryCard({ data, dismiss, open }: {
  data: CardData
  dismiss?: { label: string; close: () => void }
  open?: () => void
}) {
  const Badge = badges[data.stage]
  const approximate = data.percent === null && data.reading !== data.title
  const content = (
    <>
      <span className="ba-copy">
        <strong dir="auto">{data.name}</strong>
        <span className="ba-status">
          <Badge size={16} strokeWidth={1.9} aria-hidden />
          <span>{data.title}{approximate && data.reading ? " · " + data.reading : ""}</span>
        </span>
      </span>
      {data.percent !== null && <Gauge value={data.percent} />}
    </>
  )
  return (
    <Card className="ba-card" data-stage={data.stage}>
      <div className="ba-head">
        <img src="./batteryhub.svg" width={17} height={17} alt="" draggable={false} />
        <span>BatteryHub</span>
        {data.preview && <span className="ba-example">{data.preview}</span>}
        {dismiss ? (
          <Button variant="ghost" isIconOnly onPress={dismiss.close} aria-label={dismiss.label} className="ba-x">
            <X size={15} />
          </Button>
        ) : <span className="ba-x" aria-hidden><X size={15} /></span>}
      </div>
      {open ? (
        <Button variant="ghost" className="ba-body" onPress={open}>{content}</Button>
      ) : <div className="ba-body">{content}</div>}
    </Card>
  )
}

function signal(name: string, id = 0, height = 0) {
  return call<AlertData | null>("alert_event", { name, id, height })
}

function DesktopCard({ data }: { data: AlertData }) {
  useAppTheme(data)
  const container = useRef<HTMLDivElement>(null)
  const [visible, show] = useState(false)
  const mode = useAppMotion(data.motion, false, visible)
  const [paused, pause] = useState(false)
  const finished = useRef(false)
  const cancelExit = useRef<() => void>(undefined)
  useLayoutEffect(() => {
    // Alt+F4 is owned by the shared native exit handler. Its pending
    // acknowledgement must not race the timer or start a second effect.
    const closing = () => { finished.current = true }
    window.addEventListener("bh-window-exit", closing)
    return () => {
      window.removeEventListener("bh-window-exit", closing)
      cancelExit.current?.()
    }
  }, [])
  useLayoutEffect(() => {
    if (visible && mode === "full" && container.current) {
      effect(container.current.querySelector(".ba-gauge"), { scale: [".86", "1.04", "1"] }, .32)
      effect(container.current.querySelector(".ba-copy"), { opacity: [.64, 1], translate: ["0 3px", "0 0"] }, .18)
    }
  }, [visible])
  function finish(open = false) {
    if (finished.current) return
    finished.current = true
    const target = container.current
    let timeout: number | undefined
    let committed = false
    let stop: (() => void) | undefined
    const complete = () => {
      if (committed) return
      committed = true
      clearTimeout(timeout)
      stop?.()
      // Mask removal and native hide are separate operations. Do not let
      // the unmasked card flash back while waiting for the worker.
      if (target) target.hidden = true
      show(false)
      void signal(open ? "open" : "close", data.id)
    }
    if (!target || mode !== "full") return complete()
    target.dataset.localExit = "true"
    // A passive WebView can stop receiving animation frames when covered.
    // Never hold up the next alert if the renderer loses the last frame.
    timeout = window.setTimeout(complete, 550)
    cancelExit.current = () => {
      clearTimeout(timeout)
      stop?.()
    }
    try {
      stop = playParticles(target, "exit", {
        variant: "window", duration: .4, onComplete: complete,
      })
    } catch { complete() }
  }
  useLayoutEffect(() => {
    document.documentElement.lang = data.locale
    const height = Math.ceil(container.current!.getBoundingClientRect().height)
    void signal("show", data.id, height).then(() => show(true))
  }, [data])
  useEffect(() => {
    if (!visible || paused) return
    const timer = setTimeout(() => finish(), 6500)
    return () => clearTimeout(timer)
  }, [visible, paused])
  return (
    <div
      className="ba-desktop"
      role="status"
      data-visible={visible}
      ref={container}
      onMouseEnter={() => pause(true)}
      onMouseLeave={() => pause(false)}
    >
      <BatteryCard
        data={data}
        dismiss={{ label: data.dismiss, close: () => finish() }}
        open={() => finish(!data.preview)}
      />
    </div>
  )
}

// No polling, generic route handlers or desktop settings in this window.
export function AlertWindow() {
  const [alert, setAlert] = useState<AlertData>()
  useEffect(() => {
    const next = async () => {
      const item = await signal("read")
      if (item) setAlert(prev => prev?.id === item.id ? prev : item)
    }
    const subscribed = listen("next-alert", next)
    void subscribed.then(next)
    return () => void subscribed.then(stop => stop())
  }, [])
  return alert ? <DesktopCard key={alert.id} data={alert} /> : null
}
