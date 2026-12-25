import { CapturePage } from "./DeviceCapture"
import { DeviceLibrary } from "./Library"
import { Analysis } from "./Analysis"
import { ContextMenu } from "./ContextMenu"
import { Feedback } from "./Feedback"
import "./styles.css"
import { useEffect, useLayoutEffect, useRef, useState } from "react"
import { createRoot } from "react-dom/client"
import { Button, Toast, Tooltip } from "@heroui/react"
import { MotionConfig, motion } from "motion/react"
import {
  Database,
  Usb,
  Moon,
  Sun,
  Lightbulb,
  ChartNoAxesCombined,
  LayoutGrid,
  Minus,
  Pin,
  PinOff,
  Plus,
  RefreshCw,
  Settings as Cog,
  Square,
  X,
  Cable,
  BookOpen,
  UserRound,
} from "lucide-react"
import { getCurrentWindow } from "@tauri-apps/api/window"
import { isTauri } from "@tauri-apps/api/core"
import { listen } from "@tauri-apps/api/event"
import { type Settings, type Snapshot, call, action } from "./model"
import { t, prepare, localizeMessage } from "./i18n"
import { Overview, Hover, Details } from "./Devices"
import { History } from "./History"
import { DeviceRequest } from "./DeviceRequest"
import { Onboarding } from "./Onboarding"
import { Help, Author } from "./Help"
import { SettingsPage } from "./Settings"
import { AlertWindow } from "./BatteryAlert"

// Suppress the browser menu in every WebView, including startup, tray and alerts.
document.addEventListener("contextmenu", (event) => event.preventDefault(), true)

const win = isTauri() ? getCurrentWindow() : undefined
const hover = win?.label === "hover" || location.hash === "#hover"
const batteryAlert = win?.label === "battery-alert" || location.hash === "#battery-alert"
document.body.classList.toggle("popup", hover || batteryAlert)
const pages = [
  ["overview", "设备总览", LayoutGrid],
  ["history", "电量历史", ChartNoAxesCombined],
  ["profiles", "自定义设备", Cable],
  ["capture", "USB 抓包", Usb],
  ["library", "设备库", Database],
  ["help", "使用帮助", BookOpen],
  ["author", "关于作者", UserRound],
  ["settings", "设置", Cog],
] as const
type Page = (typeof pages)[number][0]
function Frame() {
  return (
    <div className="window-controls" data-tauri-drag-region>
      <button aria-label={t("最小化")} title={t("最小化")} onClick={() => void win?.minimize()}>
        <Minus size={15} />
      </button>
      <button
        aria-label={t("最大化或还原")}
        title={t("最大化或还原")}
        onClick={() => void win?.toggleMaximize()}
      >
        <Square size={12} />
      </button>
      <button aria-label={t("最小化到托盘")} title={t("最小化到托盘")} onClick={() => void win?.close()}>
        <X size={16} />
      </button>
    </div>
  )
}
function Tool({
  label,
  press,
  children,
  active,
  disabled,
}: {
  label: string
  press: () => void
  children: React.ReactNode
  active?: boolean
  disabled?: boolean
}) {
  return (
    <Tooltip delay={400}>
      <Button
        className="icon-tool"
        aria-label={label}
        aria-pressed={active}
        isDisabled={disabled}
        variant={active ? "secondary" : "ghost"}
        isIconOnly
        onPress={press}
      >
        {children}
      </Button>
      <Tooltip.Content>{label}</Tooltip.Content>
    </Tooltip>
  )
}

