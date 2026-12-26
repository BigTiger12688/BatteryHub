import themes from "./Palettes.json" with { type: "json" }
import pixelThemes from "./PixelPalettes.json" with { type: "json" }
import type { Settings } from "./model"

export type PaletteSettings = Pick<Settings, "dark" | "theme_dark" | "theme_light">

type Pixel = { sprite: "sprout" | "berry" | "shell" | "bloom" | "quartz" | "cap" | "fire" | "ship" | "pad" | "moon"; highlight: string }

function palette(dark: boolean, name: string, zh: string, background: string, foreground: string, accent: string, pixel?: Pixel) {
  return { id: name.toLowerCase().replaceAll(" ", "-"), name, zh, dark, background, foreground, accent, pixel }
}
export type Palette = ReturnType<typeof palette>

// The 28 original names and RGB triples come from the colour wheel on
// https://ferloom.lol/batteryhub/ (app.js?v=576b7917). Keep themes local so a
// webview never needs the network, even on its first launch.
export const palettes = [
  ...themes.map(theme => palette(theme.dark, theme.name, theme.zh, theme.background,
    theme.foreground, theme.accent)),
  ...pixelThemes.map(theme => palette(theme.dark, theme.name, theme.zh, theme.background,
    theme.foreground, theme.accent, { sprite: theme.sprite as Pixel["sprite"], highlight: theme.highlight })),
]

const byId = new Map(palettes.map(item => [item.id, item]))

export function selectedPalette(settings: PaletteSettings | undefined, dark: boolean): Palette {
  const id = dark ? settings?.theme_dark : settings?.theme_light
  const choice = id && byId.get(id)
  return choice && choice.dark === dark ? choice : byId.get(dark ? "onyx" : "snow")!
}

// A theme includes its brightness. Save both together so an OS theme
// change cannot silently replace an explicit selection.
export function palettePatch(id: string): Partial<PaletteSettings> {
  const choice = byId.get(id)
  if (!choice) return {}
  return choice.dark ? { theme_dark: id, dark: true } : { theme_light: id, dark: false }
}
