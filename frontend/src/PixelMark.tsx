import type { Palette } from "./palettes"
import { createContext } from "react"
import type { Device, Settings } from "./model"
import type { DeviceSymbol } from "./deviceSymbols"
import { currentCharge } from "./motionPolicy"
import { deviceLevels } from "./thresholds"
import devices from "./PixelDevices.json" with { type: "json" }

export const PixelContext = createContext(false)

// Four inks on an integer grid. Each motif is also used at 3× in the sidebar.
const tiles = {
  sprout: [
    "..........#####.",
    ".........#++++#.",
    ".####...#+oo++#.",
    ".#+++#.#++o++#..",
    ".#+oo+#@+@++#...",
    "..#+++@@@###....",
    "...###@#........",
    "......#@#.......",
    "...##########...",
    "...#oo@@@@@@#...",
    "...##########...",
    "....#@@@@@@#....",
    "....#@o@@@@#....",
    ".....######.....",
  ],
  berry: [
    ".......##.......",
    "..###..#+#.###..",
    "...#+++#++#++#..",
    "..###+#++#+###..",
    ".#@@++#++#++@@#.",
    ".#@#@@@##@@@#@#.",
    ".#@@oo@@@@o@@@#.",
    ".#@@o@@o@@@@o@#.",
    "..#@@@@@@o@@@#..",
    "..#@@o@@@@@o@#..",
    "...#@@@@o@@@#...",
    "....#@o@@@@#....",
    ".....#@@@@#.....",
    "......####......",
  ],
  shell: [
    "......####......",
    "....##+oo+##....",
    "..##+@+oo+@+##..",
    ".#o+o@+oo+@o+o#.",
    ".#oo+@+oo+@+oo#.",
    "#+@oo+@oo@+oo@+#",
    "#++@o+@oo@+o@++#",
    "#+++@+@oo@+@+++#",
    ".#+++@+oo+@+++#.",
    "..##++@oo@++##..",
    "....#++oo++#....",
    "....#@+oo+@#....",
    "....#++@@++#....",
    ".....######.....",
  ],
  bloom: [
    "......####......",
    "...###++++###...",
    "...#++o++o++#...",
    "..##++####++##..",
    "..#++#@@@@#++#..",
    "..#++#@o@@#++#..",
    "..##++####++##..",
    "...#+++oo+++#...",
    "...###++++###...",
    "......####..###.",
    "..###..##.##++#.",
    "..#++####@+++##.",
    "...##++###@##...",
    ".....####.......",
    ".......##.......",
  ],
  quartz: [
    "......##........",
    ".....#o+#.......",
    "....#oo++#..#...",
    "....#o+@@#.#o#..",
    ".##.#o+@@##o++#.",
    ".#o##o+@@##+@@#.",
    ".#++#o+@@#o+@@#.",
    ".#o+#o+@@#o+@@#.",
    "..#+#o+@@#+@@#..",
    "..#@+#o+@#+@@#..",
    "...#@#o+@#@@#...",
    "....#@#+@#@#....",
    ".....#@#@@#.....",
    "......####......",
  ],
  cap: [
    "......@@@@......",
    "....@@++++@@....",
    "...@+++++oo+@...",
    "..@+oo++oooo+@..",
    "..@+oo+++oo++@..",
    ".@+++++oo+++++@.",
    ".@+++oooo+++++@.",
    ".@@@@@@@@@@@@@@.",
    "..#...oooo...#..",
    ".....#oooo#.....",
    ".....#oooo#.....",
    "....#oooooo#....",
    "...@##oooo##@...",
    ".@@...@@@@...@@.",
  ],
  fire: [
    ".......@........",
    ".......@@.......",
    "......@+@.......",
    ".....@++@@..@...",
    "....@++++@..@...",
    "....@+++++@@@...",
    "..@.@+++++++@@..",
    "..@@++++o++++@..",
    "..@++++oo+++@@..",
    "...@++oooo++@...",
    "...@@++oo++@@...",
    "....@@++++@@....",
    "..##..@@@@..##..",
    ".@++@######@++@.",
    "..##........##..",
  ],
  ship: [
    ".......@@.......",
    "......@++@......",
    ".....@++++@.....",
    ".....@oooo@.....",
    "....@o@@@@o@....",
    "....@o@..@o@....",
    "....@o@..@o@....",
    "...@@o@@@@o@@...",
    "..@+@oooooo@+@..",
    "..@+@oooooo@+@..",
    "..@++@@@@@@++@..",
    "..@@..++++..@@..",
    ".....++oo++.....",
    "......+oo+......",
    ".......++.......",
  ],
  pad: [
    ".......@@.......",
    "........@@......",
    "........@@......",
    "...@@@@@..@@@...",
    "..@....@@@...@..",
    ".@..+.........@.",
    ".@.+++.....oo.@.",
    ".@..+....++...@.",
    "@.............@.",
    "@....@@@@@@....@",
    "@...@......@...@",
    "@..@........@..@",
    ".@@..........@@.",
  ],
  moon: [
    "......@@@@......",
    "....@@@@@....+..",
    "...@@@o@....+++.",
    "..@@oo@......+..",
    ".@@@@@..........",
    ".@@@o@..........",
    ".@@@o@......+...",
    ".@@@@@..........",
    ".@@@@@@......@@.",
    "..@@@@@@....@@..",
    "...@@@@@@@@@@...",
    "....@@@@@@@@....",
    "..+...@@@@......",
    ".+++............",
    "..+.............",
  ],
} satisfies Record<NonNullable<Palette["pixel"]>["sprite"], string[]>

