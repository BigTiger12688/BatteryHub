import { invoke } from "@tauri-apps/api/core"

export type Preference = {
  alias: string
  hidden: boolean
  keep_connected: boolean
  threshold: number | null
  charge_limit: number
  order: number
  color: number | null
  caption: string
}
export type Settings = {
  interval: number
  threshold: number
  tiers: boolean
  full: boolean
  record: boolean
  dark: boolean | null
  hover: boolean
  pinned: boolean
  tray_low: number
  hover_percent: boolean
  media: boolean
  hotkeys: boolean
  shortcuts: Record<string, string>
  cycle: [string[], string[]]
  experimental: boolean
  ignored: [number, number][]
  remember_volumes: boolean
  warn_today: boolean
  auto_update: boolean
  idle_minutes: number
  language: string | null
  devices: Record<string, Preference>
}
export type Cell = {
  name: string
  percent: number
  charging: boolean
  full: boolean
  online: boolean
  muted: boolean
}
export type Device = {
  key: string
  name: string
  title: string
  via: string
  kind: string
  percent: number
  level: string
  detail: string
  charging: boolean
  asleep: boolean
  connected: boolean
  millivolts: number
  graceSec: number
  batteries?: Cell[]
  designMwh?: number
  fullMwh?: number
  health: number | null
  live: boolean
  pref: Preference
  choices: { setting: string; value: number }[]
}
export type Snapshot = {
  devices: Device[]
  minimum: number | null
  settings: Settings
  updated: number
  demo: boolean
  error: string | null
  polling: boolean
  startup: boolean
  version: string
  locale: string
  languages: [string, string][]
  history: boolean
}
export async function call<T = void>(command: string, data: Record<string, unknown> = {}): Promise<T> {
  return invoke<T>(command, data)
}
export function action<T = void>(name: string, data: Record<string, unknown> = {}): Promise<T> {
  return call<T>("action", { name, data })
}
