import "./styles.css"
import { useEffect, useRef, useState } from "react"
import { createRoot } from "react-dom/client"
import { Button } from "@heroui/react"
import { MotionConfig, motion } from "motion/react"
import {
  AudioLines,
  CircleAlert,
  ChartNoAxesCombined,
  LayoutGrid,
  Minus,
  Pin,
  PinOff,
  Plus,
  Power,
  RefreshCw,
  Settings2,
  Square,
  X,
  Zap,
  SlidersHorizontal,
} from "lucide-react"
import { getCurrentWindow } from "@tauri-apps/api/window"
import { isTauri } from "@tauri-apps/api/core"
import { listen } from "@tauri-apps/api/event"
import { type Settings, type Snapshot, call, action } from "./model"
import { t, prepare } from "./i18n"
import { Overview, Hover, Details } from "./Devices"
import { History } from "./History"
import { Audio } from "./Audio"
import { Profiles } from "./Profiles"
import { SettingsPage } from "./Settings"

const win = isTauri() ? getCurrentWindow() : undefined
const hover = win?.label === "hover" || location.hash === "#hover"
document.body.classList.toggle("popup", hover)
const pages = [
  ["overview", "设备总览", LayoutGrid],
  ["history", "电量历史", ChartNoAxesCombined],
  ["audio", "音频控制", AudioLines],
  ["profiles", "自定义设备", SlidersHorizontal],
  ["settings", "设置", Settings2],
] as const
type Page = (typeof pages)[number][0]
const time = (stamp: number) =>
  stamp ? new Date(stamp * 1000).toLocaleTimeString([], { hour12: false }) : "—"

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
      <button aria-label={t("最小化到托盘")} title={t("最小化到托盘")} onClick={() => void win?.hide()}>
        <X size={16} />
      </button>
    </div>
  )
}
function App() {
  const [snap, setSnap] = useState<Snapshot>()
  const [page, show] = useState<Page>("overview")
  const [inspect, setInspect] = useState("")
  const [selected, select] = useState("")
  const [notice, tell] = useState("")
  const [busy, setBusy] = useState(false)
  const pane = useRef<HTMLDivElement>(null)
  function route(to: string) {
    const key = to.startsWith("device:") ? to.slice(7) : ""
    setInspect(key)
    show(pages.find((p) => p[0] === to)?.[0] ?? "overview")
  }
  useEffect(() => {
    if (!win) {
      tell("请在 BatteryHub 桌面窗口中打开此页面。")
      return
    }
    let stop = false,
      first = true,
      loading = false,
      pending = false
    async function update() {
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
          if (first && value.history) show("history")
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
    const hooks = [
      listen("changed", update),
      listen<string>("route", (e) => route(e.payload)),
      listen<string>("notice", (e) => tell(e.payload)),
    ]
    void Promise.all(hooks)
      .then(update)
      .catch((err) => tell(String(err)))
    const failed = (e: PromiseRejectionEvent) => tell(String(e.reason))
    window.addEventListener("unhandledrejection", failed)
    return () => {
      stop = true
      window.removeEventListener("keydown", shortcut)
      hooks.forEach((p) => void p.then((un) => un()))
      window.removeEventListener("unhandledrejection", failed)
    }
  }, [])
  useEffect(() => {
    const m = matchMedia("(prefers-color-scheme: dark)")
    function theme() {
      const dark = snap?.settings.dark ?? m.matches
      document.documentElement.className = dark ? "dark" : "light"
      document.documentElement.style.colorScheme = dark ? "dark" : "light"
    }
    theme()
    m.addEventListener("change", theme)
    return () => m.removeEventListener("change", theme)
  }, [snap?.settings.dark])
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
        {notice || t("正在读取设备…")}
        {notice && <Button onPress={() => location.reload()}>{t("重新加载")}</Button>}
      </div>
    )
  if (hover) return <Hover snap={snap} />
  const chosen = snap.devices.find((d) => d.key === inspect)
  const minimum = snap.devices.find((d) => d.live && !d.pref.hidden && d.percent === snap.minimum)
  const save = (patch: Partial<Settings>) => call("settings", { patch })
  function refresh() {
    setBusy(true)
    void action("refresh").finally(() => setTimeout(() => setBusy(false), 520))
  }
  return (
    <div className="shell">
      <aside>
        <div className="brand" data-tauri-drag-region>
          <span className="mark">
            <Zap fill="currentColor" size={22} />
          </span>
          BatteryHub
        </div>
        <nav>
          {pages.map(([id, label, Icon]) => (
            <button key={id} aria-current={id === page ? "page" : undefined} onClick={() => route(id)}>
              {id === page && (
                <motion.span
                  layoutId="active"
                  className="active"
                  transition={{ type: "spring", stiffness: 420, damping: 38 }}
                />
              )}
              <Icon size={18} strokeWidth={1.9} />
              <span>{t(label)}</span>
            </button>
          ))}
        </nav>
        <div className="flex-1" data-tauri-drag-region />
        <div className="rail-footer">
          <span className="flex gap-2 items-center text-sm font-medium">
            <i className={"dot " + (snap.demo ? "demo" : "")} />
            {snap.demo ? t("演示模式") : t("正在监控")}
          </span>
          <div className="mt-2 text-xs text-muted tabular-nums">
            {t("上次更新")} {time(snap.updated)}
          </div>
        </div>
        <div className="flex items-center justify-between px-5 py-3 text-xs text-muted">
          <span>v{snap.version}</span>
          <Button
            isIconOnly
            aria-label={t("退出 BatteryHub")}
            variant="ghost"
            size="sm"
            onPress={() => void action("exit")}
          >
            <Power size={15} />
          </Button>
        </div>
      </aside>
      <main>
        <Frame />
        <div className="workspace" ref={pane}>
          <div className="content">
            <header className="heading">
              <h1>{t(pages.find((p) => p[0] === page)![1])}</h1>
              {page === "overview" && (
                <>
                  {minimum && (
                    <button
                      onClick={() => setInspect(minimum.key)}
                      className="minimum"
                      title={minimum.title}
                    >
                      <span>{t("最低电量")}</span>{" "}
                      <b className={minimum.percent <= snap.settings.tray_low ? "text-danger" : ""}>
                        {minimum.percent}%
                      </b>
                    </button>
                  )}
                  <span className="flex-1" />
                  <Button
                    variant={snap.settings.pinned ? "secondary" : "ghost"}
                    isIconOnly
                    aria-label={snap.settings.pinned ? t("取消固定") : t("固定浮窗")}
                    onPress={() => void action("pin")}
                  >
                    {snap.settings.pinned ? <PinOff size={16} /> : <Pin size={16} />}
                  </Button>
                  <Button variant="secondary" onPress={refresh} isDisabled={snap.polling}>
                    <RefreshCw size={16} className={snap.polling || busy ? "animate-spin" : ""} />
                    {t("刷新")}
                  </Button>
                  <Button onPress={() => route("profiles")}>
                    <Plus size={17} />
                    {t("添加设备")}
                  </Button>
                </>
              )}
            </header>
            {snap.error && (
              <div
                className="p-3 mb-4 bg-danger-soft text-danger-soft-foreground rounded-xl text-sm"
                role="alert"
              >
                {snap.error}
              </div>
            )}
            <motion.div
              key={page + snap.locale}
              initial={{ opacity: 0, y: 5 }}
              animate={{ opacity: 1, y: 0 }}
              transition={{ duration: 0.16 }}
            >
              {page === "overview" && <Overview snap={snap} inspect={setInspect} />}
              {page === "profiles" && <Profiles demo={snap.demo} />}
              {page === "history" && (
                <History devices={snap.devices} selected={selected} select={select} />
              )}
              {page === "audio" && <Audio settings={snap.settings} demo={snap.demo} save={save} />}
              {page === "settings" && <SettingsPage snap={snap} save={save} />}
            </motion.div>
          </div>
        </div>
      </main>
      {chosen && (
        <Details
          key={chosen.key}
          snap={snap}
          d={chosen}
          close={() => setInspect("")}
          history={() => {
            select(chosen.key)
            route("history")
          }}
        />
      )}
      {notice && (
        <div role="alert" className="message">
          <CircleAlert size={17} />
          {notice}
          <button onClick={() => tell("")} aria-label={t("取消")}>
            <X size={15} />
          </button>
        </div>
      )}
    </div>
  )
}
createRoot(document.getElementById("root")!).render(
  <MotionConfig reducedMotion="user">
    <App />
  </MotionConfig>,
)
