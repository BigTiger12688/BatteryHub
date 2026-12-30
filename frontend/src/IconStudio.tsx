import { OutlineChoice } from "./DeviceDisplay"
import { useContext, useEffectEvent, useLayoutEffect, useRef, useState, type KeyboardEvent, type PointerEvent } from "react"
import { AlertDialog, Button, Dropdown, Input, Label, ListBox, Modal, Select, Slider, Switch, Tooltip } from "@heroui/react"
import {
  AlignCenter, AlignLeft, AlignRight, ArrowDown, ArrowUp, Bold, CaseSensitive, Check, CircleGauge,
  ChartArea, ChevronDown, Copy, Image as ImageIcon, Layers, Maximize, Minus, Moon, Mouse, PanelBottom, Percent, Redo2,
  RotateCcw, Square, Sun, Trash2, Type, Undo2, ZoomIn, ZoomOut, type LucideIcon,
} from "lucide-react"
import { IconPreview, useIconRaster, type IconLayout, type IconLayer, type IconKind, type PreviewReading } from "./IconLayout"
import { iconReading } from "./reading"
import { BatteryRuleEditor, ruleTitle } from "./BatteryRuleEditor"
import { baseOnly, editVariant, withRules, type Rule } from "./batteryRules"
import {
  clamp, denseGauge, fit, fitToCanvas, fresh, iconColor, iconExample, maxItems, meterFaces, nextId,
  readIconDesign, rotatePresetBar, starter, symbolFaces, trackOpacity, words, type Frame,
} from "./IconPresets"
import { IconCopy } from "./IconCopy"
import { iconDraftFile } from "./iconFile"
import { StyleFiles } from "./StyleFiles"
import { PixelContext } from "./PixelMark"
import { newRule } from "./DesignTransfer"
import { ImageImport } from "./IconImage"
import { ConfirmAction } from "./Feedback"
import { ShapeInspector, ShapeShelf } from "./ShapeTools"
import { ChartTools } from "./ChartTools"
import { GaugeTools } from "./GaugeTools"
import { StudioFontPicker } from "./StudioFontPicker"
import { defaultIconFont } from "./StudioFonts"
import { shapeLabel } from "./StudioShape"
import { changeShape, gaugeBounds, openSpot, sameDesignData, type Shape } from "./StudioLayers"
import { edgeStep, revealLayer, saveShortcut, useDesignDrag } from "./useDesignDrag"
import { useNavigationGuard } from "./NativeNavigation"
import { IconPicker } from "./ProfileEditor"
import { localizeMessage, t } from "./i18n"
import type { Device, Settings } from "./model"
import "./IconStudio.css"

type Props = {
  d: Device
  channelTitle?: string
  sources?: Device[]
  scope?: "device" | "shared" | "single"
  names?: Map<string, string>
  targets?: {
    value: string
    choices: { id: string; label: string }[]
    select: (id: string) => void
    follow?: () => Promise<void>
  }
  dock: boolean
  taskbarLight?: boolean
  deferred: boolean
  settings: Settings
  onClose: () => void
  onSave: (layout: IconLayout, image: string | null) => void | Promise<void>
}
type Draft = { layout: IconLayout; image: string | null }
const hasImage = (layout: IconLayout) => layout.items.some(l => l.kind === "image")
function issue(layout: IconLayout, image?: string | null) {
  if (!image && hasImage(layout)) return t("请为图片图层导入图片，或删除该图层。")
  if (layout.items.some(l => !l.font.trim())) return t("请选择一个有效的字体名称。")
  return layout.items.some(l => l.opacity && (l.kind !== "text" || l.text.trim())) ? "" : t("请添加一个可见图层。")
}
type Drag = {
  x: number; y: number; left: number; top: number
  add?: IconKind; shape?: Shape; move?: IconLayer; edge?: string
}
const labels: Record<IconKind, [LucideIcon, string]> = {
  icon: [Mouse, "设备图案"], reading: [Percent, "电量读数"], bar: [Minus, "进度条"],
  ring: [CircleGauge, "圆形进度"], text: [Type, "文字"], name: [CaseSensitive, "设备名称"],
  image: [ImageIcon, "图片"], shape: [Square, "图形"],
  history: [ChartArea, "历史电量图"],
}
const nameOf = (k: IconKind) => t(labels[k][1])
const tones = [
  ["manual", "固定颜色"], ["adaptive", "随任务栏调亮度"],
  ["foreground", "跟随任务栏文字"], ["contrast", "与下层颜色对比"],
] as const
const panels = [["library", "元素"], ["stack", "图层"], ["properties", "属性"]] as const
const readings = { sample: "示例电量", device: "设备读数", unknown: "暂无读数", offline: "未连接" } as const

function bounds(layout: IconLayout, item: IconLayer) {
  return {
    left: item.x / layout.width * 100 + "%", top: item.y / layout.height * 100 + "%",
    width: item.w / layout.width * 100 + "%", height: item.h / layout.height * 100 + "%",
  }
}

function Tool({ label, icon: Icon, onPress, disabled, active, danger }: {
  label: string; icon: LucideIcon; onPress: () => void; disabled?: boolean; active?: boolean; danger?: boolean
}) {
  return <Tooltip delay={320}>
    <Button size="sm" isIconOnly aria-label={label} isDisabled={disabled} aria-pressed={active}
      variant={danger ? "danger-soft" : active ? "secondary" : "ghost"} onPress={onPress}>
      <Icon size={16} aria-hidden />
    </Button>
    <Tooltip.Content>{label}</Tooltip.Content>
  </Tooltip>
}

