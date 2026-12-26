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
const reference = [
  palette(true, "Black Vanilla", "黑香草", "#090908", "#fff9e9", "#ffe4a9"),
  palette(true, "Umber", "棕褐", "#1c1b19", "#faf8f4", "#efc48e"),
  palette(true, "Graphite", "石墨", "#15181a", "#f5f8f8", "#9ddcbe"),
  palette(true, "Onyx", "黑曜石", "#090909", "#f7f7f7", "#e8e8e8"),
  palette(true, "Slate", "板岩", "#181a22", "#f5f6ff", "#b8bcff"),
  palette(true, "Pine", "松林", "#101a16", "#f1f9f0", "#b3da8c"),
  palette(true, "Ocean", "深海", "#0c1726", "#eff8ff", "#7aceff"),
  palette(true, "Plum", "紫梅", "#211723", "#fcf3fe", "#e4acff"),
  palette(true, "Ember", "余烬", "#201512", "#fff7f2", "#ffab7d"),
  palette(true, "Neon", "霓虹", "#111118", "#f8f8ff", "#8c9aff"),
  palette(true, "Aurora", "极光", "#0b141e", "#f3faff", "#66e3c3"),
  palette(true, "Sunset", "日落", "#201723", "#fff4fa", "#ffaa79"),
  palette(true, "Volt", "电光", "#10120f", "#f5faed", "#c5fc55"),
  palette(true, "Gray", "烟灰", "#26272a", "#f5f5f6", "#c9cdd4"),
  palette(false, "Pearl", "珍珠", "#e9eef5", "#16283d", "#214fae"),
  palette(false, "Linen", "亚麻", "#eee9df", "#30281e", "#884315"),
  palette(false, "Sage", "鼠尾草", "#e4ece6", "#142d20", "#136146"),
  palette(false, "Lilac", "丁香", "#edeaf5", "#2b2140", "#633aa4"),
  palette(false, "Snow", "初雪", "#e9eaec", "#191b20", "#25282f"),
  palette(false, "Vanilla", "香草", "#f4ecd8", "#312819", "#805306"),
  palette(false, "Sakura", "樱花", "#f6e5ec", "#401c30", "#a12764"),
  palette(false, "Lagoon", "浅湾", "#dbeeed", "#102e31", "#006264"),
  palette(false, "Apricot", "杏桃", "#fae6da", "#3f231b", "#a14018"),
  palette(false, "Matcha", "抹茶", "#e7edd8", "#273018", "#49640b"),
  palette(false, "Glacier", "冰川", "#dcecf6", "#142f45", "#055881"),
  palette(false, "Cherry", "樱桃", "#f1e5e3", "#391f24", "#971f34"),
  palette(false, "Prism", "棱镜", "#e8eaf7", "#202544", "#4840a9"),
  palette(false, "Silver", "银砂", "#cfd2d6", "#15181d", "#2f3a4a"),
]

export const palettes = [
  ...reference,
  palette(true, "Carmine", "胭脂", "#290f1b", "#fff3f9", "#ff8cb1"),
  palette(true, "Cobalt", "钴蓝", "#091740", "#f2f5ff", "#89baff"),
  palette(true, "Verdigris", "铜绿", "#04272b", "#effffb", "#65eef3"),
  palette(true, "Saffron", "藏金", "#241c08", "#fffbea", "#ffdc4f"),
  palette(true, "Iris", "鸢尾", "#1b0e38", "#f8f2ff", "#c6a6ff"),
  palette(true, "Magma", "岩浆", "#180e0e", "#fff2ec", "#ff806e"),
  palette(false, "Lemon", "柠檬", "#fbf3bd", "#332a0e", "#7e4505"),
  palette(false, "Mint", "薄荷", "#d7f7e6", "#103527", "#006249"),
  palette(false, "Porcelain", "白瓷", "#f3f4fc", "#221e31", "#304aba"),
  palette(false, "Rosewater", "玫瑰", "#ffecea", "#452327", "#a62a47"),
  palette(false, "Heather", "石楠", "#f7e7fb", "#391942", "#812395"),
  palette(false, "Dune", "沙丘", "#ecdfc9", "#302515", "#6d4425"),
  ...pixelThemes.map(theme => palette(theme.dark, theme.name, theme.zh, theme.background,
    theme.foreground, theme.accent, { sprite: theme.sprite as Pixel["sprite"], highlight: theme.highlight })),
]

const byId = new Map(palettes.map(item => [item.id, item]))

export function selectedPalette(settings: PaletteSettings | undefined, dark: boolean): Palette {
  const id = dark ? settings?.theme_dark : settings?.theme_light
  const choice = id && byId.get(id)
  return choice && choice.dark === dark ? choice : byId.get(dark ? "onyx" : "snow")!
}

// Picking another palette for the active system mode keeps automatic switching.
// Picking the opposite mode opts into it and immediately previews the new colours.
export function palettePatch(id: string, activeDark: boolean): Partial<PaletteSettings> {
  const choice = byId.get(id)
  if (!choice) return {}
  const patch: Partial<PaletteSettings> = choice.dark ? { theme_dark: id } : { theme_light: id }
  if (choice.dark !== activeDark) patch.dark = choice.dark
  return patch
}
