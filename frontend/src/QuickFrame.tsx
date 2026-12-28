import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from "react"
import { call } from "./model"
import { quickLayout } from "./quickLayout"
import "./quick-view.css"

export type QuickBox = { width: number; height: number; ticket?: number }

type Props = {
  box: QuickBox
  scale: number
  title: ReactNode
  rows: ReactNode[]
  heights: number[]
  empty: ReactNode
}

export function QuickFrame({ box, scale, title, rows, heights, empty }: Props) {
  const ref = useRef<HTMLDivElement>(null)
  const [preview, setPreview] = useState({ width: 0, height: 0 })
  const [index, setIndex] = useState(0)
  const { ticket } = box
  const layout = quickLayout(box.width, box.height, scale, heights)
  const count = layout.pages.length
  const page = index % count
  useEffect(() => {
    if (count < 2) return
    const timer = window.setInterval(() => setIndex(i => (i + 1) % count), 5000)
    return () => window.clearInterval(timer)
  }, [count])
  useLayoutEffect(() => {
    const area = ref.current?.closest(".quick-preview")
    if (!area || ticket !== undefined) return
    const measure = () => setPreview({ width: area.clientWidth, height: area.clientHeight })
    const observer = new ResizeObserver(measure)
    observer.observe(area)
    measure()
    return () => observer.disconnect()
  }, [ticket])
  const zoom = ticket === undefined
    ? Math.min(layout.zoom, preview.width * .9 / layout.width, preview.height * .9 / layout.height)
    : layout.zoom
  const width = Math.ceil(layout.width * zoom)
  const height = Math.ceil(layout.height * zoom)
  useLayoutEffect(() => {
    if (ticket !== undefined) void call("quick_ready", { ticket, width, height })
  }, [ticket, width, height])
  return <div className="quick-display" ref={ref} style={{ width, height }}>
    <div style={{ width: layout.width, height: layout.height, transform: "scale(" + zoom + ")", transformOrigin: "0 0" }}>
      <section className="panel quick-panel" inert>
        <header className="flex items-center gap-2 px-4">
          {title}
          <span className="text-xs text-muted tabular-nums">{count > 1 ? (page + 1) + " / " + count : rows.length}</span>
        </header>
        <div className="flex min-h-0">
          {layout.pages[page].map(({ start, end }) =>
            <div className="hover-list" key={start}>{rows.length ? rows.slice(start, end) : empty}</div>)}
        </div>
      </section>
    </div>
  </div>
}
