import type { Design, Point, Target } from "./CardStudioLayout.ts"
import { sameDesignData } from "./StudioLayers.ts"

type Contour = {
  id: string
  title: string
  outline?: Point[]
  radius?: number
}

// All vertices are whole percentages, matching the layout reader.
// The compact rows and full popup have much less padding to spare.
const margins = {
  overview: { cutX: 12, cutY: 21, notch: 5, tab: 10, tail: 10, tip: 7 },
  tray:     { cutX: 10, cutY: 19, notch: 3, tab: 5, tail: 7, tip: 5 },
  hover:    { cutX: 8, cutY: 15, notch: 4, tab: 5, tail: 6, tip: 5 },
  popup:    { cutX: 4, cutY: 6, notch: 5, tab: 3, tail: 3, tip: 2 },
}

export function contours(target: Target, design: Design): Contour[] {
  const popup = target === "hover" && design.width != null
  const { cutX, cutY, notch, tab, tail, tip } = margins[popup ? "popup" : target]
  return [
    { id: "rectangle", title: "矩形" },
    { id: "pill", title: "胶囊", radius: 140 },
    { id: "cut", title: "切角卡", outline: [
      [cutX, 0], [100, 0], [100, 100-cutY], [100-cutX, 100], [0, 100], [0, cutY],
    ] },
    { id: "ticket", title: "票券", outline: [
      [0, 0], [100, 0], [100, 31], [100-notch, 50], [100, 69],
      [100, 100], [0, 100], [0, 69], [notch, 50], [0, 31],
    ] },
    { id: "callout", title: "气泡", outline: [
      [0, 0], [100, 0], [100, 100-tail], [57, 100-tail], [50, 100], [43, 100-tail], [0, 100-tail],
    ] },
    { id: "tag", title: "标签卡", outline: [
      [0, 0], [100-tip, 0], [100, 50], [100-tip, 100], [0, 100],
    ] },
    { id: "folder", title: "文件夹", outline: [
      [0, 0], [33, 0], [40, tab], [100, tab], [100, 100], [0, 100],
    ] },
    { id: "image", title: "图片轮廓" },
  ]
}

export function selectedContour(design: Design, options: Contour[]) {
  if (design.mask) return "image"
  if (!design.outline) return design.radius === 140 ? "pill" : "rectangle"
  // Older hand-edited polygons still render, but match no current preset.
  return options.find(c => sameDesignData(c.outline, design.outline))?.id
}

export function applyContour(design: Design, option: Contour): Design {
  // Keep the old outline intact until an actual asset has been picked.
  if (option.id === "image") return design
  const next = { ...design, radius: option.radius ?? 0 }
  delete next.mask
  if (option.outline) next.outline = option.outline.map(([x, y]) => [x, y])
  else delete next.outline
  return next
}
