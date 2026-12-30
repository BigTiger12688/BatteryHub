import { useEffect, useLayoutEffect, useMemo, useRef, useState } from "react"
import { Button, Label, Slider } from "@heroui/react"
import { ImagePlus, X } from "lucide-react"
import { t } from "./i18n"
import { usePixelRatio } from "./pixelRatio"

const side = 64
const byteLimit = 5 * 1024 * 1024
const dimensionLimit = 4096
const invalid = "请选择有效的 PNG、JPEG 或 WebP 图片。"
const large = "图片不能超过 5 MiB，宽高均不能超过 4096 像素。"

// Check encoded dimensions before decoding. File extensions and MIME types are
// not trusted. No original file, metadata, path or URL enters device settings.
function dimensions(bytes: DataView): [number, number] | null {
  const length = bytes.byteLength
  const u16 = (i: number) => bytes.getUint16(i)
  const u32 = (i: number) => bytes.getUint32(i)
  if (length < 24) return null
  if (u32(0) === 0x89504e47 && u32(4) === 0x0d0a1a0a && u32(12) === 0x49484452)
    return [u32(16), u32(20)]
  if (u32(0) === 0x52494646 && u32(8) === 0x57454250 && length >= 30) {
    const chunk = u32(12)
    if (chunk === 0x56503858) {
      const le24 = (i: number) => bytes.getUint16(i, true) + 65536 * bytes.getUint8(i + 2)
      return [1 + le24(24), 1 + le24(27)]
    }
    if (chunk === 0x5650384c && bytes.getUint8(20) === 0x2f) {
      const bits = bytes.getUint32(21, true)
      return [1 + (bits & 0x3fff), 1 + ((bits >>> 14) & 0x3fff)]
    }
    if (chunk === 0x56503820)
      return [bytes.getUint16(26, true) & 0x3fff, bytes.getUint16(28, true) & 0x3fff]
  }
  // JPEG frame dimensions can follow EXIF, ICC and application segments.
  if (u16(0) === 0xffd8) {
    let i = 2
    while (i + 9 <= length && bytes.getUint8(i) === 0xff) {
      while (i < length && bytes.getUint8(i) === 0xff) i++
      if (i + 8 > length) break
      const marker = bytes.getUint8(i++)
      if (marker >= 0xc0 && marker <= 0xcf && ![0xc4, 0xc8, 0xcc].includes(marker))
        return [u16(i + 5), u16(i + 3)]
      const size = u16(i)
      if (size < 2 || marker === 0xda || marker === 0xd9) break
      i += size
    }
  }
  return null
}

function paint(context: CanvasRenderingContext2D, image: ImageBitmap, width: number) {
  const target = context.canvas.width
  const ratio = width / Math.max(image.width, image.height)
  const w = Math.max(1, Math.round(image.width * ratio))
  const h = Math.max(1, Math.round(image.height * ratio))
  context.clearRect(0, 0, target, target)
  context.imageSmoothingQuality = "high"
  context.drawImage(image, Math.floor((target - w) / 2), Math.floor((target - h) / 2), w, h)
}

function draw(image: ImageBitmap, width: number) {
  const canvas = document.createElement("canvas")
  canvas.width = canvas.height = side
  const context = canvas.getContext("2d")
  if (!context) return null
  paint(context, image, width)
  const rgba = context.getImageData(0, 0, side, side).data
  if (!rgba.some((byte, i) => i % 4 === 3 && byte !== 0)) return null
  return Array.from(rgba, byte => byte.toString(16).padStart(2, "0")).join("")
}

// Preview from the decoded original. Only the saved icon uses the fixed 64px format.
function CustomIcon({ image, size }: { image: ImageBitmap; size: number }) {
  const ref = useRef<HTMLCanvasElement>(null)
  const target = Math.round(side * usePixelRatio())
  useLayoutEffect(() => {
    const ctx = ref.current?.getContext("2d")
    if (ctx) paint(ctx, image, size * target / side)
  }, [image, size, target])
  return <canvas className="display-image-icon" ref={ref} width={target} height={target}
    style={{ width: side, height: side }} aria-hidden />
}

export function ImageImport({ image, change, disabled, layer }: {
  image?: string | null
  layer?: boolean
  change: (value: string | null) => void
  disabled?: boolean
}) {
  const file = useRef<HTMLInputElement>(null)
  const request = useRef(0)
  const [loading, setLoading] = useState(false)
  const [error, setError] = useState("")
  const [bitmap, setBitmap] = useState<ImageBitmap>()
  const [size, setSize] = useState(56)
  const pixels = useMemo(() => bitmap && draw(bitmap, size), [bitmap, size])
  useEffect(() => () => { request.current++ }, [])
  useEffect(() => () => bitmap?.close(), [bitmap])
  async function load(input: File) {
    const id = ++request.current
    setError("")
    setBitmap(undefined)
    setLoading(true)
    try {
      if (input.size > byteLimit) return setError(large)
      const view = new DataView(await input.arrayBuffer())
      if (request.current !== id) return
      const dims = dimensions(view)
      if (!dims || !dims[0] || !dims[1]) return setError(invalid)
      if (Math.max(...dims) > dimensionLimit) return setError(large)
      const decoded = await createImageBitmap(input)
      if (request.current !== id) return decoded.close()
      if (Math.max(decoded.width, decoded.height) > dimensionLimit) {
        decoded.close()
        return setError(large)
      }
      setSize(56)
      setBitmap(decoded)
    } catch {
      if (request.current === id) setError(invalid)
    } finally {
      if (request.current === id) setLoading(false)
    }
  }
  return <div className="image-import">
    <input ref={file} type="file" hidden accept="image/png,image/jpeg,image/webp" onChange={e => {
      const selected = e.target.files?.[0]
      e.target.value = ""
      if (selected) void load(selected)
    }} />
    <div className="image-actions">
      <Button variant="secondary" size="sm" isDisabled={loading || disabled} onPress={() => file.current?.click()}>
        <ImagePlus size={15} />{t("导入图片")}
      </Button>
      {image && <Button variant="ghost" size="sm" isDisabled={loading || disabled} onPress={() => {
        setBitmap(undefined)
        setError("")
        change(null)
      }}>
        <X size={14} />{t("移除图片")}
      </Button>}
      {!image && <span className="display-caption">PNG / JPEG / WebP · ≤ 5 MiB</span>}
    </div>
    {error && <p className="display-caption" role="alert">{t(error)}</p>}
    {bitmap && <div className="image-adjust">
      <div className="image-transparent">
        {pixels && <CustomIcon image={bitmap} size={size} />}
      </div>
      <Slider className="min-w-0 w-full" minValue={16} maxValue={62} value={size}
        onChange={value => typeof value === "number" && setSize(value)}>
        <Label>{t("图案大小")}</Label><Slider.Output />
        <Slider.Track><Slider.Fill /><Slider.Thumb /></Slider.Track>
      </Slider>
      {!pixels && <p role="alert" className="display-caption">{t("缩放后的图像完全透明，请调大尺寸或更换图片。")}</p>}
      <div className="image-actions">
        <Button size="sm" variant="ghost" onPress={() => setBitmap(undefined)}>{t("取消")}</Button>
        <Button size="sm" isDisabled={!pixels || disabled} onPress={() => {
          if (!pixels) return
          change(pixels)
          setBitmap(undefined)
        }}>{t("确认导入")}</Button>
      </div>
    </div>}
    {image && !bitmap && !layer && <p className="display-caption">{t("低电时显示警示圆点，离线时变淡。选择内置样式、图案或颜色会移除此图片。")}</p>}
  </div>
}