function ThemeButton({ dark, save }: { dark: boolean; save: (p: Partial<Settings>) => Promise<void> }) {
  const label = dark ? t("切换浅色模式") : t("切换深色模式")
  return (
    <Tool label={label} press={() => void save({ dark: !dark })}>
      {dark ? <Sun size={18} /> : <Moon size={18} />}
    </Tool>
  )
}
function App() {
  const [snap, setSnap] = useState<Snapshot>()
  const [page, show] = useState<Page>("overview")
  const [study,analyze]=useState("")
  const [inspect, setInspect] = useState("")
  const [selected, select] = useState("")
  const [notice, tell] = useState("")
  const [busy, setBusy] = useState(false)
  const pane = useRef<HTMLDivElement>(null)
  const [request, setRequest] = useState<string>()
  const [usb,pickUsb]=useState<{product?:string}>()
  const [lockedUsb, lockUsb] = useState("")
  // Only a fresh read-only view can be rebuilt from the monitor snapshot.
  // Preserve the entire React tree after edits, filters, menu actions or USB work.
  const interacted = useRef(false)
  // Navigation unmounts the previous page. A fresh dashboard or history
  // can be released again if the user leaves it untouched.
  useEffect(() => { interacted.current = false }, [page])
  useEffect(() => {
    if (!win || hover) return
    function remember(e: Event) {
      if (e.target instanceof Element && e.target.closest(".window-controls")) return
      interacted.current = true
    }
    const events = ["input", "pointerdown", "click", "contextmenu", "keydown", "wheel"]
    events.forEach((event) => document.addEventListener(event, remember, true))
    return () => events.forEach((event) => document.removeEventListener(event, remember, true))
  }, [])
  const canRelease = !!snap && !snap.updates?.busy && !busy && !notice && !usb && !selected &&
    !inspect && !study && request === undefined && (page === "overview" || page === "history")
  useEffect(() => {
    if (!win || hover || !canRelease || interacted.current) return
    let timer: number | undefined
    function visibility() {
      window.clearTimeout(timer)
      if (!document.hidden || interacted.current) return
      timer = window.setTimeout(() => {
        if (document.hidden && !interacted.current) void call("window_release", { page })
      }, 30_000)
    }
    visibility()
    document.addEventListener("visibilitychange", visibility)
    return () => {
      window.clearTimeout(timer)
      document.removeEventListener("visibilitychange", visibility)
    }
  }, [canRelease, page])
  function route(to: string) {
    if (to === "capture") pickUsb(current => current ?? {})
    if (to === "support") {
      setRequest("")
      return
    }
    setRequest(undefined)
    const key = to.startsWith("device:") ? to.slice(7) : ""
    analyze("")
    setInspect(key)
    show(pages.find((p) => p[0] === to)?.[0] ?? "overview")
  }
  useEffect(() => {
    if (!win) {
      tell(t("请在 BatteryHub 桌面窗口中打开此页面。"))
      return
    }
    let stop = false,
      first = true,
      routed = false,
      loading = false,
      pending = false
    async function update() {
      if (!first && document.hidden) return
      if (loading) {
        pending = true
        return
      }
      loading = true
      try {
        do {
          pending = false
          const value = await call<Snapshot>("snapshot")
          if (stop) return
          await prepare(value.locale)
          if (first && value.history && !routed) show("history")
          first = false
          setSnap(value)
        } while (pending && !stop)
      } catch (e) {
        tell(String(e))
      } finally {
        loading = false
      }
    }
    const shortcut = (e: KeyboardEvent) => {
      if (e.key === "F5") {
        e.preventDefault()
        void action("refresh")
      }
    }
    window.addEventListener("keydown", shortcut)
    document.addEventListener("visibilitychange", update)
    const hooks = [
      listen("changed", update),
      listen<string>("route", (e) => {
        routed = true
        route(e.payload)
      }, { target: "main" }),
      listen<string>("notice", (e) => tell(e.payload)),
    ]
    void Promise.all(hooks)
      .then(update)
      .then(() => !hover && !stop ? call("window_ready") : undefined)
      .catch((err) => tell(String(err)))
    const failed = (e: PromiseRejectionEvent) => tell(String(e.reason))
    window.addEventListener("unhandledrejection", failed)
    return () => {
      stop = true
      document.removeEventListener("visibilitychange", update)
      window.removeEventListener("keydown", shortcut)
      hooks.forEach((p) => void p.then((un) => un()))
      window.removeEventListener("unhandledrejection", failed)
    }
  }, [])
  const [systemDark, setSystemDark] = useState(() => matchMedia("(prefers-color-scheme: dark)").matches)
  const dark = snap?.settings.dark ?? systemDark
  useLayoutEffect(() => {
    const media = matchMedia("(prefers-color-scheme: dark)")
    const sync = () => setSystemDark(media.matches)
    media.addEventListener("change", sync)
    sync()
    return () => media.removeEventListener("change", sync)
  }, [])
  useLayoutEffect(() => {
    const html = document.documentElement
    html.className = html.dataset.theme = html.style.colorScheme = dark ? "dark" : "light"
  }, [dark])
  useEffect(() => {
    if (notice && snap) {
      const timer = setTimeout(() => tell(""), 4800)
      return () => clearTimeout(timer)
    }
  }, [notice, !!snap])
  useEffect(() => {
    pane.current?.scrollTo(0, 0)
  }, [page])
  if (!snap)
    return hover ? null : (
      <div className="h-screen grid place-content-center text-muted gap-4">
        <Frame />
        {localizeMessage(notice) || t("正在读取设备…")}
        {notice && <Button onPress={() => location.reload()}>{t("重新加载")}</Button>}
      </div>
    )
  if (hover) return <Hover snap={snap} />
  const studied=snap.devices.find(d=>d.key===study)
  const chosen = snap.devices.find((d) => d.key === inspect)
  const save = (patch: Partial<Settings>) => call("settings", { patch })
  function refresh() {
    setBusy(true)
    void action("refresh").finally(() => setTimeout(() => setBusy(false), 520))
  }
  return (
    <div className="shell" data-page={page}>
      <aside className="sidebar" data-tauri-drag-region>
        <div className="brand" data-tauri-drag-region>
          <img className="mark" src="./batteryhub.svg" alt="" draggable={false} />
          <span>BatteryHub</span>
        </div>
        <nav>
          {pages.map(([id, label, Icon]) => (
            <button
              key={id}
              aria-label={t(label)}
              title={t(label)}
              aria-current={id === page ? "page" : undefined}
              onClick={() => route(id)}
            >
              {id === page && (
                <motion.span
                  layoutId={"active-" + snap.locale}
                  className="active"
                  transition={{ type: "spring", stiffness: 430, damping: 38 }}
                />
              )}
              <Icon size={18} strokeWidth={1.85} />
              <span className="nav-label">{t(label)}</span>
            </button>
          ))}
        </nav>
        <footer>
          <span>{snap.demo ? t("演示模式") : "v" + snap.version}</span>
          <ThemeButton dark={dark} save={save} />
        </footer>
      </aside>
      <div className="titlebar" data-tauri-drag-region>
        <Frame />
      </div>
      <main className="workspace" ref={pane}>
        <div className="content">
          <header className="heading">
            <h1>{t(pages.find((p) => p[0] === page)![1])}</h1>
            {page === "overview" && (
              <div className="tools">
                <Tool
                  label={snap.settings.pinned ? t("取消固定") : t("固定浮窗")}
                  press={() => void action("pin")}
                  active={snap.settings.pinned}
                >
                  {snap.settings.pinned ? <PinOff size={17} /> : <Pin size={17} />}
                </Tool>
                <Tool label={t("刷新")} press={refresh} disabled={snap.polling}>
                  <RefreshCw size={17} className={snap.polling || busy ? "animate-spin" : ""} />
                </Tool>
                <Button className="add-device" onPress={() => route("profiles")}>
                  <Plus size={17} strokeWidth={2.2} />
                  {t("添加设备")}
                </Button>
              </div>
            )}
          </header>
          {snap.error && <Feedback message={localizeMessage(snap.error)} />}
          {usb && <div className="usb-host" hidden={page!=="capture"}><CapturePage preference={usb} demo={snap.demo} onLocked={lockUsb}/></div>}
          <motion.div
            key={page + snap.locale}
            initial={{ opacity: 0, y: 5 }}
            animate={{ opacity: 1, y: 0 }}
            transition={{ duration: 0.16 }}
          >
            {page === "overview" && <Overview snap={snap} inspect={setInspect} />}
            {page === "profiles" && (
              <>
                <Onboarding demo={snap.demo} help={() => route("help")} request={setRequest} />
                <p role="note" className="mt-4 flex items-start gap-2 text-[13px] leading-6 text-muted">
                  <Lightbulb size={16} className="mt-1 shrink-0" aria-hidden />
                  <span className="min-w-0 wrap-anywhere">
                    {t("自定义设备较为复杂，需要抓取设备通讯数据，建议优先使用AI协助您完成")}
                  </span>
                </p>
              </>
            )}
            {page === "library" && <DeviceLibrary devices={snap.devices} demo={snap.demo} />}
            {page === "help" && <Help route={route} />}
            {page === "author" && <Author />}
            {page === "history" && <History devices={snap.devices} selected={selected} select={select} />}
            {page === "settings" && <SettingsPage snap={snap} save={save} library={() => route("library")} />}
          </motion.div>
        </div>
      </main>
      {studied && !chosen && request===undefined && <Analysis key={studied.key} d={studied} close={()=>analyze("")} record={snap.settings.record} subtitle={studied.via+" · "+t(studied.live ? "已连接" : studied.asleep?"休眠":"未连接")}/>}
      <ContextMenu analyze={analyze} snap={snap} refresh={refresh} busy={busy} route={route} inspect={setInspect}
        history={(key) => { select(key); route("history") }} notify={tell} />
      {request !== undefined && <DeviceRequest version={snap.version} preferred={request} close={() => setRequest(undefined)} />}
      {chosen && request === undefined && (
        <Details
          key={chosen.key}
          snap={snap}
          d={chosen}
          captureBusy={!!lockedUsb && !lockedUsb.startsWith(chosen.captureProduct + "-")}
          capture={()=>{route("capture");pickUsb({product:chosen.captureProduct})}}
          close={() => setInspect("")}
          history={() => {
            select(chosen.key)
            route("history")
          }}
        />
      )}
      {notice && <Feedback message={localizeMessage(notice)} />}
    </div>
  )
}
createRoot(document.getElementById("root")!).render(
  <MotionConfig reducedMotion="user">
    {!hover && !batteryAlert && <Toast.Provider placement="bottom" width="min(420px, calc(100vw - 40px))" maxVisibleToasts={2} />}
    {batteryAlert ? <AlertWindow /> : <App />}
  </MotionConfig>,
)
