import { baseOnly, withRules, type Rule, type Condition } from "./batteryRules.ts"
import {
  cardOnly, clamp, detailKinds, editablePopup, fit, heights, hoverControls, layerLimit, width,
  type Design, type Target,
} from "./CardStudioLayout.ts"
import { fit as fitIcon } from "./IconPresets.ts"
import type { IconLayout } from "./IconLayout"

type DesignRoot<T> = { rules?: Rule<T>[] }
export type Canvas<T> = { layout: T; image?: string | null }
export type Conversion<T> = {
  layout: T
  scaled?: boolean
  skippedControls?: boolean
  overflow?: boolean
  controlsOnly?: boolean
}

// Copy exactly one drawing, including the image belonging to that drawing.
// A user editing a range must never import a sibling range or change its bounds.
export function drawing<T extends DesignRoot<T>>(family: Canvas<T>, index = -1): Canvas<T> {
  const rule = family.layout.rules?.[index]
  return {
    layout: baseOnly(rule?.design ?? family.layout),
    image: (rule ? rule.image : family.image) ?? null,
  }
}

export function newRule<T extends DesignRoot<T>>(family: Canvas<T>, condition: Condition): Rule<T> {
  const { layout, image } = drawing(family)
  return { condition, design: structuredClone(layout), ...(image && { image }) }
}

// Convert each canvas independently. Flags describe all changes including
// those in rules that are not shown in the current example.
export function transfer<T extends DesignRoot<T>>(
  family: Canvas<T>, index: number, all: boolean, convert: (base: T) => Conversion<T>,
): Conversion<T> & Canvas<T> {
  const input = drawing(family, all ? -1 : index)
  const result = convert(input.layout)
  const rules = all ? family.layout.rules?.map(rule => {
    const next = convert(baseOnly(rule.design))
    result.scaled ||= next.scaled
    result.skippedControls ||= next.skippedControls
    result.overflow ||= next.overflow
    result.controlsOnly ||= next.controlsOnly
    return { ...rule, design:next.layout }
  }) : undefined
  return { ...result, layout:withRules(result.layout, rules), image:input.image }
}

// Card contours use relative coordinates. Preserve aspect ratios, including
// when fitting a tall free-size hover window onto a shorter, fixed-width card.
export function transferCard(base: Design, from: Target, to: Target): Conversion<Design> {
  if (from === "hover") base = editablePopup(base)
  if (from === to) return { layout:base }
  // Hover fields add descriptive labels by default. Preserve the source
  // drawing's compact values when moving a short field into a popup.
  if (to === "hover") return { layout:{ ...base, width:width[from],
    items:base.items.map(item=>detailKinds.includes(item.kind) ? {...item,showLabel:false} : item),
  } }
  const skippedControls = from === "hover" && base.items.some(l => hoverControls.includes(l.kind))
  const body = from === "hover" ? cardOnly(base) : base
  const sourceWidth = body.width ?? width[from]
  const targetWidth = width[to]
  const [minHeight, maxHeight] = heights[to]
  const height = clamp(body.height * targetWidth / sourceWidth, minHeight, maxHeight)
  const factor = Math.min(targetWidth / sourceWidth, height / body.height)
  const dx = (targetWidth - sourceWidth * factor) / 2
  const dy = (height - body.height * factor) / 2
  const items = body.items.map(item => fit({
    ...item, x:dx + item.x * factor, y:dy + item.y * factor,
    w:item.w * factor, h:item.h * factor,
    size: item.kind === "ring" ? item.size : clamp(item.size * factor, item.size ? 1 : 0, 64),
    ...(item.geometry?.width && { geometry: { ...item.geometry, width:clamp(item.geometry.width * factor, 1, 32) } }),
    ...(item.chart && { chart: { ...item.chart, width:clamp(item.chart.width * factor, 1, 16) } }),
  }, to, height))
  const layout = { ...body, height, radius:clamp(body.radius * factor,0,140), items }
  delete layout.width
  return { layout, scaled:height !== body.height || sourceWidth !== targetWidth,
    skippedControls, overflow:items.length > layerLimit(to), controlsOnly:skippedControls && items.length === 0 }
}

export function transferIcon(base: IconLayout, fromDock: boolean, dock: boolean, dockHeight: number): Conversion<IconLayout> {
  if (fromDock === dock) return { layout:base }
  // A Windows notification icon has a square source, even on high DPI screens.
  // Fit the whole design, never stretch a device or crop a number.
  const height = dock ? clamp(dockHeight,20,48) : 64
  const width = dock ? Math.max(24, height) : 64
  const scale = Math.min(width/base.width,height/base.height)
  const dx = (width - base.width*scale)/2
  const dy = (height - base.height*scale)/2
  const items = base.items.map(item => fitIcon({width,height},{
    ...item, x:dx+item.x*scale, y:dy+item.y*scale, w:item.w*scale, h:item.h*scale,
    size:clamp(item.size*scale,1,128), radius:clamp(item.radius*scale,0,160),
    ...(item.geometry?.width && { geometry:{...item.geometry, width:clamp(item.geometry.width*scale,1,32)} }),
    ...(item.chart && { chart:{...item.chart, width:clamp(item.chart.width*scale,1,16)} }),
  }))
  return {layout:{ ...base, width, height, items }, scaled:true}
}
