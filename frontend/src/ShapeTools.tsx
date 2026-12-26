import { useRef, useState, type PointerEvent } from "react"
import { Button, Label, Slider } from "@heroui/react"
import { ChevronDown, Minus, Plus, RotateCcw, RotateCw, Shapes } from "lucide-react"
import { localeCode } from "./i18n"
import { useDesignDrag } from "./useDesignDrag"
import {
  baseShape, catalog, changeShape, customVertices, shapeNames, turnPoint,
  type Geometry, type Point, type Shape,
} from "./StudioLayers"
import { shapeLabel, StudioShape } from "./StudioShape"
import "./ShapeTools.css"

const tr = (zh: string, en: string) => localeCode().startsWith("zh") ? zh : en

function Swatch({ type }: { type: Shape }) {
  const w = type === "ellipse" ? 32 : 24
  const h = type === "ellipse" ? 18 : 24
  return <span style={{ aspectRatio: w / h }} aria-hidden>
    <StudioShape geometry={changeShape(type)} w={w} h={h} radius={2} />
  </span>
}

export function ShapeShelf({ disabled, start, insert }: {
  disabled: boolean
  start: (e: PointerEvent, type: Shape) => void
  insert: (type: Shape) => void
}) {
  return <details className="shape-shelf">
    <summary><Shapes size={15} />{tr("图形库", "Shapes")} · {shapeNames.length}<ChevronDown size={14} /></summary>
    <div className="shape-swatches">
      {shapeNames.map(type => <button type="button" key={type} disabled={disabled} data-add-shape={type}
        title={shapeLabel(type)} aria-label={tr("添加", "Add ") + shapeLabel(type)}
        onPointerDown={e => start(e, type)} onClick={e => { if (!e.detail) insert(type) }}>
        <Swatch type={type} />
      </button>)}
    </div>
  </details>
}

type SetGeometry = (value: Geometry, merge?: string) => void
const bound = (v: number) => Math.max(0, Math.min(100, Math.round(v)))

function VertexEditor({ value, change }: { value: Geometry; change: SetGeometry }) {
  const frame = useRef<HTMLDivElement>(null)
  const [active, select] = useState(0)
  const [preview, show] = useState<Point[]>()
  const { drag, begin, cancel, followScroll } = useDesignDrag<{ vertex: number; dx: number; dy: number }>(() => show(undefined))
  const points = value.vertices ?? customVertices
  const index = Math.min(active, points.length - 1)
  function replace(i: number, point: Point) {
    return points.map((p, k) => k === i ? point : p)
  }
  function move(e: PointerEvent, end: boolean) {
    const current = drag.current
    if (!current || e.pointerId !== current.id || !frame.current) return
    const rect = frame.current.getBoundingClientRect()
    const x = bound((e.clientX - current.dx - rect.left) * 100 / rect.width)
    const y = bound((e.clientY - current.dy - rect.top) * 100 / rect.height)
    const vertices = replace(current.vertex, turnPoint(x, y, 4 - value.turn))
    if (end) {
      cancel()
      change({ ...value, vertices })
    } else {
      show(vertices)
      followScroll(() => move(e, false))
    }
  }
  function add() {
    const a = points[index], b = points[(index + 1) % points.length]
    const vertices = points.slice()
    vertices.splice(index + 1, 0, [bound((a[0] + b[0]) / 2), bound((a[1] + b[1]) / 2)])
    change({ ...value, vertices })
    select(index + 1)
  }
  function remove(i: number) {
    if (points.length <= 3) return
    change({ ...value, vertices: points.filter((_, k) => i !== k) })
    select(Math.max(0, i - 1))
  }
  return <div className="shape-vertices">
    <div className="shape-edit-frame" ref={frame} onPointerMove={e => move(e, false)}
      onPointerUp={e => move(e, true)} onPointerCancel={cancel} onLostPointerCapture={cancel}
      onKeyDown={e => {
        if (drag.current) {
          if (e.key === "Escape") cancel()
          e.stopPropagation()
          e.preventDefault()
        }
      }}>
      <StudioShape geometry={{ ...value, vertices: preview ?? points, width: 0, hollow: false }} w={100} h={100} radius={0} />
      {(preview ?? points).map(([px, py], i) => {
        const [x, y] = turnPoint(px, py, value.turn)
        return <button key={i} type="button" aria-label={tr("顶点 ", "Vertex ") + (i + 1)}
          aria-pressed={index === i} style={{ left: x + "%", top: y + "%" }}
          onFocus={() => select(i)}
          onPointerDown={e => {
            const rect = e.currentTarget.getBoundingClientRect()
            const dx = e.clientX - rect.left - rect.width / 2
            const dy = e.clientY - rect.top - rect.height / 2
            if (begin(e, { vertex: i, dx, dy }, frame.current!)) {
              e.currentTarget.focus({ preventScroll: true })
              select(i)
            }
          }}
          onKeyDown={e => {
            if (drag.current) return
            if (e.key === "Delete" || e.key === "Backspace") remove(i)
            else if (e.key.startsWith("Arrow")) {
              const step = e.shiftKey ? 5 : 1
              const a = bound(x + (e.key === "ArrowLeft" ? -step : e.key === "ArrowRight" ? step : 0))
              const b = bound(y + (e.key === "ArrowUp" ? -step : e.key === "ArrowDown" ? step : 0))
              change({ ...value, vertices: replace(i, turnPoint(a, b, 4 - value.turn)) }, "vertex-" + i)
            } else return
            e.stopPropagation()
            e.preventDefault()
          }} />
      })}
    </div>
    <div className="shape-command">
      <span>{tr("顶点", "Vertex")} {index + 1}/{points.length}</span>
      <Button size="sm" variant="ghost" isIconOnly aria-label={tr("增加顶点", "Add vertex")}
        isDisabled={points.length >= 16} onPress={add}><Plus size={15} /></Button>
      <Button size="sm" variant="ghost" isIconOnly aria-label={tr("删除顶点", "Remove vertex")}
        isDisabled={points.length <= 3} onPress={() => remove(index)}><Minus size={15} /></Button>
      <Button size="sm" variant="ghost" isIconOnly aria-label={tr("重置顶点", "Reset vertices")}
        onPress={() => { change({ ...value, vertices: undefined }); select(0) }}><RotateCcw size={15} /></Button>
    </div>
  </div>
}