function Scale({ label, min, max, value, set }: {
  label: string; min: number; max: number; value: number; set: (value: number) => void
}) {
  return <Slider className="icon-scale" aria-label={label} value={value} minValue={min} maxValue={max}
    onChange={n => typeof n === "number" && set(n)}>
    <Label>{label}</Label><Slider.Output />
    <Slider.Track><Slider.Fill /><Slider.Thumb /></Slider.Track>
  </Slider>
}

// Allow transient empty and partial values while editing multi-digit coordinates.
function Field({ label, short, value, max, min = 0, defer, set }: {
  label: string; short?: string; value: number; min?: number; max: number; defer?: boolean; set: (n: number) => void
}) {
  const [typing, setTyping] = useState<string>()
  return <label className="icon-number">
    <span>{short ?? label}</span>
    <input aria-label={label} type="number" value={typing ?? value} min={min} max={max}
      onChange={e => {
        setTyping(e.target.value)
        if (!defer && e.target.validity.valid && e.target.value !== "") set(+e.target.value)
      }} onBlur={() => {
        const next = typing ? clamp(+typing, min, max) : value
        if (next !== value) set(next)
        setTyping(undefined)
      }}
      onKeyDown={e => { if (e.key === "Enter") e.currentTarget.blur() }} />
  </label>
}

function Color({ label, value, set }: { label: string; value: string; set: (v: string) => void }) {
  return <label className="icon-color">
    <span>{label}</span><code>{value.toUpperCase()}</code>
    <span style={{ background: value }}><input type="color" aria-label={label} value={value}
      onChange={e => set(e.target.value)} /></span>
  </label>
}

function Properties({ item, layout, image, baseIcon, update, picture, d, record }: {
  d: Device; record: boolean
  item: IconLayer; layout: IconLayout; image: string | null; baseIcon: string
  update: (changes: Partial<IconLayer>, merge?: string) => void
  picture: (value: string | null) => void
}) {
  const type = item.kind
  const gauge = type === "bar" || type === "ring"
  return <div className="icon-inspect">
    <div className="icon-measures">
      <Field label="X" value={item.x} max={layout.width - item.w} set={x => update({ x })} />
      <Field label="Y" value={item.y} max={layout.height - item.h} set={y => update({ y })} />
      <Field label={t("宽度")} min={1} max={layout.width - item.x} value={item.w} set={w => update({ w })} />
      <Field label={t("高度")} min={1} max={layout.height - item.y} value={item.h} set={h => update({ h })} />
    </div>
    {type === "reading" && <Switch aria-label={t("显示百分号（%）")} isSelected={item.percent}
      className="w-full" onChange={percent => update({ percent })}>
      <Switch.Content className="w-full min-w-0 justify-between gap-2">
        <span className="min-w-0 wrap-anywhere whitespace-normal">{t("显示百分号（%）")}</span>
        <Switch.Control className="shrink-0"><Switch.Thumb /></Switch.Control>
      </Switch.Content>
    </Switch>}
    {type === "image" && <>
      <ImageImport layer image={image} change={picture} />
      <p>{t("此图标中的图片图层共用一张图片。")}</p>
    </>}
    {type === "icon" && <>
      <IconPicker layer kind={baseIcon} value={item.icon ?? undefined}
        pixel={item.pixel} setPixel={pixel => update({ pixel: pixel || undefined })}
        disabled={false} change={icon => update({ icon: icon ?? null })} />
      {!item.pixel && <OutlineChoice rounded={!!item.roundedIcon} set={roundedIcon => update({ roundedIcon })} />}
      {!item.pixel && <Scale label={t("图标线宽") + " (%)"} min={70} max={150} value={item.iconWeight ?? 100}
        set={weight => update({ iconWeight: weight === 100 ? undefined : weight })} />}
      <div className="icon-fit" role="group" aria-label={t("图案比例")}>
        {([["square", "方形"], ["wide", "横向"], ["stretch", "拉伸"]] as const).map(([id, label]) => {
          const active = (item.iconFit ?? "square") === id
          return <Button key={id} size="sm" variant={active ? "secondary" : "ghost"} aria-pressed={active}
            onPress={() => update({ iconFit: id === "square" ? undefined : id })}>{t(label)}</Button>
        })}
      </div>
    </>}
    {words(type) && <>
      {type === "text" && <label>{t("文字内容")}
        <Input aria-label={t("文字内容")} maxLength={64} value={item.text} onChange={e => update({ text: e.target.value.replace(/\p{Cc}/gu, "") })} />
      </label>}
      <StudioFontPicker value={item.font} reset={defaultIconFont} change={font => update({ font })} />
      <div className="icon-tools">
        <Tool label={t("加粗")} icon={Bold} active={item.bold} onPress={() => update({ bold: !item.bold })} />
        <Tool label={t("左对齐")} icon={AlignLeft} active={item.align === "left"} onPress={() => update({ align: "left" })} />
        <Tool label={t("居中")} icon={AlignCenter} active={item.align === "center"} onPress={() => update({ align: "center" })} />
        <Tool label={t("右对齐")} icon={AlignRight} active={item.align === "right"} onPress={() => update({ align: "right" })} />
      </div>
    </>}
    {(words(type) || type === "ring") && <Scale label={t(type === "ring" ? "线宽" : "字号")}
      value={item.size} min={1} max={128} set={size => update({ size })} />}
    {words(type) && <Switch aria-label={t("文字自动适应图层")} isSelected={!!item.fitText}
      className="w-full" onChange={fitText => update({ fitText })}>
      <Switch.Content className="w-full justify-between">
        <span>{t("文字自动适应图层")}</span>
        <Switch.Control><Switch.Thumb /></Switch.Control>
      </Switch.Content>
    </Switch>}
    {type === "shape" && <ShapeInspector value={item.geometry}
      change={(geometry, merge) => update({ geometry }, merge)} />}
    {item.chart && <ChartTools value={item.chart} native d={d} record={record}
      change={(chart, merge) => update({ chart }, merge)} />}
    {((type === "shape" && (item.geometry?.type ?? "rect") === "rect") || type === "bar") && <Scale label={t("圆角")}
      value={item.radius} min={0} max={160} set={radius => update({ radius })} />}
    {type !== "image" && <>
      <Select aria-label={t("配色方式")} value={item.tone ?? "manual"}
        onChange={key => {
          if (key != null) update({ tone: key === "manual" ? undefined : key as IconLayer["tone"] })
        }}>
        <Label>{t("配色方式")}</Label>
        <Select.Trigger><Select.Value /><Select.Indicator /></Select.Trigger>
        <Select.Popover><ListBox>{tones.map(([id, label]) =>
          <ListBox.Item key={id} id={id} textValue={t(label)}>
            {t(label)}<ListBox.ItemIndicator />
          </ListBox.Item>)}
        </ListBox></Select.Popover>
      </Select>
      {(!item.tone || item.tone === "adaptive") &&
        <Color label={t("图层颜色")} value={item.color} set={color => update({ color })} />}
    </>}
    {gauge && <>
      <GaugeTools value={item.gauge} markers={item.trackAuto} ring={type === "ring"}
        dense={layout.height === 64 && denseGauge(item)}
        change={(g, merge) => update(gaugeBounds(item, g, layout.width, layout.height), merge)} />
      <Switch aria-label={t("轨道跟随任务栏")} isSelected={!!item.trackAuto}
        className="w-full" onChange={trackAuto => update({ trackAuto })}>
        <Switch.Content className="w-full justify-between">
          <span>{t("轨道跟随任务栏")}</span>
          <Switch.Control><Switch.Thumb /></Switch.Control>
        </Switch.Content>
      </Switch>
      {!item.trackAuto && <Color label={t("轨道颜色")} value={item.track} set={track => update({ track })} />}
      <Scale label={t("轨道不透明度")} min={0} max={100} value={trackOpacity(layout, item)}
        set={trackOpacity => update({ trackOpacity })} />
    </>}
    <Scale label={t("不透明度")} min={0} max={100} value={item.opacity} set={opacity => update({ opacity })} />
    {type !== "image" && <Switch aria-label={t("低电时使用警示色")} isSelected={item.warning}
      className="w-full" onChange={warning => update({ warning })}>
      <Switch.Content className="w-full justify-between">
        <span>{t("低电时使用警示色")}</span>
        <Switch.Control><Switch.Thumb /></Switch.Control>
      </Switch.Content>
    </Switch>}
  </div>
}

