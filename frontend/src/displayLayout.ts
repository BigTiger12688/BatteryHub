import type { Preference } from "./model"

export type Display = {
  workWidth?: number; workHeight?: number
  monitor: string
  name: string
  number: number
  primary: boolean
  available: boolean
  edge: "left" | "right" | "top" | "bottom" | null
  left: number; top: number; width: number; height: number; dpi: number
}
export type Spot = { dock_position: NonNullable<Preference["dock_position"]>; dock_floating: boolean }
export const matches = (screen: Display, key: string) =>
  screen.monitor.toLowerCase() === key.toLowerCase() || screen.name?.toLowerCase() === key.toLowerCase()

// Physical desktop geometry, including displays above and left of the
// primary. CSS scales all panels together. DPI belongs in the label only.
export function desktopLayout(screens: Display[]) {
  const x = Math.min(...screens.map(s => s.left))
  const y = Math.min(...screens.map(s => s.top))
  const width = Math.max(...screens.map(s => s.left + s.width)) - x
  const height = Math.max(...screens.map(s => s.top + s.height)) - y
  const shortest = Math.min(...screens.map(s => Math.min(s.width, s.height)))
  const minWidth = Math.min(1600, width * 48 / shortest)
  const maxWidth = Math.max(minWidth, Math.min(820, 210 * width / height))
  return {
    frame: { aspectRatio: width + " / " + height, minWidth, maxWidth },
    boxes: screens.map(s => ({
      left: (s.left - x) / width * 100 + "%", top: (s.top - y) / height * 100 + "%",
      width: s.width / width * 100 + "%", height: s.height / height * 100 + "%",
    })),
  }
}

export const inset = 12
export const rail = 22
const clamp = (n: number) => Math.max(0, Math.min(10_000, Math.round(n)))
const fraction = (pos: number, span: number) => clamp(10_000 * (pos - inset) / Math.max(1, span - 2 * inset))
export const vertical = (d: Display) => d.edge === "left" || d.edge === "right"

export function dockAt(screen: Display, along: number): Spot {
  const end = screen.edge === "left" || screen.edge === "top" ? 0 : 10_000
  return {
    dock_position: {
      monitor: screen.monitor,
      x: vertical(screen) ? end : clamp(along),
      y: vertical(screen) ? clamp(along) : end,
    },
    dock_floating: false,
  }
}

export function dropAt(screen: Display, x: number, y: number, w: number, h: number): Spot | undefined {
  if (x < 0 || x >= w || y < 0 || y >= h) return
  const along = vertical(screen) ? fraction(y, h) : fraction(x, w)
  const distance = screen.edge === "left" ? x : screen.edge === "right" ? w - x :
    screen.edge === "top" ? y : h - y
  if (screen.available && distance <= rail) return dockAt(screen, along)
  return {
    dock_position: { monitor: screen.monitor, x: fraction(x, w), y: fraction(y, h) },
    dock_floating: true,
  }
}

export function nudge(screen: Display, from: Spot, key: string, step: number): Spot {
  const {x,y} = from.dock_position
  const dx = key === "ArrowLeft" ? -step : key === "ArrowRight" ? step : 0
  const dy = key === "ArrowUp" ? -step : key === "ArrowDown" ? step : 0
  if (!from.dock_floating) return dockAt(screen, vertical(screen) ? y + dy : x + dx)
  return {
    dock_position: { monitor: screen.monitor, x: clamp(x + dx), y: clamp(y + dy) },
    dock_floating: true,
  }
}
