import { useEffect, useLayoutEffect, useState } from "react"
import { MotionConfig } from "motion/react"
import { effect, revealGroup } from "./interfaceMotion"
import { useAppTheme } from "./useAppTheme"
import { selectedPalette } from "./palettes"
import { PixelContext } from "./PixelMark"
import { MotionContext, useAppMotion } from "./useMotion"
import { listen } from "@tauri-apps/api/event"
import type { QuickBox } from "./QuickFrame"
import { Hover } from "./Devices"
import type { CardMedia } from "./CardStudioLayout"
import { refreshStudioMedia } from "./StudioMedia"
import { prepare } from "./i18n"
import { call, refreshShortcut, type Snapshot } from "./model"
import { shareSnapshot } from "./snapshot"
import "./styles.css"

// The tray consumes the monitor's cached readings. Opening it never scans hardware.
function usePopupSnapshot(page: "hover" | "quick") {
  const [snap, setSnap] = useState<Snapshot>()
  useEffect(() => {
    let closed = false
    let loading = false
    let pending = false
    let generation = 0
    let targetKey: string | null | undefined
    let timer: number | undefined
    let retry = 100
    function cancelTimer() {
      window.clearTimeout(timer)
      timer = undefined
    }
    function schedule(delay = 40) {
      if (closed || (page === "hover" && document.hidden) || timer !== undefined) return
      if (loading) pending = true
      else timer = window.setTimeout(update, delay)
    }
    async function update() {
      cancelTimer()
      if (closed || (page === "hover" && document.hidden)) return
      if (loading) {
        pending = true
        return
      }
      loading = true
      pending = false
      const requested = generation
      let failed = false
      try {
        const value = await call<Snapshot>("snapshot", { page, detailKey: "" })
        if (closed || (page === "hover" && document.hidden) || requested !== generation) return
        await prepare(value.locale)
        if (closed || (page === "hover" && document.hidden) || requested !== generation) return
        // Only a different target invalidates the in-flight reading. A
        // stream of updates for the same device must not starve the popup.
        targetKey = value.settings.pinned ? null : value.hoverKey ?? null
        setSnap(old => shareSnapshot(old, value))
        retry = 100
      } catch {
        // Retain the last reading for this target. A transient IPC failure
        // can occur on first show, with no later monitor change to retry it.
        failed = true
      } finally {
        loading = false
        if (requested !== generation) void update()
        else if (failed) {
          schedule(retry)
          retry = Math.min(3200, retry * 2)
        } else if (pending) schedule()
      }
    }
    function visibility() {
      generation++
      targetKey = undefined
      retry = 100
      if (document.hidden) {
        cancelTimer()
        setSnap(undefined)
      } else void update()
    }
    if (page === "hover") window.addEventListener("keydown", refreshShortcut)
    const subscription = listen("changed", () => schedule())
    const media = listen<CardMedia[]>("studio-media-restored", ({ payload }) => {
      if (!closed) refreshStudioMedia(payload)
    })
    const target = listen<string | null>("hover-target", ({ payload }) => {
      if (closed || page === "quick") return
      if (targetKey === payload) {
        schedule()
        return
      }
      generation++
      targetKey = payload
      retry = 100
      setSnap(undefined)
      void update()
    })
    if (page === "hover") document.addEventListener("visibilitychange", visibility)
    void Promise.all([subscription, target, media]).then(update)
    return () => {
      closed = true
      cancelTimer()
      window.removeEventListener("keydown", refreshShortcut)
      document.removeEventListener("visibilitychange", visibility)
      void subscription.then(stop => stop())
      void target.then(stop => stop())
      void media.then(stop => stop())
    }
  }, [page])

  return snap
}

export function TrayPreview({ quick }: { quick: boolean }) {
  return quick ? <QuickHost /> : <PopupBody />
}

// Subscribe before querying so the first hold also works during cold startup.
// While idle the host has no snapshot subscription or mounted cards.
function QuickHost() {
  const [box, setBox] = useState<QuickBox | null>(null)
  useEffect(() => {
    let generation = 0
    let closed = false
    async function update() {
      if (closed) return
      const request = ++generation
      const value = await call<QuickBox | null>("quick_viewport").catch(() => null)
      if (!closed && request === generation) setBox(value)
    }
    const ready = listen("quick-change", update)
    void ready.then(update)
    return () => {
      closed = true
      void ready.then(stop => stop())
    }
  }, [])
  return box && <PopupBody key={box.ticket} quick={box} />
}

function PopupBody({ quick }: { quick?: QuickBox }) {
  const snap = usePopupSnapshot(quick ? "quick" : "hover")
  const dark = useAppTheme(snap?.settings)
  const mode = useAppMotion(snap ? snap.settings.motion : "off", snap?.gameActive, !!snap)
  const target = snap && (quick ? "quick" : snap.settings.pinned ? "pinned" : snap.hoverKey || "tray")
  useLayoutEffect(() => {
    const panel = document.querySelector(".panel")
    if (mode !== "full" || !panel || !target) return
    // Quick view should be readable immediately and disappear on key-up.
    if (quick) effect(panel, { opacity: [.85, 1] }, .09)
    else effect(panel, { opacity: [.28, 1] }, .28)
    if (!quick) revealGroup(panel, ".peek, button.studio-tile", 4)
  }, [target])
  return snap ? <MotionContext value={mode}>
    <MotionConfig reducedMotion={mode === "full" ? "never" : "always"} skipAnimations={mode === "off"}>
      <PixelContext value={!!selectedPalette(snap.settings, dark).pixel}><Hover snap={snap} quick={quick} /></PixelContext>
    </MotionConfig>
  </MotionContext> : null
}
