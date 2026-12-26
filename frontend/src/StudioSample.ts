import { localeCode } from "./i18n"
import type { Device } from "./model"

export function sampleDevice(): Device {
  return {
    key: "", name: "Aura", title: localeCode().startsWith("zh") ? "无线耳机" : "Wireless headphones", kind: "headset", via: "Bluetooth",
    connected: true, live: true, charging: false, asleep: false, level: "", detail: "", percent: 76,
    graceSec: 0, idleSupported: false, health: 98, millivolts: 3960,
    batteries: ["Left", "Right"].map((name, i) => ({
      name, percent: i ? 82 : 76, full: false, online: true, muted: false, charging: false,
    })),
    pref: {
      hidden: false, levels: null, alias: "", charge_limit: 0, order: 0, keep_connected: false,
    },
  }
}
