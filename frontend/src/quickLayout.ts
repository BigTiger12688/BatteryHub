// Same logical width, header and rows as the tray. Fit the work area without
// scrolling: the hold-to-view window must never capture mouse or wheel input.
export function quickLayout(width: number, height: number, scale: number, heights: number[]) {
  const column = 344
  const header = 54
  const availableW = Math.max(1, width - 24)
  const availableH = Math.max(1, height - 24)
  const tallest = Math.max(62, ...heights)
  const zoom = Math.min(Math.max(80, Math.min(scale, 175)) / 100, availableW / column, availableH / (header + tallest))
  const capacity = Math.max(tallest, Math.floor(availableH / zoom) - header)
  const columns = Math.max(1, Math.min(3, Math.floor(availableW / zoom / column)))
  function pack(limit: number) {
    const groups = [{ start: 0, end: 0, height: heights.length ? 0 : 62 }]
    for (const [index, h] of heights.entries()) {
      let group = groups[groups.length - 1]
      if (group.height + h > limit) {
        group = { start: index, end: index, height: 0 }
        groups.push(group)
      }
      group.height += h
      group.end++
    }
    return groups
  }
  // Balance columns without adding another column or splitting a custom card.
  const count = pack(capacity).length
  let low = tallest, high = capacity
  while (low < high) {
    const mid = Math.floor((low + high) / 2)
    if (pack(mid).length > count) low = mid + 1
    else high = mid
  }
  const groups = pack(high)
  const pages = []
  for (let i = 0; i < groups.length; i += columns) pages.push(groups.slice(i, i + columns))
  return { zoom, pages, width: Math.min(count, columns) * column,
    height: header + Math.max(...groups.map(group => group.height)) }
}
