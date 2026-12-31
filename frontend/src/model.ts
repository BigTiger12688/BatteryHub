import { invoke } from "@tauri-apps/api/core"
import type { Interaction } from "./multiProfile"
import type { IconLayout } from "./IconLayout"

export type Levels = [number, number, number]
export type DockStyle = Settings["tray_style"] | "inline"
export type Preference = {
  normal_sound?: string | null
  game_sound?: string | null
  normal_event_tones?: SoundTones
  game_event_tones?: SoundTones
  display_icon?: string | null
  display_location?: "default" | "tray" | "taskbar" | "both"
  show_offline_icons?: boolean | null
  show_sleeping_icons?: boolean | null
  tray_style?: Settings["tray_style"] | null
  tray_symbol_color?: string | null
  tray_digit_color?: string | null
  tray_color?: string | null
  tray_icon?: string | null
  tray_image?: string | null
  tray_layout?: IconLayout | null
  dock_style?: DockStyle | null
  dock_symbol_color?: string | null
  dock_digit_color?: string | null
  dock_color?: string | null
  dock_icon?: string | null
  dock_image?: string | null
  dock_layout?: IconLayout | null
  dock_auto?: boolean | null
  dock_size?: Settings["dock_size"] | null
  dock_position?: Settings["dock_position"]
  dock_floating?: boolean
  dock_tag?: string | null
  dock_label?: "value" | "icon" | "name" | null
  query_mode?: Interaction
  alias: string
  hidden: boolean
  keep_connected: boolean
  levels: Levels | null
  previous_levels?: Levels | null
  charge_limit: number
  order: number
}
export type SoundPlayback = { loop_enabled: boolean; play_count: number; interval_ms: number }
export type SoundEvent = "low" | "critical" | "emergency" | "today" | "full" | "likely_full" | "charge_limit"
export type QuickView = { monitor:string; x:number; y:number; scale:number; show_offline:boolean }
export type DesktopKey = "overview" | "history" | "settings" | "island" | "quick"
  | "toggle" | "lowest" | "refresh" | "pin" | "game_page" | "island_page"
  | "profiles" | "library" | "capture" | "help" | "support"
export type SoundTones = Partial<Record<SoundEvent, string>>
export type SoundProfile = SoundPlayback & {
  enabled: boolean; volume: number; soften?: boolean; tone: string; charge: boolean; event_tones?: SoundTones
}
export type BatteryIsland = {
  enabled: boolean
  monitor: string
  edge: "top" | "bottom" | "left" | "right"
  offset: number
  inset: number
  edge_inset: number
  shape: "pill" | "notch"
  visibility: "always" | "edge" | "events" | "low" | "charging"
  scale: number
  opacity: number
  appearance: "theme" | "light" | "dark"
  interaction: "hover" | "click" | "through"
  hover_ms: number
  duration_sec: number
  on_connect: boolean
  on_sleep: boolean
  on_charge: boolean
  on_low: boolean
  show_offline: boolean
  focus: string | null
  devices: string[] | null
}