export function IconStudio({ d, dock, taskbarLight, channelTitle, targets, sources, names, scope="device", settings, deferred, onClose, onSave }: Props) {
  const color = iconColor(d, settings, dock)
  const channel = channelTitle ?? t(dock ? "任务栏图标" : "系统托盘图标")
  const baseIcon = (dock ? d.pref.dock_icon : d.pref.tray_icon) ?? d.pref.display_icon ?? d.icon ?? d.kind
  const pixel = useContext(PixelContext)
  const [draft, setDraft] = useState<Draft>(() => readIconDesign(d, settings, dock, pixel))
  const [chosen, choose] = useState(-1)
  const [selected, selectLayer] = useState<string>()
  const [panel, showPanel] = useState<typeof panels[number][0]>("library")
  const inspector = useRef<HTMLElement>(null)
  function select(id?: string) {
    selectLayer(id)
    if (id) showPanel("properties")
  }
  useLayoutEffect(() => {
    if (inspector.current) inspector.current.scrollTop = 0
  }, [selected])
  const initial = useRef(draft)
  const [confirmClose, setConfirmClose] = useState<{ proceed: () => void; switching: boolean }>()
  const saveButton = useRef<HTMLButtonElement>(null)
  const [percent, setPercent] = useState(76)
  const [reading, setReading] = useState<PreviewReading>("sample")
  const [saving, setSaving] = useState(false)
  const [error, fail] = useState("")
  const [background, setLight] = useState<boolean>()
  const light = background ?? taskbarLight ?? false
  const [raster, onRaster] = useIconRaster()
  const [zoom, setZoom] = useState(1)
  const [preview, setPreview] = useState<IconLayout>()
  const [ghost, setGhost] = useState<{ x: number; y: number; kind: IconKind; shape?: Shape }>()
  const stage = useRef<HTMLDivElement>(null)
  const { drag, begin, cancel: cancelDrag, followScroll } = useDesignDrag<Drag>(() => {
    setPreview(undefined)
    setGhost(undefined)
  })
  const history = useRef({ undo: [] as Draft[], redo: [] as Draft[], last: "", time: 0 })
  const rules = draft.layout.rules ?? []
  const variant = rules[chosen] ? chosen : -1
  const rule = rules[variant]
  const layout = rule?.design ?? baseOnly(draft.layout)
  const image = rule ? rule.image ?? null : draft.image
  const { items, width, height } = layout
  const painting = preview ?? layout
  // A temporary blank family while the user types must not invalidate
  // native preview or hide every other layer in the draft.
  const active = painting.items.every(l => l.font.trim()) ? painting : {
    ...painting, items: painting.items.map(l => l.font.trim() ? l : { ...l, font: defaultIconFont }),
  }
  const index = items.findIndex(l => l.id === selected)
  const item = items[index]
  const hit = active.items.find(l => l.id === selected)
  const full = items.length >= maxItems
  const problem = issue(layout, image) || (rule && issue(draft.layout, draft.image)
    ? ruleTitle() + " · " + issue(draft.layout, draft.image) : "") ||
    rules.map(r => issue(r.design, r.image) && ruleTitle(r.condition) + " · " + issue(r.design, r.image)).find(Boolean)

  // Zoom the work area independently of the Windows-size preview. Keep a
  // selected layer in view without snapping the viewport on each edit.
  function frameLayer(layer?: IconLayer, reveal = false) {
    const art = stage.current, space = art?.parentElement
    if (!art || !space) return
    const x = layer ? (layer.x + layer.w / 2) / width : .5
    // For an oversized layer keep the upper edge and its grip accessible.
    const y = layer ? art.clientHeight * layer.y / height
      + Math.min(art.clientHeight * layer.h / height / 2, space.clientHeight / 2 - 20)
      : art.clientHeight / 2
    space.scrollLeft = art.offsetLeft + art.clientWidth * x - space.clientWidth / 2
    space.scrollTop = art.offsetTop + y - space.clientHeight / 2
    if (reveal) {
      art.focus({ preventScroll: true })
      space.scrollIntoView({ behavior: "instant", block: "nearest", inline: "nearest" })
    }
  }
  const refit = useEffectEvent(() => {
    if (!drag.current) frameLayer(item)
  })
  useLayoutEffect(() => {
    const port = stage.current?.parentElement
    if (!port) return
    refit()
    const observer = new ResizeObserver(refit)
    observer.observe(port)
    return () => observer.disconnect()
  }, [zoom])

  async function persist(write: () => void | Promise<void>, after = onClose) {
    if (saving) return
    setSaving(true)
    fail("")
    try {
      await write()
      after()
    } catch (e) {
      fail(localizeMessage(e))
    } finally {
      setSaving(false)
    }
  }

  async function save(after = onClose) {
    if (problem) return
    await persist(() => onSave(draft.layout, hasImage(draft.layout) ? draft.image : null), after)
  }

  function commit(next: IconLayout, merge = "", picture = image) {
    const nextLayout = editVariant(draft.layout, variant, next, hasImage(next) ? picture : null)
    commitAll(nextLayout, merge && variant + "/" + merge, rule ? draft.image : picture)
  }
  function changeRule(id: number, list = rules) {
    cancelDrag()
    choose(id)
    select(undefined)
    setZoom(1)
    setReading("sample")
    setPercent(iconExample(list[id]?.condition).pct)
    history.current.last = ""
  }
  function changeRules(next: Rule<IconLayout>[], id: number) {
    changeRule(id, next)
    commitAll(withRules(draft.layout, next))
  }
  function commitAll(next: IconLayout, merge = "", picture = draft.image) {
    const h = history.current
    const time = performance.now()
    if (!merge || merge !== h.last || time - h.time > 560) {
      h.undo.push(draft)
      if (h.undo.length > 50) h.undo.shift()
    }
    h.redo = []
    h.last = merge
    h.time = time
    setDraft({ layout: next, image: picture })
  }
  function undo(redo = false) {
    const h = history.current
    const next = (redo ? h.redo : h.undo).pop()
    if (!next) return
    ;(redo ? h.undo : h.redo).push(draft)
    h.last = ""
    setDraft(next)
    const other = next.layout.rules?.[variant]
    if (!other && rule) changeRule(-1)
    else if (!(other?.design ?? next.layout).items.some(l => l.id === selected)) select(undefined)
    stage.current?.focus({ preventScroll: true })
  }
  function update(patch: Partial<IconLayer>, group?: string) {
    const pair = patch.gauge && rotatePresetBar(layout, item, patch.gauge, dock)
    if (pair) return commit(pair)
    const layer = fit(layout, { ...item, ...patch })
    if (sameDesignData(layer, item)) return
    const key = Object.keys(patch)[0]
    const merge = group ? item.id + "/" + group :
      ["bold", "font", "fitText", "align", "percent", "warning", "icon", "pixel", "iconFit", "geometry", "chart", "gauge", "tone", "trackAuto"].includes(key) ? "" : item.id + "/" + key
    commit({ ...layout, items: items.map(l => l.id === selected ? layer : l) }, merge)
  }
  function loadPreset(face?: Settings["tray_style"]) {
    commit(starter(d, settings, dock, color, image, face))
    select(undefined)
    showPanel("stack")
    setZoom(1)
  }
  function copyFrom(next: Draft, all: boolean) {
    changeRule(all ? -1 : variant)
    if (all) commitAll(next.layout, "", next.image)
    else commit(next.layout, "", next.image)
    showPanel("stack")
  }
  function resize(frame: Frame) {
    commit({ ...layout, ...frame, items: items.map(l => fit(frame, l)) })
  }
  function remove() {
    if (!item) return
    commit({ ...layout, items: items.filter(l => l.id !== selected) })
    select(undefined)
    showPanel(items.length > 1 ? "stack" : "library")
    stage.current?.focus({ preventScroll: true })
  }
  function reorder(to: number, duplicate = false) {
    if (!item || (duplicate && full)) return
    const next = items.slice()
    const layer = duplicate ? fit(layout, { ...item, id: nextId(items), x: item.x + 2, y: item.y + 2 }) : item
    if (!duplicate) next.splice(index, 1)
    next.splice(to, 0, layer)
    commit({ ...layout, items: next })
    select(layer.id)
    stage.current?.focus({ preventScroll: true })
  }
  function add(kind: IconKind, x?: number, y?: number, shape?: Shape) {
    const layer = fresh(layout, kind, dock, color)
    if (layer.kind === "icon") layer.roundedIcon = (dock ? settings.dock_rounded_icons : settings.tray_rounded_icons) ?? true
    if (shape) {
      layer.geometry = changeShape(shape)
      layer.radius = 0
      if (shape === "line" || shape === "ellipse" || shape === "wave") {
        layer.w = Math.round(width * .8)
        layer.h = Math.round(layer.h * (shape === "line" ? .35 : .68))
      }
    }
    const fitted = fit(layout, { ...layer, x: (x ?? width / 2) - layer.w / 2, y: (y ?? height / 2) - layer.h / 2 })
    const placed = x == null && y == null ? openSpot(fitted, width, height, items, 2) ?? fitted : fitted
    return { ...layout, items: [...items, placed] }
  }
  function insert(next: IconLayout, reveal = true) {
    if (full) return
    commit(next)
    select(next.items.at(-1)?.id)
    stage.current?.focus({ preventScroll: true })
    if (reveal) frameLayer(next.items.at(-1), true)
  }
  useNavigationGuard((to, next) => {
    if (deferred && to === "device:" + d.key) return
    requestClose(() => { onClose(); next() })
  })
  function close() {
    requestClose(onClose)
  }
  function requestClose(proceed: () => void, switching = false) {
    if (saving || confirmClose) return
    if (drag.current) {
      cancelDrag()
      return
    }
    const old = initial.current
    if (!sameDesignData(old, draft)) setConfirmClose({ proceed, switching })
    else proceed()
  }
  function start(e: PointerEvent, changes: Partial<Drag>) {
    if (!stage.current) return
    const { left, top } = stage.current.getBoundingClientRect()
    if (!begin(e, { x: e.clientX, y: e.clientY, left, top, ...changes }, stage.current)) return
    followScroll(() => move(e, false))
    stage.current.focus({ preventScroll: true })
    if (changes.move) select(changes.move.id)
  }
  // On short displays, reveal the clipped work area before panning its
  // zoomed contents. Don't scroll horizontally under a palette drag.
  function scrollAtEdge(e: PointerEvent, port: HTMLElement, pane: HTMLElement, adding: boolean) {
    const view = port.getBoundingClientRect(), clip = pane.getBoundingClientRect()
    if (adding && (e.clientX < view.left || e.clientX > view.right)) return
    const step = edgeStep(e.clientY, clip.top, clip.bottom)
    const shift = Math.round(step > 0
      ? Math.min(step, Math.max(0, view.bottom - clip.bottom))
      : Math.max(step, Math.min(0, view.top - clip.top)))
    if (shift) {
      pane.scrollTop += shift
      return
    }
    if (adding && (e.clientY < view.top || e.clientY > view.bottom)) return
    const x = edgeStep(e.clientX, view.left, view.left + port.clientWidth)
    const y = edgeStep(e.clientY, view.top, view.top + port.clientHeight)
    if (x || y) port.scrollBy({ left: x, top: y, behavior: "instant" })
  }
  // Pointer events and getBoundingClientRect share logical coordinates.
  // Always derive from the original layer, never a rounded previous frame.
  function move(e: PointerEvent, done: boolean) {
    const g = drag.current
    if (!g || g.id !== e.pointerId) return
    const port = stage.current?.parentElement, pane = port?.closest<HTMLElement>(".icon-body")
    const rect = stage.current?.getBoundingClientRect()
    if (!port || !pane || !rect?.width || !rect.height) return
    const dx = e.clientX - g.x, dy = e.clientY - g.y
    if (!done) followScroll(() => move(e, false), Math.hypot(dx, dy) >= 4
      ? () => scrollAtEdge(e, port, pane, !!g.add) : undefined)
    let next: IconLayout | undefined
    if (g.add) {
      const inside = (r: DOMRect) => e.clientX >= r.left && e.clientX <= r.right && e.clientY >= r.top && e.clientY <= r.bottom
      if (Math.hypot(dx, dy) < 4) {
        if (done) next = add(g.add, undefined, undefined, g.shape)
      } else if (inside(rect) && inside(port.getBoundingClientRect()) && inside(pane.getBoundingClientRect())) {
        next = add(g.add, (e.clientX - rect.left) * width / rect.width, (e.clientY - rect.top) * height / rect.height, g.shape)
      }
      setGhost(next ? undefined : { x: e.clientX + 12, y: e.clientY + 8, kind: g.add, shape: g.shape })
    } else if (g.move) {
      const l = g.move
      const multiplier = e.shiftKey ? 4 : 1
      const x = Math.round((dx + g.left - rect.left) * width / rect.width / multiplier) * multiplier
      const y = Math.round((dy + g.top - rect.top) * height / rect.height / multiplier) * multiplier
      let changed: IconLayer
      if (g.edge) {
        const left = g.edge.includes("w") ? clamp(l.x + x, 0, l.x + l.w - 1) : l.x
        const right = g.edge.includes("e") ? clamp(l.x + l.w + x, l.x + 1, width) : l.x + l.w
        const top = g.edge.includes("n") ? clamp(l.y + y, 0, l.y + l.h - 1) : l.y
        const bottom = g.edge.includes("s") ? clamp(l.y + l.h + y, l.y + 1, height) : l.y + l.h
        changed = { ...l, x: left, y: top, w: right - left, h: bottom - top }
      } else changed = fit(layout, { ...l, x: l.x + x, y: l.y + y })
      next = { ...layout, items: items.map(it => it.id === l.id ? changed : it) }
    }
    if (done) {
      cancelDrag()
      if (next && g.add) insert(next, Math.hypot(dx, dy) < 4)
      else if (next && !sameDesignData(next, layout)) commit(next)
    } else setPreview(next)
  }
  function shortcut(e: KeyboardEvent) {
    // A modal or menu rendered through a portal must never edit the canvas
    // underneath it. Focus returns to the copy button when that modal closes.
    if (!e.currentTarget.contains(e.target as Node)) return true
    const blocked = !!drag.current || saving || !!confirmClose
    if (saveShortcut(e,saveButton,blocked)) return true
    const key = e.key.toLowerCase()
    if (blocked || !e.ctrlKey || (key !== "z" && key !== "y") ||
        (e.target as Element).closest("input,textarea,[role=slider]")) return false
    e.preventDefault()
    undo(key === "y" || e.shiftKey)
    return true
  }
  function keys(e: KeyboardEvent) {
    if (shortcut(e)) return
    if (e.key === "Escape" && drag.current) {
      e.preventDefault()
      e.stopPropagation()
      cancelDrag()
      return
    }
    if (drag.current || (e.target as HTMLElement).closest("input,textarea,[role=slider]")) return
    const key = e.key.toLowerCase()
    if (item) {
      if (key === "delete" || key === "backspace") {
        e.preventDefault()
        remove()
      } else if (e.ctrlKey && key === "d") {
        e.preventDefault()
        reorder(index + 1, true)
      } else if (key.startsWith("arrow") && stage.current?.contains(e.target as Node)) {
        e.preventDefault()
        const step = e.shiftKey ? 4 : 1
        const x = key === "arrowleft" ? -step : key === "arrowright" ? step : 0
        const y = key === "arrowup" ? -step : key === "arrowdown" ? step : 0
        update(e.altKey ? { w: clamp(item.w + x, 1, width - item.x), h: clamp(item.h + y, 1, height - item.y) }
          : { x: item.x + x, y: item.y + y })
        revealLayer(stage)
      }
    }
  }
  const c = rule?.condition
  const {state,band,level,pct} = iconExample(c,reading,percent)
  const sample = { d, dock, layout: active, image, percent: pct, reading: level, light, settings }
  const realWidth = raster?.width ?? (dock ? width : 16)
  const realHeight = raster?.height ?? (dock ? height : 16)
  const ratio = raster?.ratio ?? 1
  const followLabel = t(dock ? "恢复默认外观" : "恢复跟随")
  const readingLabel = t(readings[reading])
  return <Modal>
    <Modal.Backdrop isOpen isDismissable={false} isKeyboardDismissDisabled={saving || !!confirmClose}
      onOpenChange={value => { if (!value && !confirmClose) close() }}>
      <Modal.Container placement="center" size="cover" scroll="inside" className="icon-studio-container">
        <Modal.Dialog className="icon-studio">
          <Modal.Header className="icon-head">
            <div>
              <Modal.Heading>{t("图标设计器")}</Modal.Heading>
              {targets ? <div className="icon-design-target">
                <span>{t("设计对象")}</span>
                <Select aria-label={t("设计对象")} value={targets.value} isDisabled={saving}
                  onChange={id => {
                    if (typeof id === "string" && id !== targets.value) requestClose(() => targets.select(id), true)
                  }}>
                  <Select.Trigger><Select.Value className="truncate" /><Select.Indicator /></Select.Trigger>
                  <Select.Popover><ListBox>
                    {targets.choices.map(({id, label}) =>
                      <ListBox.Item key={id} id={id} textValue={label}>
                        <span className="truncate" title={label}>{label}</span><ListBox.ItemIndicator />
                      </ListBox.Item>)}
                  </ListBox></Select.Popover>
                </Select>
                {targets.follow && <ConfirmAction title={t(dock ? "恢复任务栏默认外观？" : "恢复跟随通用样式？")}
                    accept={followLabel} description={(names?.get(d.key) ?? d.title) + " · " + t(dock
                      ? "将恢复此设备的任务栏图标和默认大小，放弃未保存的修改。位置、托盘和卡片保持不变。"
                      : "将清除此设备的独立托盘图标及未保存的修改。任务栏和卡片保持不变。")}
                    disabled={saving} onConfirm={() => { if (targets.follow) void persist(targets.follow) }}>
                  <Button size="sm" variant="ghost" className="icon-follow" isDisabled={saving}>
                    <RotateCcw size={13} /><span className="truncate" title={followLabel}>{followLabel}</span>
                  </Button>
                </ConfirmAction>}
              </div> : <span><PanelBottom size={14} />{channel}{!channelTitle && " · " + d.title}</span>}
            </div>
            <div className="icon-tools" onKeyDown={shortcut}>
              <Tool label={t("撤销")} icon={Undo2} disabled={saving || !history.current.undo.length} onPress={() => undo()} />
              <Tool label={t("重做")} icon={Redo2} disabled={saving || !history.current.redo.length} onPress={() => undo(true)} />
              <Tool label={t("重置设计")} icon={RotateCcw} disabled={saving} onPress={() => loadPreset()} />
              <StyleFiles kind="icon" editor disabled={saving || !!preview || !!confirmClose}
                data={{ layout: draft.layout, image: hasImage(draft.layout) ? draft.image : null }}
                parse={value => iconDraftFile(value, dock, draft.layout.height)}
                apply={loaded => copyFrom(loaded, true)} />
              <Dropdown>
                <Button size="sm" variant="secondary" isDisabled={saving}>
                  <span title={t("载入预设")}>{t("载入预设")}</span><ChevronDown size={14} aria-hidden />
                </Button>
                <Dropdown.Popover>
                  <Dropdown.Menu aria-label={t("载入预设")} onAction={id => loadPreset(id as Settings["tray_style"])}>
                    {[...symbolFaces, ...meterFaces].map(([id, name]) =>
                      <Dropdown.Item key={id} id={id} textValue={t(name)}><Label>{t(name)}</Label></Dropdown.Item>)}
                  </Dropdown.Menu>
                </Dropdown.Popover>
              </Dropdown>
              <Button variant="ghost" size="sm" isDisabled={saving} onPress={close}><span title={t("取消设计")}>{t("取消设计")}</span></Button>
              <Button ref={saveButton} size="sm" isDisabled={!!problem || saving} isPending={saving} onPress={() => void save()}>
                <Check size={15} /><span title={t(deferred ? "应用到详情" : "保存设计")}>{t(deferred ? "应用到详情" : "保存设计")}</span>
              </Button>
            </div>
          </Modal.Header>
          <BatteryRuleEditor rules={rules} selected={variant} change={changeRule} disabled={saving} onKeyDown={shortcut}
            copy={<IconCopy d={d} dock={dock} settings={settings} devices={sources} names={names} scope={scope}
              draft={draft} saved={initial.current} variant={variant} height={height} percent={pct}
              light={light} reading={level} apply={copyFrom} />}
            add={condition => changeRules([...rules, newRule({layout:draft.layout,
              image:hasImage(draft.layout) ? draft.image : null},condition)], rules.length)}
            edit={condition => changeRules(rules.map((r, i) => i === variant ? { ...r, condition } : r), variant)}
            remove={() => changeRules(rules.filter((_, i) => i !== variant), -1)} />
          {(error || problem) && <div role="alert" className="icon-save-error">{error || problem}</div>}
          <Modal.Body className="icon-body">
            <div className="icon-workspace" data-panel={panel} inert={saving} onKeyDown={keys} onPointerMove={e => move(e, false)}
              onPointerUp={e => move(e, true)} onLostPointerCapture={cancelDrag} onPointerCancel={cancelDrag}>
              <div className="icon-panels" role="group" aria-label={t("编辑工具")}>
                {panels.map(([id, label]) => <Button key={id} size="sm"
                  variant={panel === id ? "secondary" : "ghost"} aria-pressed={panel === id}
                  onPress={() => showPanel(id)}>{t(label)}</Button>)}
              </div>
              <section className="icon-library">
                <h3>{t("添加元素")}</h3>
                <p>{full ? t("最多添加 24 个图层。") : t("拖入画布，或点击添加")}</p>
                <div className="icon-materials">
                  {(Object.keys(labels) as IconKind[]).map(kind => {
                    const Icon = labels[kind][0]
                    return <button key={kind} type="button" data-add={kind} disabled={full}
                      onPointerDown={e => start(e, { add: kind })}
                      onClick={e => { if (e.detail === 0) insert(add(kind)) }}>
                      <Icon size={18} aria-hidden />{nameOf(kind)}
                    </button>
                  })}
                </div>
                <ShapeShelf disabled={full} start={(e, shape) => start(e, { add: "shape", shape })}
                  insert={shape => insert(add("shape", undefined, undefined, shape))} />
              </section>
              <section className="icon-stack">
                <div className="icon-stack-head">
                  <h3><Layers size={14} />{t("图层")} · {items.length}</h3>
                  <Button size="sm" variant="ghost" isDisabled={!items.length}
                    onPress={() => {
                      commit({ ...layout, items: [] })
                      select(undefined)
                      showPanel("library")
                      // The clear button becomes disabled on this render.
                      // Keep Escape and undo routed to the designer.
                      stage.current?.focus({ preventScroll: true })
                    }}>{t("清空画布")}</Button>
                </div>
                <div className="icon-stack-items">
                  {items.map((l, i) => {
                    const Icon = labels[l.kind][0]
                    return <button key={l.id} type="button" data-layer-id={l.id} aria-pressed={l.id === selected}
                      onClick={() => { select(l.id); frameLayer(l, true) }}>
                      <Icon size={15} /><span>{l.kind === "shape" ? shapeLabel(l.geometry?.type) :
                        l.kind === "text" && l.text || nameOf(l.kind)}</span><small>{i + 1}</small>
                    </button>
                  }).reverse()}
                </div>
              </section>
              <section className="icon-space">
                <div className="icon-space-tools">
                  <span><span className="icon-size-prefix">{t("画布")} · </span>{width} × {height}</span>
                  <div className="icon-tools">
                    <Tool label={t("缩小画布预览")} icon={ZoomOut} disabled={zoom === 1} onPress={() => setZoom(zoom / 2)} />
                    <span className="icon-zoom">{zoom}×</span>
                    <Tool label={t("放大画布预览")} icon={ZoomIn} disabled={zoom === 4} onPress={() => setZoom(zoom * 2)} />
                    <Tool label={t("浅色背景")} icon={Sun} active={light} onPress={() => setLight(true)} />
                    <Tool label={t("深色背景")} icon={Moon} active={!light} onPress={() => setLight(false)} />
                  </div>
                </div>
                <div className="icon-stage" data-light={light} onPointerDown={() => select(undefined)}>
                  <div className="icon-studio-art" ref={stage} tabIndex={0} aria-label={t("画布")}
                    style={{ aspectRatio: width + "/" + height, "--icon-ratio": width / height, "--icon-zoom": zoom } as React.CSSProperties}>
                    <IconPreview {...sample} />
                    {active.items.map(l => <button type="button" key={l.id} className="icon-hit" data-layer-kind={l.kind}
                      aria-label={nameOf(l.kind) + " " + l.id} aria-pressed={l.id === selected} style={bounds(active, l)}
                      onPointerDown={e => start(e, { move: l })}
                      onClick={e => { if (e.detail === 0) select(l.id) }}>
                      {l.kind === "image" && !image && <ImageIcon size={24} />}
                    </button>)}
                    {hit && <div className="icon-selection" style={bounds(active, hit)}>
                      {index < items.length - 1 && <span className="icon-grip" title={t("拖动所选图层")}
                        onPointerDown={e => start(e, { move: hit })} />}
                      {["nw", "ne", "sw", "se"].map(edge => <span key={edge} data-corner={edge}
                        onPointerDown={e => start(e, { move: hit, edge })} />)}
                    </div>}
                  </div>
                </div>
                <p>{t("拖动边角缩放，方向键微调，Alt + 方向键调整大小。")}</p>
                <div className="icon-real-caption">
                  <span>{t("原尺寸")}</span>
                  <span>{realWidth} × {realHeight}</span>
                </div>
                <div className="icon-real" data-light={light} title={t("原尺寸")}>
                  <div style={{ width: realWidth / ratio, height: realHeight / ratio }}>
                    <IconPreview {...sample} native onRaster={onRaster} />
                  </div>
                </div>
                <div className="icon-reading-control">
                  {c ? <span>{ruleTitle(c)}</span> : <Dropdown>
                    <Button variant="ghost" size="sm" aria-label={t("预览状态") + " · " + readingLabel}>
                      <span className="truncate" title={readingLabel}>{readingLabel}</span><ChevronDown size={13} />
                    </Button>
                    <Dropdown.Popover>
                      <Dropdown.Menu aria-label={t("预览状态")} onAction={id => setReading(id as PreviewReading)}>
                        {(Object.keys(readings) as PreviewReading[]).filter(id => id !== "device" || d.key).map(id =>
                          <Dropdown.Item key={id} id={id} textValue={t(readings[id])}>
                            <Label>{t(readings[id])}</Label>{id === reading && <Check size={14} aria-hidden />}
                          </Dropdown.Item>)}
                      </Dropdown.Menu>
                    </Dropdown.Popover>
                  </Dropdown>}
                  {(level === "sample" || level === "charging") && (!band || band.min !== band.max) ?
                    <Slider aria-label={t("示例电量")} value={pct} minValue={band?.min ?? 0} maxValue={band?.max ?? 100}
                      onChange={n => typeof n === "number" && setPercent(n)}>
                      <Slider.Track><Slider.Fill /><Slider.Thumb /></Slider.Track>
                    </Slider> : <span className="truncate" title={d.title}>{d.title}</span>}
                  <span>{level === "sample" || level === "charging" || level === "full" ? pct + "%" : level === "device" ? iconReading(d) :
                    level === "offline" ? "×" : level === "unknown" || level === "sleep" ? "—" : ""}</span>
                </div>
              </section>
              <section className="icon-properties" ref={inspector}>
                {dock && <>
                  <h3>{t("画布尺寸")}</h3>
                  <div className="icon-measures">
                    <Field label={t("画布宽度")} short={t("宽度")} value={width} min={24} max={320} defer
                      set={next => resize({ width: next, height })} />
                    <Field label={t("画布高度")} short={t("高度")} value={height} min={20} max={48} defer
                      set={next => resize({ width, height: next })} />
                  </div>
                </>}
                <h3>{t("图层属性")}{item && " · " + nameOf(item.kind)}</h3>
                {!item ? <p>{t("点击图层编辑，或从元素库拖入新内容。")}</p> : <>
                  <div className="icon-tools">
                    <Tool label={t("下移一层")} icon={ArrowDown} disabled={index === 0} onPress={() => reorder(index - 1)} />
                    <Tool label={t("上移一层")} icon={ArrowUp} disabled={index === items.length - 1} onPress={() => reorder(index + 1)} />
                    <Tool label={t("适配画布")} icon={Maximize} disabled={sameDesignData(item, fitToCanvas(layout, item))}
                      onPress={() => update(fitToCanvas(layout, item))} />
                    <Tool label={t("复制图层")} icon={Copy} disabled={full} onPress={() => reorder(index + 1, true)} />
                    <Tool label={t("删除图层")} icon={Trash2} danger onPress={remove} />
                  </div>
                  <Properties key={item.id} layout={layout} item={preview?.items[index] ?? item} image={image} update={update}
                    d={d} record={settings.record}
                    baseIcon={baseIcon} picture={v => commit(layout, "", v)} />
                </>}
              </section>
              {ghost && <div className="icon-ghost" style={{ left: ghost.x, top: ghost.y }}>
                {ghost.shape ? shapeLabel(ghost.shape) : nameOf(ghost.kind)}
              </div>}
            </div>
          </Modal.Body>
          <AlertDialog.Backdrop isOpen={!!confirmClose} onOpenChange={open => { if (!open) setConfirmClose(undefined) }}
            isKeyboardDismissDisabled={false}>
            <AlertDialog.Container>
              <AlertDialog.Dialog className="max-w-md">
                <AlertDialog.Header>
                  <AlertDialog.Heading>{t(confirmClose?.switching ? "切换前保存这份设计？" : "放弃未保存的图标设计？")}</AlertDialog.Heading>
                </AlertDialog.Header>
                <AlertDialog.Body>
                  <p className="text-sm leading-6 text-muted [overflow-wrap:anywhere]">
                    {targets?.choices.find(row => row.id === targets.value)?.label ??
                      (channelTitle ?? d.title + " · " + channel)}
                  </p>
                </AlertDialog.Body>
                <AlertDialog.Footer>
                  <Button slot="close" variant="tertiary">{t("继续编辑")}</Button>
                  <Button variant="danger" onPress={() => confirmClose?.proceed()}>{t("放弃修改")}</Button>
                  {confirmClose?.switching && <Button isDisabled={!!problem || saving} onPress={() => {
                    setConfirmClose(undefined)
                    void save(confirmClose.proceed)
                  }}>{t("保存并切换")}</Button>}
                </AlertDialog.Footer>
              </AlertDialog.Dialog>
            </AlertDialog.Container>
          </AlertDialog.Backdrop>
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  </Modal>
}
