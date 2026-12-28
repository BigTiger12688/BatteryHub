import { useLayoutEffect, useRef } from "react"
import { t } from "./i18n"
import { cellName, cellReading, cellReporting, cellUnavailable, formatCellStatus, stateLabel } from "./reading"
import type { Layer } from "./CardStudioLayout"
import type { Device } from "./model"

export function hasCellReadings(d: Device) {
  return d.connected && !d.asleep && !d.pendingReading && !!d.batteries?.length &&
    (d.cachedAt == null || d.holding)
}

type Captions = { full: string; brief: string; compact: string }

// A custom layer can follow one named battery or the whole group. Missing
// components must never pick up another battery's reading after a reconnect.
export function cellCaptions(d:Device, item:Layer, percent:boolean):Captions | undefined {
  const name = item.cell
  const view = item.cellView
  const cells = name ? d.batteries?.filter(c=>c.name===name) : d.batteries
  if (name && (!cells?.length || !hasCellReadings(d))) {
    const label = cellName(name,d.kind)
    const text = view === "name" ? label : view ? "—" : label + " —"
    return {full:text,brief:text,compact:text}
  }
  if (!cells?.length || !hasCellReadings(d)) return
  const rows = cells.map(cell => {
    const label = cellName(cell.name,d.kind)
    const valid = cellReporting(cell) && (percent || stateLabel(cell.level))
    const status = formatCellStatus(cell)
    const reading = cellReading(cell, percent || !!stateLabel(cell.level))
    const flag = valid && (cell.full || cell.charging || cell.inferred_full) && reading !== status && status
    const mute = !cellUnavailable(cell) && cell.muted && t("已静音")
    const selected = view === "name" ? label : view === "value" ? reading :
      view === "state" ? [status,mute].filter(Boolean).join(" ") : undefined
    const full = selected ?? [label,reading,flag,mute].filter(Boolean).join(" ")
    return {full,brief:selected ?? label+" "+reading,compact:selected ?? reading}
  })
  const prefix = d.holding && view !== "name" ? t("上次电量")+" " : ""
  return {
    full:prefix + rows.map(r=>r.full).join(" · "),
    brief:prefix + rows.map(r=>r.brief).join(" · "),
    compact:prefix + rows.map(r=>r.compact).join("·"),
  }
}

// Measure the actual user font and the remaining space after a hover label.
// Fall back to shorter captions before shrinking. A percentage is never
// cropped halfway through its digits. Keep full detail for assistive tools.
export function CellLine({ captions:{full,brief,compact}, detail, item }:{
  captions:Captions;detail?:boolean;item:Layer
}) {
  const box = useRef<HTMLSpanElement>(null)
  useLayoutEffect(()=>{
    const outer = box.current
    const line = outer?.firstElementChild as HTMLElement | undefined
    if (!outer || !line) return
    const choices = [...new Set([full,brief,compact])]
    let lastWidth = 0
    function fit() {
      if (!outer || !line) return
      const width = outer.clientWidth
      if (!width || lastWidth === width) return
      lastWidth = width
      for (const text of choices) {
        line.style.fontSize = ""
        if (line.textContent !== text) line.textContent = text
        const natural = line.offsetWidth
        if (natural <= width) return
        // Keep names when the labelled version only needs a small reduction.
        const ratio = width / natural
        if (ratio >= (text === compact ? .75 : .88)) {
          line.style.fontSize = Math.max(.75,ratio-.02)+"em"
          if (line.offsetWidth <= width) return
        }
      }
      line.style.fontSize = ""
      line.textContent = "…"
    }
    fit()
    const observer = new ResizeObserver(fit)
    observer.observe(outer)
    return ()=>observer.disconnect()
  },[full,brief,compact,item.size,item.font,item.bold,detail])
  return <span ref={box} title={full} aria-label={full} className={detail ? "studio-detail-value" : undefined}>
    <span className="studio-cell-text" />
  </span>
}
