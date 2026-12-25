import { motion, MotionConfig } from "motion/react"
import { ContextMenu } from "./ContextMenu"
import { Feedback } from "./Feedback"
import "./styles.css"
import { lazy, memo, Suspense, useCallback, useEffect, useLayoutEffect, useRef, useState } from "react"
import { shareSnapshot } from "./snapshot"
import { Button, Toast, Tooltip } from "@heroui/react"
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
import { Overview } from "./Devices"

const CapturePage = lazy(() => import("./DeviceCapture").then(m => ({ default: memo(m.CapturePage) })))
const DeviceLibrary = lazy(() => import("./Library").then(m => ({ default: memo(m.DeviceLibrary) })))
const Details = lazy(() => import("./Details").then(m => ({ default: m.Details })))
const History = lazy(() => import("./History").then(m => ({ default: memo(m.History) })))
const DeviceRequest = lazy(() => import("./DeviceRequest").then(m => ({ default: m.DeviceRequest })))
const Onboarding = lazy(() => import("./Onboarding").then(m => ({ default: memo(m.Onboarding) })))
const Help = lazy(() => import("./Help").then(m => ({ default: memo(m.Help) })))
const Author = lazy(() => import("./Help").then(m => ({ default: memo(m.Author) })))
const SettingsPage = lazy(() => import("./Settings").then(m => ({ default: m.SettingsPage })))
const Analysis = lazy(() => import("./Analysis").then(m => ({ default: m.Analysis })))