export type GameOverlay = {
  backend: "desktop" | "gamebar"
  enabled: boolean
  edge: boolean
  edge_length: number
  edge_thickness: number
  edge_side: "top" | "bottom" | "left" | "right"
  edge_offset: number
  edge_devices: string[] | null
  edge_backend: "desktop" | "gamebar"
  edge_monitors: string[] | null
  edge_colors: [string, string, string]
  mode: "always" | "shortcut"
  style: "compact" | "name" | "dock" | "ring" | "bar" | "segments" | "minimal"
  vertical: boolean
  appearance: "theme" | "light" | "dark" | "custom"
  background: string
  foreground: string
  opacity: number
  scale: number
  monitor: string
  x: number
  y: number
  devices: string[] | null
  shortcut: string | null
  seconds: number
}
export type Settings = {
  playstation_full_reports?: boolean
  interval: number
  adaptive_poll: boolean
  levels: Levels
  low_alerts: boolean
  welcome?: boolean
  system_notifications: boolean
  full: boolean
  record: boolean
  card_runtime: boolean
  hover_runtime: boolean
  dark: boolean | null
  theme_dark: string
  theme_light: string
  motion?: import("./motionPolicy").MotionPreference
  card_layouts?: string
  tray_mode: "single" | "device"
  show_offline_icons: boolean
  show_sleeping_icons: boolean
  tray_style: "classic" | "battery" | "ring" | "number" | "device" | "halo" | "glyph"
  tray_auto_show: boolean
  tray_symbol_color?: string | null
  tray_digit_color?: string | null
  tray_color: string
  tray_focus?: string | null
  single_tray_layout?: IconLayout | null
  single_tray_image?: string | null
  device_tray_style: Settings["tray_style"]
  device_tray_symbol_color?: string | null
  device_tray_digit_color?: string | null
  device_tray_color: string
  device_tray_layout?: IconLayout | null
  device_tray_image?: string | null
  dock_enabled: boolean
  dock_auto?: boolean
  dock_gap?: number
  dock_icon_size?: number
  dock_halo?: boolean
  dock_distinguish?: boolean
  dock_default_style?: DockStyle | null
  dock_default_symbol_color?: string | null
  dock_default_digit_color?: string | null
  dock_default_color?: string | null
  dock_default_label?: Preference["dock_label"]
  tray_ring_width?: number
  tray_rounded_icons?: boolean
  dock_rounded_icons?: boolean
  tray_symbol_weight?: number
  dock_symbol_weight?: number
  dock_ring_weight?: number
  dock_ring_width?: number | null
  dock_ring_symbol?: number
  dock_ring_track?: number
  dock_size: "compact" | "normal" | "large"
  dock_position: { monitor: string; x: number; y: number } | null
  game_mode: "off" | "auto" | "on"
  game_performance?: "normal" | "balanced" | "quiet"
  game_hide: boolean
  game_overlay?: Partial<GameOverlay>
  island?: Partial<BatteryIsland>
  quick_view?: Partial<QuickView>
  shortcuts_enabled?: boolean
  game_keys_only?: boolean
  shortcuts?: Partial<Record<DesktopKey,string|null>>
  normal_sound?: Partial<SoundProfile>
  game_sound?: Partial<SoundProfile>
  hover: boolean
  pinned: boolean
  hover_locked?: boolean
  dock_locked?: boolean
  hover_percent: boolean
  experimental: boolean
  probe_exclusions?: string[]
  ignored: [number, number][]
  warn_today: boolean
  auto_update: boolean
  auto_library: boolean
  auto_apply_library: boolean
  download_update: boolean
  preview_updates: boolean
  check_hours: number
  idle_minutes: number
  language: string | null
}
export type Cell = {
  status?: string
  level?: string
  name: string
  percent: number
  charging: boolean
  full: boolean
  inferred_full?: boolean
  online: boolean
  muted: boolean
}
export type ChargeLearning = {
  partOnly?: boolean
  currentSteps: number
  currentDrop: number
  minCurrentSteps: number
  minCurrentDrop: number | null
  chargeDrop: number
  requiredDrop: number
  validationFailed: boolean
  requiredCharges: number
  requiredTests: number
  recentTests: number
  requiredRecentTests: number
  charges: number
  target: number | null
  points: number
  onlineHours: number
  elapsedHours: number
  bands: [number, number, number][]
  tests: number
  error: number | null
  bias: number | null
  coverage: number | null
  next: [number, number] | null
}

export type RuntimeTrend = {
  intervals: number
  span: number
  minIntervals: number
  minSpan: number
  minDays: number
  minChecks: number
  eligibleChecks: number | null
  validationFailed: boolean
  days: number
  dischargeDays: number
  drops: number
  points: number
  week: number | null
  month: number | null
  elapsedHours: number
  onlineHours: number
  checks: [number, number | null][]
  tick: [number, number | null]
  stage: "collect" | "verify" | "changed" | "validated"
  projection: [number, number, number] | null
  dwell: [string, number, number][]
}

