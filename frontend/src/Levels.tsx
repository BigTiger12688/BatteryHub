import { StyleFiles } from "./StyleFiles"
import { levelFile } from "./styleDocument"
import { useEffect, useRef, useState, type ReactNode } from "react"
import { Button, Card, NumberField, Switch, Tooltip } from "@heroui/react"
import { Eye, Monitor, RotateCcw } from "lucide-react"
import { BatteryCard } from "./BatteryAlert"
import { action, call, type Device, type Preference, type Levels, type Settings } from "./model"
import { t } from "./i18n"
import { stages } from "./thresholds"
import { useDarkMode } from "./useAppTheme"
export { deviceLevels, warningLabel } from "./thresholds"

const initial: Levels = [20, 10, 5]

function rasterSide(length: number) {
  const side = Math.sqrt(length / 4)
  return Number.isInteger(side) && side >= 16 && side <= 128 ? side : 0
}
export type MeterImage = Uint8ClampedArray<ArrayBuffer>

// A WebView2 window may move to another monitor without a resize event.
// Re-arm the resolution query after each change. Share one measurement per
// palette instead of attaching listeners to its individual thumbnails.
function usePixelRatio(track = true) {
  const [ratio, setRatio] = useState(devicePixelRatio)
  useEffect(() => {
    if (!track) return
    const media = matchMedia("(resolution: " + ratio + "dppx)")
    const update = () => setRatio(devicePixelRatio)
    media.addEventListener("change", update)
    window.addEventListener("resize", update)
    update()
    return () => {
      media.removeEventListener("change", update)
      window.removeEventListener("resize", update)
    }
  }, [track, ratio])
  return ratio
}

export const presetSize = 26
export function useMeterSide(cssSize: number) {
  const ratio = usePixelRatio()
  return Math.min(128, Math.max(16, Math.round(cssSize * ratio)))
}

function rasters(bytes: ArrayBuffer, count: number, expected?: number): MeterImage[] {
  const stride = bytes.byteLength / count
  const side = rasterSide(stride)
  if (!side || (expected != null && expected !== side)) throw new Error("Invalid tray preview")
  return Array.from({length: count}, (_, i) => new Uint8ClampedArray(bytes, i * stride, stride))
}

export async function previewMeters(args: {
  levels: Levels; kind?: string; style?: Settings["tray_style"]; color?: string; percent?: number; light: boolean; side: number
}): Promise<MeterImage[]> {
  const bytes = await call<ArrayBuffer>("preview_meters", args)
  return rasters(bytes, args.percent == null ? 3 : 1, args.side)
}

// Keep the shell's physical pixel grid. Double-size samples magnify the
// original icon without a second font render or a smoothing filter.
export function Meter({ pixels, size, scale = 1 }: { pixels?: MeterImage | number[]; size?: number; scale?: 1 | 2 }) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const side = rasterSide(pixels?.length ?? 0) || 16
  // Explorer and the settings window can be on different monitors. Only
  // decorative thumbnails use a fixed CSS size. Actual previews map one
  // shell pixel to one (or two) physical pixels on the current screen.
  const ratio = usePixelRatio(size == null)
  const displayed = size ?? side * scale / ratio
  useEffect(() => {
    const ctx = canvas.current?.getContext("2d")
    if (!ctx) return
    if (pixels?.length === side * side * 4) {
      const bytes = Array.isArray(pixels) ? new Uint8ClampedArray(pixels) : pixels
      ctx.putImageData(new ImageData(bytes, side, side), 0, 0)
    } else ctx.clearRect(0, 0, side, side)
  }, [pixels, side])
  return <canvas ref={canvas} width={side} height={side}
    style={{ width: displayed, height: displayed, imageRendering: scale === 2 ? "pixelated" : "auto" }} aria-hidden />
}

type EditorProps = {
  files?: ReactNode
  levels: Levels
  onChange: (next: Levels) => void
  deviceName: string
  settings: Settings
  deviceKey?: string
  draft?: Preference
  compact?: boolean
  quiet?: boolean
}

