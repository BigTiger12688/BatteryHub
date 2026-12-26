// Preserve the full alpha channel, including disconnected areas, holes and
// anti-aliased edges. Only a user-requested solid border is erased in place.
export function contourBounds(pixels: Uint8ClampedArray, width: number, height: number, removeMatte: boolean) {
  if (width < 1 || height < 1 || pixels.length !== width * height * 4) throw "media_invalid"
  if (removeMatte) clearBorder(pixels, width, height)
  let left = width, top = height, right = -1, bottom = -1
  for (let y = 0, i = 3; y < height; y++) {
    for (let x = 0; x < width; x++, i += 4) {
      if (!pixels[i]) continue
      left = Math.min(left, x)
      right = Math.max(right, x)
      top = Math.min(top, y)
      bottom = y
    }
  }
  if (right < 0) throw removeMatte ? "mask_matte" : "mask_empty"
  return { x: left, y: top, width: right - left + 1, height: bottom - top + 1 }
}

function clearBorder(p: Uint8ClampedArray, w: number, h: number) {
  // Require a stable border colour. Never infer an object from a photo
  // with unrelated corners, or erase an isolated area of the same colour.
  const corners = [0, w - 1, w * (h - 1), w * h - 1].map(i => i * 4)
  const distance = (a: number, b: number) => Math.max(
    Math.abs(p[a] - p[b]), Math.abs(p[a + 1] - p[b + 1]), Math.abs(p[a + 2] - p[b + 2]))
  const base = corners.find(a => p[a + 3] >= 240 &&
    corners.filter(b => p[b + 3] >= 240 && distance(a, b) <= 16).length >= 3)
  if (base == null || w < 2 || h < 2) throw "mask_matte"

  const queue = new Uint32Array(w * h)
  let tail = 0
  const visit = (pos: number) => {
    const i = pos * 4
    if (!p[i + 3] || distance(base, i) > 24) return
    p[i + 3] = 0
    queue[tail++] = pos
  }
  for (let x = 0; x < w; x++) { visit(x); visit((h - 1) * w + x) }
  for (let y = 1; y < h - 1; y++) { visit(y * w); visit(y * w + w - 1) }
  for (let i = 0; i < tail; i++) {
    const pos = queue[i]
    if (pos % w) visit(pos - 1)
    if (pos % w !== w - 1) visit(pos + 1)
    if (pos >= w) visit(pos - w)
    if (pos < w * (h - 1)) visit(pos + w)
  }
}
