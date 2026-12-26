import { useId } from "react"
import { History } from "lucide-react"
import type { Layer } from "./CardStudioLayout"
import { baseGauge, gaugeIntervals, type GaugeStyle } from "./StudioLayers"

const legacy = { ...baseGauge, markers: false }

function point(style: GaugeStyle, radius: number, at: number) {
  const angle = (style.start + style.span * at * (style.reverse ? -1 : 1)) * Math.PI / 180
  return [50 + Math.sin(angle) * radius, 50 - Math.cos(angle) * radius]
}

// Build two paths per layer, even for a densely segmented dial. A single
// SVG arc cannot close a full circle, so divide that case in half.
function ringPath(style: GaugeStyle, radius: number, limit: number) {
  const paths = []
  const sweep = style.reverse ? 0 : 1
  for (const [a,b] of gaugeIntervals(style, style.span === 360)) {
    if (a >= limit) break
    const end = Math.min(b, limit)
    const delta = style.span * (end - a)
    const arc = (at: number, large: boolean) =>
      "A" + radius + " " + radius + " 0 " + Number(large) + " " + sweep + " " + point(style, radius, at).join(" ")
    paths.push("M" + point(style, radius, a).join(" ") +
      (delta >= 360 ? arc(.5, false) + arc(1, false) : arc(end, delta > 180)))
  }
  return paths.join("")
}

function barPath(style: GaugeStyle, w: number, h: number, limit: number) {
  const paths = []
  for (const [a,b] of gaugeIntervals(style, false)) {
    if (a >= limit) break
    const end = Math.min(b, limit)
    const [from, to] = style.reverse ? [1-end,1-a] : [a,end]
    paths.push(style.vertical
      ? "M0 " + ((1-to)*h) + "H" + w + "V" + ((1-from)*h) + "H0Z"
      : "M" + (from*w) + " 0H" + (to*w) + "V" + h + "H" + (from*w) + "Z")
  }
  return paths.join("")
}

function BarMarker({ w, h, vertical, unknown }: { w: number; h: number; vertical: boolean; unknown: boolean }) {
  const a = (vertical ? h : w) / 2, b = (vertical ? w : h) / 2
  const dots = a >= 3*b
  const r = Math.max(.7, dots ? b*.88 : Math.min(a,b)*.2)
  return <g transform={"translate(" + w/2 + " " + h/2 + ") rotate(" + (vertical ? 90 : 0) + ")"}
    opacity={unknown ? .65 : 1} fill="currentColor">
    {dots ? (unknown ? [-1,0,1] : [0]).map(i => <circle key={i} cx={i*a*4/7} cy={0} r={r} />)
      : <path d={unknown ? "M"+(-a*.35)+" 0H"+(a*.35) : "M0 "+(-b*.74)+"V"+(b*.74)}
        stroke="currentColor" strokeWidth={r*2} strokeLinecap="round" />}
  </g>
}

export function StudioGauge({ item, percent, label, hasValueLayer, history }: {
  item: Layer; percent?: number; label: string; hasValueLayer?: boolean; history?: boolean
}) {
  const id = useId()
  const { w,h, size, gauge = legacy } = item
  const track = item.track || "currentColor"
  const opacity = (item.trackOpacity ?? 16) / 100
  const progress = (percent ?? 0) / 100
  const mark = gauge.markers && !progress
  const unknown = percent == null
  if (item.kind === "ring") {
    const stroke = Math.max(1, Math.min(46, size))
    const r = 50 - stroke / 2
    const [x,y] = point(gauge, r, 0)
    return <svg width="100%" height="100%" viewBox="0 0 100 100" aria-hidden data-meter="ring"
      fill="none" strokeWidth={stroke}>
      <title>{label}</title>
      <path stroke={track} opacity={opacity} d={ringPath(gauge, r, 1)} />
      {progress > 0 && <path stroke="currentColor" d={ringPath(gauge, r, progress)} />}
      {history && <History x={39} y={11} width={22} height={22} strokeWidth={2.5} />}
      {mark && !(unknown && hasValueLayer) && (unknown
        ? <path d="M38 50H62" stroke="currentColor" strokeLinecap="round" strokeWidth={6} opacity=".65" />
        : <circle cx={x} cy={y} r={stroke/2} fill="currentColor" />)}
    </svg>
  }
  return <svg width="100%" height="100%" viewBox={"0 0 " + w + " " + h}
    preserveAspectRatio="none" aria-hidden data-meter="bar">
    <title>{label}</title>
    {mark ? <BarMarker w={w} h={h} vertical={gauge.vertical} unknown={unknown} /> : <>
      <defs><clipPath id={id}><rect width={w} height={h} rx={Math.min(w/2,h/2,size)} /></clipPath></defs>
      <g clipPath={"url(#"+id+")"}>
        <path fill={track} opacity={opacity} d={barPath(gauge,w,h,1)} />
        {progress > 0 && <path fill="currentColor" d={barPath(gauge,w,h,progress)} />}
      </g>
    </>}
  </svg>
}