export function LevelEditor({ files, levels, onChange, deviceName, settings, deviceKey, draft, compact = false, quiet = false }: EditorProps) {
  const dark = useDarkMode(settings.dark)
  const size = compact ? 28 : 44
  const side = useMeterSide(size)
  const listSide = useMeterSide(28)
  const [images, setImages] = useState<{ large: MeterImage[][]; list: MeterImage[][]; actual?: MeterImage[][] }>()
  const [failed, setFailed] = useState(false)
  const [active, setActive] = useState(0)
  const [full, setFull] = useState(false)
  const select = (i: number) => {
    setFull(false)
    setActive(i)
  }
  const example = {
    name: deviceName,
    preview: t("示例"),
    title: full ? t("已充满") : t(stages[active]),
    stage: full ? "full" as const : (["low", "critical", "emergency"] as const)[active],
    percent: full ? 100 : levels[active],
  }
  const [a, b, c] = levels
  // Snapshots replace objects on every scan. Re-render only when the
  // edited appearance or the sample device actually changes.
  const design = draft ? JSON.stringify(draft) : undefined
  useEffect(() => {
    let ignore = false
    const args = { key: deviceKey, levels: [a,b,c], draft: design ? JSON.parse(design) : undefined }
    const render = async (side?: number) => {
      const bytes = await call<ArrayBuffer>("preview_alert_icons", { ...args, side })
      const data = rasters(bytes, 8, side)
      return [data.slice(0, 4), data.slice(4)]
    }
    // Match each thumbnail to its own output grid; never rescale the
    // taskbar sample or downsample a 44px glyph into the 28px rows.
    void Promise.all([render(side), compact ? undefined : render(),
      side===listSide ? undefined : render(listSide)]).then(([large, actual, list]) => {
      if (ignore) return
      setFailed(false)
      setImages({ large, actual, list:list ?? large })
    }).catch(() => {
      if (!ignore) { setFailed(true); setImages(undefined) }
    })
    return () => { ignore=true }
  }, [a, b, c, deviceKey, design, side, listSide, compact, settings.tray_mode, settings.tray_style, settings.tray_color,
    settings.device_tray_style, settings.device_tray_color])
  const fields = (
    <div className="level-fields">
      {stages.map((label, i) => {
        const min = i === 2 ? 1 : levels[i + 1] + 1
        const max = i === 0 ? 100 : levels[i - 1] - 1
        const start = i === 2 ? 0 : min
        return (
          <div className="level-row" key={label}>
            <Meter size={28} pixels={images?.list[Number(dark)][i]} />
            <div className="level-label">
              <strong>{t(label)}</strong>
              <span>{start === levels[i] ? start + "%" : start + "% – " + levels[i] + "%"}</span>
            </div>
            <NumberField
              aria-label={t(label) + " (%)"}
              minValue={min}
              maxValue={max}
              value={levels[i]}
              className="level-number"
              isWheelDisabled
              onChange={(n) => {
                if (!Number.isInteger(n) || n < min || n > max || n === levels[i]) return
                const next: Levels = [...levels]
                next[i] = n
                select(i)
                onChange(next)
              }}
            >
              <NumberField.Group>
                <NumberField.DecrementButton />
                <NumberField.Input
                  title={t("可设") + " " + min + "% – " + max + "%"}
                  className="min-w-0 flex-1 text-right tabular-nums"
                />
                <span className="text-xs text-muted pr-1" aria-hidden>
                  %
                </span>
                <NumberField.IncrementButton />
              </NumberField.Group>
            </NumberField>
            <Tooltip delay={350}>
              <Button
                className="preview-trigger"
                variant={!full && i === active ? "secondary" : "ghost"}
                size="sm"
                aria-pressed={!full && active === i}
                aria-label={t("查看") + " " + t(label)}
                onPress={() => select(i)}
              >
                <Eye size={15} />
                {!compact && <span>{t("查看")}</span>}
              </Button>
              <Tooltip.Content>{t("查看") + " " + t(label)}</Tooltip.Content>
            </Tooltip>
          </div>
        )
      })}
      {failed && (
        <p role="alert" className="text-sm">
          {t("无法显示托盘图标，请重新打开设置。")}
        </p>
      )}
    </div>
  )
  const preview = (
    <div className="level-preview" aria-live="polite">
      <div className="meter-contrast" aria-label={t("浅色和深色托盘图标")}>
        {["light", "dark"].map((tone, index) => (
          <div key={tone} className={"tray-sample " + tone + "-sample"}>
            <Meter pixels={images?.large[index][full ? 3 : active]} size={size} />
            {!compact && <Meter pixels={images?.actual?.[index][full ? 3 : active]} />}
          </div>
        ))}
      </div>
      {!compact && (
        <div className="alert-examples">
          <div className="mode-buttons">
            <Button size="sm" variant="ghost" aria-pressed={!full} onPress={() => setFull(false)}>
              {t("低电提醒")}
            </Button>
            <Button size="sm" variant="ghost" aria-pressed={full} onPress={() => setFull(true)}>
              {t("已充满")}
            </Button>
          </div>
          <Tooltip delay={300}>
            <Button
              size="sm"
              variant="ghost"
              isIconOnly
              aria-label={t("试发通知")}
              isDisabled={quiet}
              onPress={() => void action("previewAlert", { stage: example.stage, percent: example.percent })}
            >
              <Monitor size={16} />
            </Button>
            <Tooltip.Content>{t("试发通知")}</Tooltip.Content>
          </Tooltip>
        </div>
      )}
      {quiet && <p className="level-note">{t("游戏中不会弹出通知，试发功能已暂停。")}</p>}
      <BatteryCard data={example} />
    </div>
  )
  if (compact)
    return (
      <div className="compact-levels">
        {fields}
        {preview}
      </div>
    )
  return (
    <>
      <Card className="level-card">
        <div className="flex items-center justify-between gap-2">
          <Card.Title className="flex-1">{t("低电量阈值")}</Card.Title>
          {files}
          <Button
            size="sm"
            variant="ghost"
            isDisabled={levels.every((n, i) => n === initial[i])}
            onPress={() => {
              select(0)
              onChange([...initial])
            }}
          >
            <RotateCcw size={14} />
            {t("恢复默认")}
          </Button>
        </div>
        <p className="level-note">{t("从上到下逐档降低。调整后自动保存。")}</p>
        {fields}
      </Card>
      <Card className="level-card">
        <Card.Title>{t("提醒效果")}</Card.Title>

        {preview}
      </Card>
    </>
  )
}

export function LevelSettings({
  save,
  settings,
  device,
  change,
  quiet,
  soundLink,
}: {
  quiet?: boolean
  save: (p:Partial<Settings>)=>Promise<void>
  soundLink: ReactNode
  settings: Settings
  device?: Device
  change: (patch: Partial<Settings>) => void
}) {
  return (
    <>
      <LevelEditor files={<StyleFiles compact kind="levels" data={settings} parse={levelFile} apply={save} />}
        quiet={quiet} settings={settings} levels={settings.levels} onChange={(levels) => change({ levels })}
        deviceName={device?.title ?? t("无线键盘")} deviceKey={device?.key} />
      <Card className="alert-toggle">
        <div>
          <Card.Title>{t("低电量通知")}</Card.Title>
          <p className="level-note">{t("放电时每档提醒一次。关闭后，托盘图标仍随电量变化。")}</p>
          {soundLink}
        </div>
        <Switch
          aria-label={t("低电量通知")}
          isSelected={settings.low_alerts}
          onChange={(low_alerts) => change({ low_alerts })}
        >
          <Switch.Content>
            <Switch.Control>
              <Switch.Thumb />
            </Switch.Control>
          </Switch.Content>
        </Switch>
      </Card>
    </>
  )
}
