import { useEffect, useState } from "react"
import { useAppTheme } from "./useAppTheme"
import { selectedPalette } from "./palettes"
import { PixelContext } from "./PixelMark"
import { MotionContext, useAppMotion } from "./useMotion"
import { listen } from "@tauri-apps/api/event"
import { Hover } from "./Devices"
import type { CardMedia } from "./CardStudioLayout"
import { refreshStudioMedia } from "./StudioMedia"
import { prepare } from "./i18n"
import { action, call, type Snapshot } from "./model"
import { shareSnapshot } from "./snapshot"
import "./styles.css"

// The tray consumes the monitor's cached readings. Opening it never scans hardware.
function usePopupSnapshot(page: "hover") {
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
      if (closed || document.hidden || timer !== undefined) return
      if (loading) pending = true
      else timer = window.setTimeout(update, delay)
    }
    async function update() {
      cancelTimer()
      if (closed || document.hidden) return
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
        if (closed || document.hidden || requested !== generation) return
        await prepare(value.locale)
        if (closed || document.hidden || requested !== generation) return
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
    function shortcut(event: KeyboardEvent) {
      if (event.key !== "F5") return
      event.preventDefault()
      void action("refresh")
    }
    window.addEventListener("keydown", shortcut)
    const subscription = listen("changed", () => schedule())
    const media = listen<CardMedia[]>("studio-media-restored", ({ payload }) => {
      if (!closed) refreshStudioMedia(payload)
    })
    const target = listen<string | null>("hover-target", ({ payload }) => {
      if (closed) return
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
    document.addEventListener("visibilitychange", visibility)
    void Promise.all([subscription, target, media]).then(update)
    return () => {
      closed = true
      cancelTimer()
      window.removeEventListener("keydown", shortcut)
      document.removeEventListener("visibilitychange", visibility)
      void subscription.then(stop => stop())
      void target.then(stop => stop())
      void media.then(stop => stop())
    }
  }, [page])

  return snap
}

export function TrayPreview() {
  const snap = usePopupSnapshot("hover")
  const dark = useAppTheme(snap?.settings)
  const mode = useAppMotion(snap?.settings.motion, snap?.gameActive)
  return snap ? <MotionContext value={mode}>
    <PixelContext value={!!selectedPalette(snap.settings, dark).pixel}><Hover snap={snap} /></PixelContext>
  </MotionContext> : null
}