const win = isTauri() ? getCurrentWindow() : undefined
const save = (patch: Partial<Settings>) => call("settings", { patch })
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
  const [startupReady, setStartupReady] = useState(false)
  const [study, analyze] = useState("")
  const [inspect, setInspect] = useState("")
  const [selected, select] = useState("")
  const [notice, tell] = useState("")
  const [busy, setBusy] = useState(false)
  const pane = useRef<HTMLDivElement>(null)
  const [request, setRequest] = useState<string>()
  const [usb, pickUsb] = useState<{ product?: string }>()
  const [lockedUsb, lockUsb] = useState("")
  const [captureDraft, retainCapture] = useState(false)
  useEffect(() => {
    if (page !== "capture" && !lockedUsb && !captureDraft) pickUsb(undefined)
  }, [page, lockedUsb, captureDraft])
  // Editors, open confirmations, filters and captures own transient state.
  // A click or completed refresh alone must not pin the renderer forever.
  const canRelease = !!snap && !snap.updates?.busy && !busy && !notice && !usb &&
    !inspect && !study && request === undefined && (page === "overview" || page === "history")
  useEffect(() => {
    if (!win || !canRelease) return
    let timer: number | undefined
    function visibility() {
      window.clearTimeout(timer)
      if (!document.hidden) return
      timer = window.setTimeout(() => {
        if (!document.hidden || pane.current?.scrollTop ||
          document.querySelector('[data-retain], [role="dialog"], [role="alertdialog"], [role="menu"], [role="listbox"]')) return
        void call("window_release", { page, selected })
      }, 30_000)
    }
    visibility()
    document.addEventListener("visibilitychange", visibility)
    return () => {
      window.clearTimeout(timer)
      document.removeEventListener("visibilitychange", visibility)
    }
  }, [canRelease, page, selected])
  const route = useCallback((to: string) => {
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
  }, [])
  const help = useCallback(() => route("help"), [route])
  const library = useCallback(() => route("library"), [route])
  const history = useCallback((key: string) => { select(key); route("history") }, [route])
  const scope = useRef({ detailKey: "", page: "overview" as Page })
  const reload = useRef<() => void>(() => {})
  useLayoutEffect(() => {
    const detailKey = inspect || study
    if (scope.current.detailKey === detailKey && scope.current.page === page) return
    const refresh = scope.current.detailKey !== detailKey || page === "settings"
    if (page !== "settings") setStartupReady(false)
    scope.current = { detailKey, page }
    if (refresh) reload.current()
  }, [inspect, study, page])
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
    let timer: number | undefined
    async function update() {
      window.clearTimeout(timer)
      timer = undefined
      if (!first && document.hidden) return
      if (loading) {
        pending = true
        return
      }
      loading = true
      try {
        do {
          pending = false
          const request = scope.current
          const value = await call<Snapshot>("snapshot", request).catch(error => {
            if (request !== scope.current) return undefined
            throw error
          })
          if (stop) return
          if (!value || request !== scope.current) {
            pending = true
            continue
          }
          await prepare(value.locale)
          if (stop) return
          if (request !== scope.current) {
            pending = true
            continue
          }
          if (request.page === "settings") setStartupReady(true)
          if (first && value.history && !routed) show("history")
          first = false
          setSnap(old => shareSnapshot(old, value))
        } while (pending && !stop && (first || !document.hidden))
      } catch (e) {
        tell(String(e))
      } finally {
        loading = false
      }
    }
    reload.current = update
    function changed() {
      if (!document.hidden && timer === undefined) timer = window.setTimeout(update, 80)
    }
    function visibility() {
      document.documentElement.toggleAttribute("data-hidden", document.hidden)
      void update()
    }
    document.documentElement.toggleAttribute("data-hidden", document.hidden)
    const shortcut = (e: KeyboardEvent) => {
      if (e.key === "F5") {
        e.preventDefault()
        void action("refresh")
      }
    }
    window.addEventListener("keydown", shortcut)
    document.addEventListener("visibilitychange", visibility)
    const hooks = [
      listen("changed", changed),
      listen<string>("route", (e) => {
        routed = true
        route(e.payload)
      }, { target: "main" }),
      listen<string>("notice", (e) => tell(e.payload)),
    ]
    void Promise.all(hooks)
      .then(update)
      .then(async () => {
        if (stop) return
        const key = await call<string | null>("window_ready")
        if (key && !stop) select(key)
      })
      .catch((err) => tell(String(err)))
    const failed = (e: PromiseRejectionEvent) => tell(String(e.reason))
    window.addEventListener("unhandledrejection", failed)
    return () => {
      stop = true
      window.clearTimeout(timer)
      document.removeEventListener("visibilitychange", visibility)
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
  const refresh = useCallback(() => {
    setBusy(true)
    void action("refresh").finally(() => setTimeout(() => setBusy(false), 520))
  }, [])
  if (!snap)
    return (
      <div className="h-screen grid place-content-center text-muted gap-4">
        <Frame />
        {localizeMessage(notice) || t("正在读取设备…")}
        {notice && <Button onPress={() => location.reload()}>{t("重新加载")}</Button>}
      </div>
    )
  const studied = snap.devices.find(d => d.key === study)
  const chosen = snap.devices.find((d) => d.key === inspect)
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
          <Suspense fallback={null}>
            {usb && (
              <div className="usb-host" hidden={page !== "capture"}>
                <CapturePage preference={usb} demo={snap.demo} onLocked={lockUsb}
                  active={page === "capture"} retain={retainCapture} />
              </div>
            )}
          </Suspense>
          <Suspense fallback={<span role="status" className="text-muted">{t("正在读取设备…")}</span>}>
            <motion.div
              key={page + snap.locale}
              initial={{ opacity: 0, y: 5 }}
              animate={{ opacity: 1, y: 0 }}
              transition={{ duration: 0.16 }}
            >
              {page === "overview" && <Overview devices={snap.devices} polling={snap.polling} settings={snap.settings} inspect={setInspect} />}
              {page === "profiles" && (
                <>
                  <Onboarding demo={snap.demo} help={help} request={setRequest} />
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
              {page === "settings" && startupReady && <SettingsPage snap={snap} save={save} library={library} />}
            </motion.div>
          </Suspense>
        </div>
      </main>
      <Suspense fallback={null}>
        {studied && !chosen && request === undefined && (
          <Analysis key={studied.key} d={studied} close={() => analyze("")} record={snap.settings.record}
            subtitle={studied.via + " · " + t(studied.live ? "已连接" : studied.asleep ? "休眠" : "未连接")} />
        )}
      </Suspense>
      <ContextMenu analyze={analyze} snap={snap} refresh={refresh} busy={busy} route={route} inspect={setInspect}
        history={history} notify={tell} />
      <Suspense fallback={null}>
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
      </Suspense>
      {notice && <Feedback message={localizeMessage(notice)} />}
    </div>
  )
}

export function Shell() {
  return (
    <MotionConfig reducedMotion="user">
      <Toast.Provider placement="bottom" width="min(420px, calc(100vw - 40px))" maxVisibleToasts={2} />
      <App />
    </MotionConfig>
  )
}
