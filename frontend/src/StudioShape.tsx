import { localeCode } from "./i18n"
import { baseShape, catalog, turnPoint, type Geometry, type Shape } from "./StudioLayers"

export function shapeLabel(type: Shape = "rect") {
  return localeCode().startsWith("zh") ? catalog[type].zh : catalog[type].en
}

type Props = { geometry?: Geometry; w: number; h: number; radius: number }

export function StudioShape({ geometry: g = baseShape, w, h, radius }: Props) {
  const spec = catalog[g.type]
  const line = Math.min(g.width, Math.min(w, h) * .9)
  const pad = line / 2, width = w - line, height = h - line
  const points = g.type === "custom" && g.vertices || spec.path
  const ink = "currentColor"
  const color = spec.open || g.hollow || !g.stroke ? ink : g.stroke
  const fill = spec.open || g.hollow ? "none" : ink
  const circle = g.type === "circle"
  const r = Math.min(width / 2, height / 2)
  let d = ""
  if (points) {
    for (const p of points) {
      d += !d ? "M" : p.length === 6 ? "C" : p.length === 4 ? "Q" : "L"
      for (let i = 0; i < p.length; i += 2) {
        const [x, y] = turnPoint(p[i], p[i + 1], g.turn)
        d += (pad + x * width / 100) + " " + (pad + y * height / 100) + " "
      }
    }
    if (!spec.open) d += "Z"
  }
  return <svg aria-hidden data-shape={g.type} width="100%" height="100%"
    viewBox={`0 0 ${w} ${h}`} preserveAspectRatio="none"
    fill={fill} fillRule="evenodd" stroke={color} strokeWidth={line} strokeLinecap="round" strokeLinejoin="round">
    {d ? <path d={d} /> : g.type === "rect" ?
      <rect x={pad} y={pad} width={width} height={height} rx={Math.min(radius, r)} /> :
      <ellipse cx={w / 2} cy={h / 2} rx={circle ? r : width / 2} ry={circle ? r : height / 2} />}
  </svg>
}