type CycleState = "cycles" | "inconsistent" | "backtest" | "curve" | "ready"
export type Forecast = {
  recent?: {
    days: number
    minDays: number
    drop: number
    minDrop: number
    estimate: { target: number; lowHours: number; highHours: number } | null
  }
  guidance?: {
    state: CycleState | "gap" | "changed" | "discharge" | "charging" | "chargeRate" | "fullSignal"
    cycleState: CycleState
    cyclesRequired: number | null
    charge?: {
      points: number
      minutes: number
      rise: number
      minPoints: number
      minMinutes: number
      minRise: number
    }
  }
  trend?: RuntimeTrend | null
  learning?: ChargeLearning | null
  part: string
  hours: number | null
  lowHours: number | null
  highHours: number | null
  fullHours: number | null
  fullLowHours: number | null
  fullHighHours: number | null
  endpoint: number
  cycles: number
  toFull: number | null
  charging: boolean
  rate: number | null
  weekRate: number | null
  monthRate: number | null
  observedHours: number
  runs: number
  updated: number | null
  confidence: number
  reason: string
}
export type Reception = {
  state: "missing" | "busy" | "unavailable" | "waiting" | "listening" | "received" | "disconnected"
  bridge?: string
  samples: {
    name: string
    source: string
    at: number
    step?: number
    statusAt?: number
    statusSource?: string
  }[]
}
export type TransportEvent = {
  at: number
  kind: "success" | "status" | "pending" | "timeout" | "backoff" | "busy" | "pause" | "defer" | "passive" | "failed"
  durationMs?: number | null
}
export type HidStage = {
  stage: "directory" | "measurement" | "other"
  firstAttempts: number
  firstTimeouts: number
  unmatchedFirstAttempts?: number
  firstResponses: number
  lastFirstResponseMs?: number
  firstReplyExtraMs: number
  lastDurationMs: number
  lateReplies: number
  retries: number
  suppressedRetries: number
  gapMs: number
  trial: boolean
  rollbacks: number
  activeAttempts: number
  activeTimeouts: number
  idleAttempts: number
  idleTimeouts: number
}
export type Transport = {
  bluetooth?: boolean
  stages?: HidStage[]
  idleStats?: {
    timerReads: number
    watchdogReads: number
    wakeReads: number
    priorityReads: number
    idleHolds: number
    coveredPolls: number
    passiveReports: number
    eventWait: boolean
  }
  paused: boolean
  interaction: Interaction
  lastDurationMs?: number | null
  lastSuccessMs?: number | null
  timeouts?: number
  lateReplies?: number
  retriedReads?: number
  recoveredReads?: number
  suppressedRetries?: number
  longReads?: number
  pending?: number
  recent?: TransportEvent[] | null
  sends: number
  retries: number
  deferred: number
  conflicts: number
  backoffMs: number
  slow: number
  failures: number
}
export type Energy = {
  hidAccess?: {
    enumerations: number
    opens: number
    openFailures: number
    slowOpens: number
    reads: number
    writes: number
  }
  transport?: Transport | null
  active: number
  passive: number
  cached: number
  failed: number
  skipped: number
  wakeRisk: number
  screen?: {
    quietQueries: number
    inputMatches: number
    pausedCycles: number
    deferred: number
    firstLiveMs: number | null
    lastReason: string | null
  } | null
  lastQuery: number | null
  baseIntervalSec?: number | null
  intervalSec: number | null
  supplementalMs?: number | null
  supplementalPaused?: boolean
  conserving: boolean
  comparison: {
    normalHours: number
    idleHours: number
    normalRate: number | null
    idleRate: number | null
  }
}
export type Device = {
  previousPairings?: string[]
  historyAt?: number
  dockTag?: string
  taskbar?: {
    display: number; floating: boolean; temporary: boolean; position?: NonNullable<Settings["dock_position"]>
    surface?: { dpi: number; width: number; height: number }
  }
  hidAccess?: Energy["hidAccess"]
  energy?: Energy | null
  bluetoothSources?: {
    classic: boolean | null
    ble: boolean | null
    conflict: boolean
    sources: { transport: "Classic" | "BLE"; hfp: boolean; online: boolean | null; level: number; selected: boolean }[]
  }
  reception?: Reception
  forecast?: Forecast
  key: string
  name: string
  title: string
  inferredFull?: boolean
  reportedFull?: boolean
  full?: boolean
  via: string
  kind: string
  icon?: string
  percent: number
  level: string
  detail: string
  charging: boolean
  systemPower?: "battery" | "external" | "unknown"
  asleep: boolean
  cachedAt?: number
  retainedDisplay?: Pick<Device, "percent" | "level" | "detail" | "millivolts" | "charging" |
    "full" | "inferredFull" | "reportedFull" | "hardwareLow" | "batteries" | "health" | "systemPower" | "forecast">
  readingState?: "current" | "lastKnown" | "unknown" | "disconnected"
  readingReason?: "reported" | "noResponse" | "radioSilent" | "disconnected" | "deferred" | "sleeping" | "charging" | "pending" | "waiting" | "systemCache"
  lastReadingAt?: number | null
  readingAgeSeconds?: number | null
  connected: boolean
  millivolts: number
  graceSec: number
  batteries?: Cell[]
  designMwh?: number
  fullMwh?: number
  health: number | null
  libraryRule?: string
  captureProduct?: string
  canCapture?: boolean
  idleSupported: boolean
  live: boolean
  // Only the game page requests this snapshot-local selection.
  gameCheck?: ({ chargeOnly: true } | { index: number | null; low: boolean; hardwareLow: boolean })[]
  hardwareLow?: boolean
  pendingReading?: boolean
  holding?: boolean
  pref: Preference
}
// Match the shell's display filter. Held readings are still in the grace
// period and should not make an icon blink off while a device is queried.
export function iconsVisible(d: Device, settings: Settings): boolean {
  if (d.pref.hidden) return false
  if (!d.connected) return d.pref.show_offline_icons ?? settings.show_offline_icons ?? true
  if (d.asleep && !d.holding) return d.pref.show_sleeping_icons ?? settings.show_sleeping_icons ?? true
  return true
}

