import { motion, MotionConfig } from "motion/react"
import { ContextMenu } from "./ContextMenu"
import { Feedback } from "./Feedback"
import "./styles.css"
import { memo, useCallback, useContext, useEffect, useLayoutEffect, useRef, useState } from "react"
import { shareSnapshot } from "./snapshot"
import { useAppTheme } from "./useAppTheme"
import { onNativeScaleChange, onTrayRasterChange } from "./pixelRatio"
import { MotionContext, useAppMotion } from "./useMotion"
import { enterPage } from "./interfaceMotion"
import { selectedPalette } from "./palettes"
import { PixelContext, PixelScene } from "./PixelMark"
import { Button, Toast, Tooltip } from "@heroui/react"
import {
  Database,
  Gamepad2,
  RectangleEllipsis,
  Usb,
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
import { type Settings, type Snapshot, call, action, refreshShortcut } from "./model"
import { t, prepare, localizeMessage } from "./i18n"
import { Overview, status } from "./Devices"
import { deviceLevels } from "./Levels"
import { CapturePage as CaptureView } from "./DeviceCapture"
import { DeviceLibrary as LibraryView } from "./Library"
import { Details } from "./Details"
import { History as HistoryView } from "./History"
import { DeviceRequest } from "./DeviceRequest"
import { Onboarding as OnboardingView } from "./Onboarding"
import { Help as HelpView, Author as AuthorView } from "./Help"
import { SettingsPage, type SettingsTarget } from "./Settings"
import { GameSettings } from "./Personalization"
import { IslandSettings } from "./IslandSettings"
import { SoundShortcut } from "./SoundSettings"
import { useCardSession } from "./CardStudioSession"
import { NativeNavigation, NavigationContext } from "./NativeNavigation"
import { Analysis } from "./Analysis"

// Keep the animated page mounted when opening editors and dialogs. Suspending
// this subtree mid-transition can leave Motion at its initial opacity.
const CapturePage = memo(CaptureView)
const DeviceLibrary = memo(LibraryView)
const History = memo(HistoryView)
const Onboarding = memo(OnboardingView)
const Help = memo(HelpView)
const Author = memo(AuthorView)

const win = isTauri() ? getCurrentWindow() : undefined
const save = (patch: Partial<Settings>) => call("settings", { patch })
const pages = [
  ["overview", "设备总览", LayoutGrid],
  ["game", "游戏模式", Gamepad2],
  ["island", "灵动岛", RectangleEllipsis],
  ["history", "电量历史", ChartNoAxesCombined],
  ["profiles", "自定义设备", Cable],
  ["capture", "USB 抓包", Usb],
  ["library", "设备库", Database],
  ["help", "使用帮助", BookOpen],
  ["author", "关于作者", UserRound],
  ["settings", "设置", Cog],
] as const
type Page = (typeof pages)[number][0]
type ConfigPage = "game" | "island" | "settings"
function configurationPage(page: Page): page is ConfigPage {
  return page === "settings" || page === "game" || page === "island"
}
const CaptionButton = motion.create(Button)
function Frame() {
  const full = useContext(MotionContext) === "full"
  const [pressed, setPressed] = useState<string>()
  const caption = (label: string) => ({
    "aria-label": label,
    // Preserve the native caption hint. React Aria filters the title prop.
    ref: (button: HTMLButtonElement | null) => { if (button) button.title = label },
    isIconOnly: true,
    variant: "ghost",
    initial: false,
    onPressChange: (down: boolean) => setPressed(down ? label : undefined),
    animate: full && pressed === label ? { scale: .92, opacity: .76 } : { scale: 1, opacity: 1 },
    transition: { duration: full ? .11 : 0, ease: "easeOut" },
  } as const)
  return (
    <div className="window-controls">
      <CaptionButton {...caption(t("最小化"))}
        onPress={() => { if (win) void call("minimize_main_window").catch(() => win.minimize()) }}>
        <Minus size={15} />
      </CaptionButton>
      <CaptionButton {...caption(t("最大化或还原"))} onPress={() => void win?.toggleMaximize()}>
        <Square size={12} />
      </CaptionButton>
      <CaptionButton {...caption(t("最小化到托盘"))} onPress={() => void win?.close()}>
        <X size={16} />
      </CaptionButton>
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

function SidebarButton({ label, current, press, children }: {
  label: string
  current: boolean
  press: () => void
  children: React.ReactNode
}) {
  const text = useRef<HTMLSpanElement>(null)
  const [needsHint, setNeedsHint] = useState(false)
  useLayoutEffect(() => {
    const el = text.current!
    // Follow the actual label across compact mode, DPI and language changes.
    const measure = () => setNeedsHint(!el.clientWidth || el.scrollWidth > el.clientWidth)
    measure()
    const observer = new ResizeObserver(measure)
    observer.observe(el)
    return () => observer.disconnect()
  }, [label])
  return (
    <Tooltip delay={550} isDisabled={!needsHint}>
      <Button variant="ghost" aria-label={label} aria-current={current ? "page" : undefined} onPress={press}>
        {children}
        <span ref={text} className="nav-label">{label}</span>
      </Button>
      {needsHint && <Tooltip.Content placement="right">{label}</Tooltip.Content>}
    </Tooltip>
  )
}

function App() {
  const [snap, setSnap] = useState<Snapshot>()
  const [resuming, setResuming] = useState(false)
  const [navigation] = useState(() => new NativeNavigation())
  const cards = useCardSession(snap?.settings.card_layouts, save)
  const [page, show] = useState<Page>("overview")
  const [startImport, setStartImport] = useState(false)
  const [settingsTarget, setSettingsTarget] = useState<SettingsTarget>()
  const [readyPage, setReadyPage] = useState<ConfigPage | "failed">()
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
  const canRelease = !!snap && !cards.dirty && !cards.saving && !snap.updates?.busy && !busy && !notice && !usb &&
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
    setStartImport(to === "import")
    if (to === "import") to = "profiles"
    if (to === "capture") pickUsb(current => current ?? {})
    if (to === "support") {
      setRequest("")
      return
    }
    setRequest(undefined)
    const key = to.startsWith("device:") ? to.slice(7) : ""
    analyze("")
    setInspect(key)
    if (to === "game-sound") {
      setSettingsTarget({ target: to })
      show("settings")
      return
    }
    if (to.startsWith("taskbar:") || to.startsWith("card:")) {
      setSettingsTarget(to.startsWith("taskbar:") ? { key: to.slice(8), target: "position" }
        : { key: to.slice(5), target: "overview" })
      show("settings")
      return
    }
    setSettingsTarget(undefined)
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
    const refresh = scope.current.detailKey !== detailKey || configurationPage(page)
    if (scope.current.page !== page) setReadyPage(undefined)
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
    let lastRequest: typeof scope.current | undefined
    let visibilityEpoch = 0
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
          const epoch = visibilityEpoch
          const needsPageData = configurationPage(request.page)
          const opening = needsPageData && !request.detailKey && request !== lastRequest
          lastRequest = request
          let value: Snapshot
          try {
            value = await call<Snapshot>("snapshot", request)
            if (stop) return
            if (request === scope.current) await prepare(value.locale)
          } catch (error) {
            if (stop) return
            // Retry the view snapshot once on entry. Refreshing the hardware
            // here would interrupt games and does not repair a failed IPC.
            if (request !== scope.current || (opening && !document.hidden)) {
              pending = true
              continue
            }
            if (needsPageData) {
              setReadyPage(current => current === request.page ? current : "failed")
            }
            throw error
          }
          if (stop) return
          if (request !== scope.current) {
            pending = true
            continue
          }
          if (configurationPage(request.page)) setReadyPage(request.page)
          if (first && value.history && !routed) show("history")
          first = false
          // A window coming back from the tray needs a fresh baseline, even
          // if the previous snapshot was already in flight when it hid.
          if (!document.hidden && epoch === visibilityEpoch) setResuming(false)
          setSnap(old => shareSnapshot(old, value, request.page === "settings"))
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
      visibilityEpoch++
      if (document.hidden) setResuming(true)
      void update()
    }
    window.addEventListener("keydown", refreshShortcut)
    document.addEventListener("visibilitychange", visibility)
    const hooks = [
      listen("changed", changed),
      listen("tray-raster", () => { onTrayRasterChange(); changed() }),
      listen("display-layout", () => {
        onNativeScaleChange()
        window.dispatchEvent(new Event("batteryhub-display-layout"))
      }),
      win.onScaleChanged(onNativeScaleChange),
      listen<string>("route", (e) => {
        routed = true
        navigation.request(e.payload, route)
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
      window.removeEventListener("keydown", refreshShortcut)
      hooks.forEach((p) => void p.then((un) => un()))
      window.removeEventListener("unhandledrejection", failed)
    }
  }, [])
  const dark = useAppTheme(snap?.settings, page === "capture")
  const mode = useAppMotion(snap && !resuming ? snap.settings.motion : "off", snap?.gameActive, !!snap && !resuming)
  const ready = !!snap && (!configurationPage(page) || readyPage === page || readyPage === "failed")
  const lastPage = useRef("")
  useLayoutEffect(() => {
    if (!pane.current || !snap) return
    if (resuming || document.hidden) {
      lastPage.current = ""
      return
    }
    const key = page + snap.locale
    const header = lastPage.current !== key
    lastPage.current = key
    if (header || ready) enterPage(pane.current, mode, header)
    // Resume once with the new snapshot. The new baseline suppresses
    // artificial battery deltas without suppressing the page entrance.
  }, [page, snap?.locale, ready, resuming])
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
      <div className="h-screen grid place-content-center bg-background text-muted gap-4">
        <Frame />
        {localizeMessage(notice) || t("正在读取设备…")}
        {notice && <Button onPress={() => location.reload()}>{t("重新加载")}</Button>}
      </div>
    )
  const studied = snap.devices.find(d => d.key === study)
  const chosen = snap.devices.find((d) => d.key === inspect)
  const palette = selectedPalette(snap.settings, dark)
  return (
    <NavigationContext value={navigation}>
    <MotionContext value={mode}>
    <PixelContext value={page !== "capture" && !!palette.pixel}>
    <MotionConfig reducedMotion={mode === "full" ? "never" : "always"} skipAnimations={mode === "off"}>
    <Toast.Provider placement="bottom" width="min(420px, calc(100vw - 40px))" maxVisibleToasts={2} />
    <div className="shell" data-page={page}>
      <aside className="sidebar" data-tauri-drag-region>
        <div className="brand" data-tauri-drag-region>
          <img className="mark" src="./batteryhub.svg" alt="" draggable={false} />
          <span>BatteryHub</span>
        </div>
        <nav>
          {pages.map(([id, label, Icon]) => (
            <SidebarButton key={id} label={t(label)} current={id === page} press={() => route(id)}>
              {id === page && (
                <motion.span
                  key={mode}
                  layoutId={mode === "full" ? "active-" + snap.locale : undefined}
                  className="active"
                  transition={{ type: "spring", stiffness: 315, damping: 30 }}
                />
              )}
              <Icon size={18} strokeWidth={1.85} />
            </SidebarButton>
          ))}
        </nav>
        {page !== "capture" && <PixelScene palette={palette} devices={snap.devices} settings={snap.settings} />}
        <span aria-hidden className="year-art year-rail" />
        <footer>
          <span>{snap.demo ? t("演示模式") : "v" + snap.version}</span>
        </footer>
      </aside>
      <div className="titlebar">
        <div className="window-handle" data-tauri-drag-region />
        <Frame />
      </div>
      <main className="workspace" ref={pane}>
        <div className="content">
          <header className="heading">
            <h1>{t(pages.find((p) => p[0] === page)![1])}</h1>
            <span aria-hidden className="year-art" />
            {page === "overview" && (
              <div className="tools">
                <Tool label={snap.gameActive ? t("退出游戏模式") : t("开启游戏模式")}
                  active={!!snap.gameActive}
                  press={() => void save({ game_mode: snap.gameActive ? "off" : "on" })}>
                  <Gamepad2 size={18} />
                </Tool>
                <Tool
                  label={snap.settings.pinned ? t("取消固定") : t("固定浮窗")}
                  press={() => void action("pin")}
                  active={snap.settings.pinned}
                  disabled={snap.gameActive && snap.settings.game_hide}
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
          {usb && (
            <div className="usb-host" hidden={page !== "capture"}>
              <CapturePage preference={usb} demo={snap.demo} onLocked={lockUsb}
                active={page === "capture"} retain={retainCapture} />
            </div>
          )}
          <div
            key={page + snap.locale}
            className="page-body"
          >
            {page === "overview" && <Overview route={route} save={save} devices={snap.devices} polling={snap.polling}
              updated={snap.updated} settings={snap.settings} inspect={setInspect} />}
            {configurationPage(page) && readyPage === "failed" && (
              <Button variant="secondary" onPress={() => {
                setReadyPage(undefined)
                reload.current()
              }}>
                <RefreshCw size={16} />{t("重新加载")}
              </Button>
            )}
            {page === "game" && readyPage === "game" && (
              <div className="settings-page game w-full min-w-0">
                <GameSettings snap={snap} save={save}
                  change={patch => void save(patch).catch(error => tell(String(error)))}
                  soundLink={<SoundShortcut field="game_sound" settings={snap.settings} open={() => route("game-sound")} />} />
              </div>
            )}
            {page === "island" && readyPage === "island" && <IslandSettings snap={snap} save={save} />}
            {page === "profiles" && (
              <>
                <Onboarding startImport={startImport} demo={snap.demo} help={help} request={setRequest} />
                <p role="note" className="mt-4 flex items-start gap-2 text-[13px] leading-6 text-muted">
                  <Lightbulb size={16} className="mt-1 shrink-0" aria-hidden />
                  <span className="min-w-0 wrap-anywhere">
                    {t("自定义设备较为复杂，需要抓取设备通讯数据，建议优先使用AI协助您完成")}
                  </span>
                </p>
              </>
            )}
            {page === "library" && <DeviceLibrary devices={snap.devices} demo={snap.demo} request={setRequest} />}
            {page === "help" && <Help route={route} />}
            {page === "author" && <Author />}
            {page === "history" && <History devices={snap.devices} selected={selected} select={select} />}
            {page === "settings" && readyPage === "settings" && <SettingsPage snap={snap} save={save} cards={cards} library={library}
              entry={settingsTarget} inspect={setInspect} />}
          </div>
        </div>
      </main>
      {studied && !chosen && request === undefined && (
        <Analysis key={studied.key} d={studied} close={() => analyze("")} record={snap.settings.record}
          subtitle={studied.via + " · " + status(studied, deviceLevels(studied, snap.settings))} />
      )}
      <ContextMenu analyze={analyze} snap={snap} refresh={refresh} busy={busy} route={route} inspect={setInspect}
        history={history} notify={tell} />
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
    </MotionConfig>
    </PixelContext>
    </MotionContext>
    </NavigationContext>
  )
}

export function Shell() {
  return <App />
}
