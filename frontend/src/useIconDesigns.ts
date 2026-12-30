import { useEffect, useState } from "react"
import type { IconLayout } from "./IconLayout"
import { sameDesignData } from "./StudioLayers"
import {
  call, defaultDockAppearance, followSharedTray, hasDockDesign, hasTrayDesign,
  type Device, type Preference, type Settings, type Snapshot,
} from "./model"

export const common = "default"
const prefix = "device:"
export const deviceId = (d: Device) => prefix + d.key
export type Design = { layout: IconLayout | null; image: string | null }

export function template(single: boolean, { layout, image }: Design): Partial<Settings> {
  return single ? { single_tray_layout: layout, single_tray_image: image }
    : { device_tray_layout: layout, device_tray_image: image }
}

function appearance(dock: boolean, { layout, image }: Design): Partial<Preference> {
  if (!layout) return dock ? defaultDockAppearance : followSharedTray
  return dock ? { dock_layout: layout, dock_image: image } : { tray_layout: layout, tray_image: image }
}

// Saving returns before WebView2 receives the next snapshot. Reopening or
// copying from a device in that interval must use the design just saved.
export function useSavedDesigns(snap: Snapshot, dock: boolean) {
  const [pending, setPending] = useState(new Map<string, Design>())
  const single = snap.settings.tray_mode !== "device"
  useEffect(() => {
    if (!pending.size) return
    const next = new Map(pending)
    for (const [id, design] of pending) {
      const s = snap.settings
      const pref = id === common ? null : snap.devices.find(d => deviceId(d) === id)?.pref
      const layout = pref ? dock ? pref.dock_layout : pref.tray_layout
        : single ? s.single_tray_layout : s.device_tray_layout
      const image = pref ? dock ? pref.dock_image : pref.tray_image
        : single ? s.single_tray_image : s.device_tray_image
      const matches = pref && !design.layout ? !(dock ? hasDockDesign(pref) : hasTrayDesign(pref))
        : (image ?? null) === design.image && sameDesignData(layout ?? null, design.layout)
      if (pref === undefined || matches) next.delete(id)
    }
    if (next.size !== pending.size) setPending(current => current === pending ? next : current)
  }, [snap, pending, single, dock])
  const draft = pending.get(common)
  const settings = draft ? { ...snap.settings, ...template(single, draft) } : snap.settings
  const devices = pending.size ? snap.devices.map(d => {
    const design = pending.get(deviceId(d))
    if (!design) return d
    return { ...d, pref: { ...d.pref, ...appearance(dock, design) } }
  }) : snap.devices
  function remember(id: string, design: Design) {
    setPending(old => new Map(old).set(id, design))
  }
  async function saveDevice(id: string, design: Design) {
    await call("device", { key: id.slice(prefix.length), patch: appearance(dock, design) })
    remember(id, design)
  }
  const channel = dock ? "taskbar" : "tray"
  const customized = devices.filter(d => dock ? hasDockDesign(d.pref) : hasTrayDesign(d.pref))
  // The backend also counts saved designs for devices absent from the snapshot.
  const count = Math.max(snap.iconOverrides?.[channel] ?? 0, customized.length)
  async function resetDevices() {
    await call("reset_device_icons", { channel })
    setPending(old => {
      const next = new Map(old)
      for (const d of customized) next.set(deviceId(d), { layout: null, image: null })
      return next
    })
  }
  return { devices, settings, remember, saveDevice, count, resetDevices }
}
