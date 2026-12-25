import { useEffect, useState } from "react"
import { useAppTheme } from "./useAppTheme"
import { MotionConfig } from "motion/react"
import { listen } from "@tauri-apps/api/event"
import { Hover } from "./Devices"
import { prepare } from "./i18n"
import { action, call, type Snapshot } from "./model"
import { shareSnapshot } from "./snapshot"
import "./styles.css"

// The tray consumes the monitor's cached readings. Opening it never scans hardware.
export function usePopupSnapshot(page: "hover" | "desk-bar") {
  const [snap, setSnap] = useState<Snapshot>()
  useEffect(() => {
    let closed = false
    let loading = false
    let pending = false
    async function update() {
      if (closed || document.hidden) return
      if (loading) {
        pending = true
        return
      }
      loading = true
      try {
        do {
          pending = false
          const value = await call<Snapshot>("snapshot", { page, detailKey: "" })
          if (closed) return
          await prepare(value.locale)
          if (!closed) setSnap(old => shareSnapshot(old, value))
        } while (pending && !closed && !document.hidden)
      } finally {
        loading = false
      }
    }
    function shortcut(event: KeyboardEvent) {
      if (event.key !== "F5") return
      event.preventDefault()
      void action("refresh")
    }
    window.addEventListener("keydown", shortcut)
    const subscription = listen("changed", update)
    document.addEventListener("visibilitychange", update)
    void subscription.then(update)
    return () => {
      closed = true
      window.removeEventListener("keydown", shortcut)
      document.removeEventListener("visibilitychange", update)
      void subscription.then(stop => stop())
    }
  }, [page])

  useAppTheme(snap?.settings)
  return snap
}

export function TrayPreview() {
  const snap = usePopupSnapshot("hover")
  return snap ? <MotionConfig reducedMotion="user"><Hover snap={snap} /></MotionConfig> : null
}