function paths(rows: string[]) {
  const layers = new Map<string, string>()
  rows.forEach((row, y) => {
    for (const match of row.matchAll(/([#@+oa])\1*/g)) {
      const [run, ink] = match
      const width = run.length
      const top = y + Math.floor((16 - rows.length) / 2)
      layers.set(ink, (layers.get(ink) ?? "") + `M${match.index} ${top}h${width}v1h-${width}z`)
    }
  })
  return [...layers]
}
const sprites = new Map(Object.entries(tiles).map(([key, rows]) => [key, paths(rows)]))
const pixelDevices = new Map(Object.entries(devices).map(([key, rows]) => [key, paths(rows)]))
const deviceInks: Record<string, string> = {
  "#": "var(--foreground)", "@": "var(--meter, var(--accent))", "+": "var(--pixel-highlight)",
  o: "var(--surface)", a: "var(--pixel-body)",
}

// Explicitly designed pixel icons keep the layer's ink even under a
// different theme. Use the same five shades as icons/pixel.rs.
const tintedInks: Record<string, string> = {
  "#": "currentColor", "@": "color-mix(in srgb, currentColor 72%, black)",
  "+": "color-mix(in srgb, currentColor 48%, white)", a: "color-mix(in srgb, currentColor 20%, white)", o: "#ffffff",
}
export function PixelDevice({ kind, size, tinted }: { kind: DeviceSymbol; size: number | string; tinted?: boolean }) {
  const inks = tinted ? tintedInks : deviceInks
  return <svg aria-hidden viewBox="0 0 16 16" width={size} height={size} data-pixel-device={kind}
      shapeRendering="crispEdges">
    {pixelDevices.get(kind)?.map(([key, d]) => <path key={key} d={d} fill={inks[key]} />)}
  </svg>
}

export function PixelMark({ palette }: { palette: Palette }) {
  const pixel = palette.pixel
  if (!pixel) return null
  const inks: Record<string, string> = {
    "#": palette.foreground, "@": palette.accent, "+": pixel.highlight, o: "#fffdf4",
  }
  return <svg className="pixel-mark" viewBox="0 0 16 16" aria-hidden shapeRendering="crispEdges">
    {sprites.get(pixel.sprite)?.map(([key, d]) => <path key={key} d={d} fill={inks[key]} />)}
  </svg>
}

export function PixelScene({ palette, devices, settings }: { palette: Palette; devices: Device[]; settings: Settings }) {
  if (!palette.pixel) return null
  // Show the lowest live percentage in the ground under the sprite. Offline
  // devices, old samples and reported levels must never create a fill value.
  const source = devices.reduce<Device | undefined>((lowest, d) => {
    if (d.pref.hidden || currentCharge(d) == null) return lowest
    return !lowest || d.percent < lowest.percent ? d : lowest
  }, undefined)
  const units = source ? Math.ceil(source.percent / 10) : 0
  const low = source && !source.charging && (source.hardwareLow || source.percent <= deviceLevels(source, settings)[0])
  return <div className="pixel-scene" aria-hidden data-energy={source?.charging ? "charge" : low ? "low" : "idle"}>
    <svg viewBox="0 0 56 32" shapeRendering="crispEdges" preserveAspectRatio="xMidYMax meet">
      <g className="pixel-sky" fill={palette.accent} opacity=".6">
        <path d="M5 12h1v3H5zM4 13h3v1H4zM49 5h1v3h-1zM48 6h3v1h-3zM41 15h1v1h-1zM13 8h1v1h-1z" />
        {palette.dark
          ? <path d="M9 2h1v1H9zM43 1h1v1h-1zM52 13h1v1h-1zM16 15h1v2h-1zM44 10h1v1h-1zM11 18h1v1h-1z"/>
          : <path d="M0 9V7h3V5h2V4h4v1h2v2h2v2zM40 14v-2h2v-2h5v2h2v2z" opacity=".55"/>}
      </g>
      <path fill={palette.accent} opacity=".19" d="M0 20h4v-2h6v2h3v2h5v3h16v-2h4v-2h5v-2h4v-2h5v2h4v13H0z"/>
      <path fill={palette.accent} opacity=".45" d="M0 25h7v2h5v2h4v-3h3v-2h18v2h4v2h5v-2h4v-2h6v8H0z"/>
      <path fill={palette.accent} d="M0 30h13v-2h4v-3h3v-2h16v2h3v3h5v2h12v2H0z"/>
      <path fill={palette.pixel.highlight} d="M9 25h1v3H9zm-1 1h3v1H8zm35-3h1v3h-1zm-1 1h3v1h-3z"/>
      <g transform="translate(20 5)"><g className="pixel-hero">
        <svg width="16" height="16"><PixelMark palette={palette}/></svg>
      </g></g>
      {source && <g transform="translate(13 28)" className="pixel-charge">
        {Array.from({ length: 10 }, (_, i) => <rect key={i} x={i * 3} y={0} width={2} height={2}
          fill={low ? "var(--danger)" : palette.background} opacity={i < units ? 1 : .23} />)}
      </g>}
      {source?.charging && <path className="pixel-bolt" fill={palette.pixel.highlight}
        d="M39 9h3v2h-1v1h2v1h-1v1h-1v1h-1v1h-1v-3h-2v-1h1v-2h1z"/>}
    </svg>
  </div>
}