export function ShapeInspector({ value: g = baseShape, change }: { value?: Geometry; change: SetGeometry }) {
  const line = catalog[g.type].open
  const mode = g.hollow ? "hollow" : g.width ? "both" : "fill"
  const rotate = (step: number) => change({ ...g, turn: (g.turn + step + 4) % 4 })
  return <div className="shape-inspector">
    <div className="shape-command">
      <span>{shapeLabel(g.type)}</span>
      {catalog[g.type].path && <>
        <Button size="sm" variant="ghost" isIconOnly aria-label={tr("向左旋转 90°", "Rotate left 90°")}
          onPress={() => rotate(-1)}><RotateCcw size={15} /></Button>
        <Button size="sm" variant="ghost" isIconOnly aria-label={tr("向右旋转 90°", "Rotate right 90°")}
          onPress={() => rotate(1)}><RotateCw size={15} /></Button>
      </>}
    </div>
    <div className="shape-swatches" role="group" aria-label={tr("形状", "Shape")}>
      {shapeNames.map(type => <button key={type} type="button" aria-pressed={type === g.type} data-shape-choice={type}
        title={shapeLabel(type)} aria-label={shapeLabel(type)} onClick={() => {
          if (type !== g.type) change(changeShape(type, g))
        }}><Swatch type={type} /></button>)}
    </div>
    {g.type === "custom" && <VertexEditor value={g} change={change} />}
    {!line && <div className="shape-mode">
      {([["fill", tr("填充", "Fill")], ["hollow", tr("描边", "Stroke")], ["both", tr("填充和描边", "Both")]] as const)
        .map(([key, label]) => <Button key={key} size="sm" variant={key === mode ? "secondary" : "ghost"}
          aria-pressed={key === mode} onPress={() => {
            if (key === mode) return
            change({ ...g, width: key === "fill" ? 0 : g.width || 2, hollow: key === "hollow",
              stroke: key === "both" && !g.stroke ? "#8b9bb6" : g.stroke })
          }}>{label}</Button>)}
    </div>}
    {g.width > 0 && <Slider className="shape-width" value={g.width} minValue={1} maxValue={32}
      onChange={width => typeof width === "number" && change({ ...g, width }, "stroke-width")}>
      <Label>{tr("线宽", "Stroke width")}</Label><Slider.Output />
      <Slider.Track><Slider.Fill /><Slider.Thumb /></Slider.Track>
    </Slider>}
    {!line && mode === "both" && <label className="shape-command">
      <span>{tr("描边颜色", "Stroke color")}</span>
      <code>{(g.stroke || "#8b9bb6").toUpperCase()}</code>
      <input type="color" value={g.stroke || "#8b9bb6"} aria-label={tr("描边颜色", "Stroke color")}
        onChange={e => change({ ...g, stroke: e.target.value }, "stroke-color")} />
    </label>}
  </div>
}