// Only the tray appearance follows the shared style. A reset must keep
// placement, card artwork, badge design and visibility overrides intact.
export const followSharedTray = {
  tray_layout: null, tray_image: null, tray_icon: null, tray_style: null, tray_color: null, tray_symbol_color: null, tray_digit_color: null,
} satisfies Partial<Preference>

export function hasTrayDesign(p: Preference) {
  return !!(p.tray_style || p.tray_color || p.tray_symbol_color || p.tray_digit_color ||  p.tray_icon || p.tray_image || p.tray_layout)
}

// Restoring the appearance must not move the device to a different screen,
// change how it is attached, or touch its tray and hover designs.
export const defaultDockAppearance = {
  dock_layout: null, dock_image: null, dock_icon: null, dock_style: null,
  dock_color: null, dock_symbol_color: null, dock_digit_color: null, dock_size: null, dock_label: null,
} satisfies Partial<Preference>

export function hasDockDesign(p: Preference) {
  return !!(p.dock_layout || p.dock_image || p.dock_icon || p.dock_style || p.dock_color || p.dock_symbol_color || p.dock_digit_color ||  p.dock_size || p.dock_label)
}
export type UpdateResult = {
  state?: "unpublished" | "current" | "available" | "installed" | "error"
  checked?: number
  version?: string | number
  trusted?: boolean
  downloaded?: boolean
  error?: string
  preview?: boolean
  downloadError?: string
}
export type Snapshot = {
  undoPreferences?: boolean
  shortcuts?: Partial<Record<DesktopKey,"active" | "conflict" | "paused">>
  hoverKey?: string | null
  gameActive?: boolean
  gameOverlay?: {
    game_bar?: boolean; game_bar_edge?: boolean; strip_pinned?: boolean; strip_preview?: boolean; positioning?: boolean; click_through?: boolean | null
    visible: boolean; preview: boolean; editing: boolean; suppressed: boolean; edge: boolean
    hotkey: boolean; conflict: boolean; display: number | null; fallback: boolean
    shown: number; total: number; failed: boolean
    edge_displays?: number[]; edge_fallback?: boolean
  }
  gameSession?: {
    seconds: number; active: boolean
    readings: Record<string, Array<{ part?: string; start: number; last: number; charged: boolean }>>
  } | null
  updates?: {
    software: UpdateResult | null
    library: UpdateResult | null
    active: { version: number; count: number; configured: boolean }
    busy: boolean
    cacheError?: string
  }
  devices: Device[]
  minimum: number | null
  settings: Settings
  updated: number
  demo: boolean
  error: string | null
  polling: boolean
  startup: boolean
  iconOverrides?: { tray: number; taskbar: number } | null
  taskbarLight?: boolean | null
  startupPath?: string | null
  startupStatus: "other" | "duplicate" | "broken" | "on" | "off" | "disabled" | "external" | "stale" | "unknown"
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

// F5 refreshes hardware, not the WebView. A held key must not continuously
// invalidate receiver sessions, even after the first scan has finished.
export function refreshShortcut(event: KeyboardEvent) {
  if (event.key !== "F5" || event.defaultPrevented) return
  event.preventDefault()
  // Modified F5 belongs to the configured hotkey, even if it is currently paused.
  if (event.ctrlKey || event.altKey || event.shiftKey || event.metaKey) return
  if (!event.repeat && !event.isComposing && !document.hidden) void action("refresh")
}
