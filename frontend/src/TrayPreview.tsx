import { useEffect, useLayoutEffect, useState } from "react"
import { MotionConfig } from "motion/react"
import { listen } from "@tauri-apps/api/event"
import { Hover } from "./Devices"
import { prepare } from "./i18n"
import { action, call, type Snapshot } from "./model"
import { shareSnapshot } from "./snapshot"
import "./styles.css"

// The tray consumes the monitor's cached readings. Opening it never scans hardware.
export function TrayPreview() {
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
          const value = await call<Snapshot>("snapshot", { page: "hover", detailKey: "" })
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
  }, [])

  const preference = snap?.settings.dark
  useLayoutEffect(() => {
    const media = matchMedia("(prefers-color-scheme: dark)")
    function apply() {
      const html = document.documentElement
      html.className = html.dataset.theme = html.style.colorScheme = (preference ?? media.matches) ? "dark" : "light"
    }
    apply()
    media.addEventListener("change", apply)
    return () => media.removeEventListener("change", apply)
  }, [preference])

  return snap ? <MotionConfig reducedMotion="user"><Hover snap={snap} /></MotionConfig> : null
}
