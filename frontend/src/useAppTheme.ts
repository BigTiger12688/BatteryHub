import { useLayoutEffect, useSyncExternalStore } from "react"
import { selectedPalette, type PaletteSettings } from "./palettes"
import "./pixel-theme.css"

const media = matchMedia("(prefers-color-scheme: dark)")
function subscribe(onChange: () => void) {
  media.addEventListener("change", onChange)
  return () => media.removeEventListener("change", onChange)
}
const systemDark = () => media.matches

export function useDarkMode(preference: boolean | null | undefined) {
  const dark = useSyncExternalStore(subscribe, systemDark)
  return preference ?? dark
}

// All HeroUI portals inherit from the same root, including the USB device menu.
// The capture view stays mounted when hidden, so use the active route explicitly.
export function useAppTheme(settings?: PaletteSettings, capture = false) {
  const dark = useDarkMode(settings?.dark)
  const palette = capture ? null : selectedPalette(settings, dark)
  useLayoutEffect(() => {
    const html = document.documentElement
    const mode = palette?.dark === false ? "light" : "dark"
    html.classList.toggle("dark", mode === "dark")
    html.classList.toggle("light", mode === "light")
    html.dataset.theme = mode
    if (palette?.pixel) {
      html.dataset.pixel = palette.pixel.sprite
      html.style.setProperty("--pixel-highlight", palette.pixel.highlight)
    } else {
      delete html.dataset.pixel
      html.style.removeProperty("--pixel-highlight")
    }
    if (palette) {
      html.dataset.palette = palette.id
      html.style.setProperty("--palette-canvas", palette.background)
      html.style.setProperty("--palette-ink", palette.foreground)
      html.style.setProperty("--palette-accent", palette.accent)
    } else {
      delete html.dataset.palette
      html.style.removeProperty("--palette-canvas")
      html.style.removeProperty("--palette-ink")
      html.style.removeProperty("--palette-accent")
    }
  }, [palette])
  return dark
}
