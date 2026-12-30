import { accepts, batteryStates, type Condition, type Rule } from "./batteryRules.ts"
import { transfer, transferIcon } from "./DesignTransfer.ts"
import { deviceSymbol } from "./deviceSymbols.ts"
import type { IconKind, IconLayer, IconLayout } from "./IconLayout"
import { maxItems, words } from "./IconPresets.ts"
import { fontName } from "./StudioFonts.ts"
import { parseChart, parseGauge, parseGeometry, sameDesignData } from "./StudioLayers.ts"

// Match monitor/icon_layout.rs before a file reaches the editor or native preview.
function check(valid: unknown): asserts valid {
  if (!valid) throw new Error()
}

function fields(value: unknown, allowed: readonly string[]) {
  check(value && typeof value === "object" && !Array.isArray(value))
  check(Object.keys(value).every(key => allowed.includes(key)))
}

function integer(value: number, min: number, max: number) {
  return Number.isInteger(value) && value >= min && value <= max
}

export function iconArtwork(value: unknown): string | null {
  if (value == null) return null
  check(typeof value === "string" && value.length === 64 * 64 * 8 && /^[a-f0-9]+$/i.test(value))
  for (let i = 6; i < value.length; i += 8) {
    if (value[i] !== "0" || value[i+1] !== "0") return value.toLowerCase()
  }
  throw new Error()
}

const kinds: IconKind[] = ["icon", "reading", "bar", "ring", "name", "text", "shape", "image", "history"]
const layerFields = [
  "id", "kind", "geometry", "chart", "gauge", "x", "y", "w", "h", "color", "tone", "track", "trackAuto",
  "trackOpacity", "font", "fitText", "size", "bold", "percent", "align", "radius", "opacity", "icon", "pixel",
  "iconFit", "iconWeight", "roundedIcon", "text", "warning",
] satisfies (keyof IconLayer)[]

function layer(item: IconLayer, { width, height }: IconLayout) {
  fields(item, layerFields)
  check(kinds.includes(item.kind) && typeof item.id === "string" && !!item.id.trim() &&
    !/[\p{Cc}\p{Cs}]/u.test(item.id) && new TextEncoder().encode(item.id).length <= 64)
  check(integer(item.w, 1, width) && integer(item.h, 1, height) &&
    integer(item.x, 0, width - item.w) && integer(item.y, 0, height - item.h))
  check(integer(item.size, 1, 128) && integer(item.radius, 0, 160) && integer(item.opacity, 0, 100))
  check(["left", "center", "right"].includes(item.align) && fontName(item.font))
  check(typeof item.text === "string" && !/[\p{Cc}\p{Cs}]/u.test(item.text) && [...item.text].length <= 64)
  check([item.color, item.track].every(c => typeof c === "string" && /^#[a-f0-9]{6}$/i.test(c)))
  check([item.bold, item.percent, item.warning].every(b => typeof b === "boolean"))
  check(item.icon === null || (typeof item.icon === "string" && deviceSymbol(item.icon) === item.icon))
  if (item.pixel !== undefined) check(item.pixel === false || (item.pixel === true && item.kind === "icon"))
  if (item.roundedIcon !== undefined) check(item.kind === "icon" && typeof item.roundedIcon === "boolean")
  if (item.iconWeight !== undefined) check(item.kind === "icon" && integer(item.iconWeight, 70, 150))
  if (item.iconFit !== undefined) check(item.kind === "icon" && ["wide", "stretch"].includes(item.iconFit))
  if (item.fitText !== undefined) check(words(item.kind) && typeof item.fitText === "boolean")
  if (item.tone !== undefined)
    check(item.kind !== "image" && ["foreground", "adaptive", "contrast"].includes(item.tone))
  const gauge = item.kind === "bar" || item.kind === "ring"
  if (item.trackAuto !== undefined) check(gauge && typeof item.trackAuto === "boolean")
  if (item.trackOpacity !== undefined) check(gauge && integer(item.trackOpacity, 0, 100))
  // Studio readers recover malformed settings by normalizing them. Reject
  // changes here so importing never silently edits someone else's artwork.
  if (item.gauge !== undefined) check(gauge && sameDesignData(item.gauge, parseGauge(item.gauge)))
  if (item.geometry !== undefined) check(item.kind === "shape" && sameDesignData(item.geometry, parseGeometry(item.geometry)))
  if (item.kind === "history") check(sameDesignData(item.chart, parseChart(item.chart)))
  else check(item.chart === undefined)
}

function canvas(value: unknown, parentDock?: boolean): IconLayout {
  fields(value, ["version", "width", "height", "items", "rules"])
  const layout = value as IconLayout
  const dock = parentDock ?? layout.height !== 64
  check(layout.version === 1 && (dock
    ? integer(layout.width, 24, 320) && integer(layout.height, 20, 48)
    : layout.width === 64 && layout.height === 64))
  check(Array.isArray(layout.items) && layout.items.length <= maxItems)
  const ids = new Set<string>()
  for (const item of layout.items) {
    layer(item, layout)
    check(!ids.has(item.id))
    ids.add(item.id)
  }
  check(layout.items.some(item => item.opacity && (item.kind !== "text" || item.text.trim())))
  if (layout.rules === undefined) return layout
  check(Array.isArray(layout.rules) && layout.rules.length <= 101 + batteryStates.length)
  check(parentDock === undefined || !layout.rules.length)
  const rules: Rule<IconLayout>[] = []
  for (const rule of layout.rules) {
    fields(rule, ["condition", "design", "image"])
    const c: Condition = rule.condition
    fields(c, c?.kind === "range" ? ["kind", "min", "max"] : ["kind"])
    check(accepts(rules, c))
    const design = canvas(rule.design, dock)
    const image = iconArtwork(rule.image)
    check(design.items.some(l => l.kind === "image") === !!image)
    rules.push({ ...rule, design, ...(image && { image }) })
  }
  return { ...layout, rules }
}

export function iconFile(value: unknown): IconLayout {
  return canvas(value)
}

export function iconDraftFile(value: unknown, dock?: boolean, height = 34) {
  fields(value, ["layout", "image"])
  const draft = value as Record<string, unknown>
  const layout = iconFile(draft.layout)
  const image = iconArtwork(draft.image)
  check(layout.items.some(l => l.kind === "image") === !!image)
  const fromDock = layout.height !== 64
  if (dock === undefined || fromDock === dock) return { layout, image }
  // Use the same fit as "Copy design" on the base and every conditional canvas.
  const converted = transfer({ layout, image }, -1, true, base => transferIcon(base, fromDock, dock, height))
  return { layout: converted.layout, image }
}
