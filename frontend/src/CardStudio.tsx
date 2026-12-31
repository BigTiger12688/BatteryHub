import { StyleFiles } from "./StyleFiles"
import { cardFile } from "./styleDocument"
import { useContext, useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type PointerEvent } from "react"
import { createPortal } from "react-dom"
import { AlertDialog, Button, Card, Input, Label, ListBox, Select, Slider, Switch, Tooltip } from "@heroui/react"
import {
  AlignCenter, AlignLeft, AlignRight, ArrowDown, ArrowUp, BatteryCharging, BatteryMedium, Bluetooth,
  Bold, CaseSensitive, Check, CircleGauge, Clock, Copy, Gauge, HeartPulse, Layers, LayoutGrid,
  BatteryFull, BellRing, Mouse, MousePointer2, PanelBottom, PencilRuler, Percent, Plus, Redo2, RotateCcw, Square, Trash2, Type, Undo2,
  AppWindow, ChevronsDownUp, Heading, MoveDiagonal2, Pin, RefreshCw, Settings2, SquareMousePointer,
  ChartArea, ArrowLeftRight, Wifi, Zap, type LucideIcon,
  CircleDot, Ruler, Tag, Scan, Image as ImageIcon, Images, PenTool, Minus,
} from "lucide-react"
import { CardFace } from "./Devices"
import { DividerTools } from "./StudioDecorations"
import { BackgroundImageTool, StudioOutlines, type SurfaceAction } from "./StudioOutlines"
import { chooseMedia, chooseSurfaceImage, mediaMessage, MediaTools, validateSurfaceImages } from "./StudioMedia"
import { CellTools } from "./StudioCellTools"
import { cellName } from "./reading"
import { PixelContext } from "./PixelMark"
import { IconPicker } from "./ProfileEditor"
import { designNames } from "./designNames"
import { ShapeInspector, ShapeShelf } from "./ShapeTools"
import { ChartTools } from "./ChartTools"
import { GaugeTools } from "./GaugeTools"
import { StudioFontPicker } from "./StudioFontPicker"
import type { Source } from "./StudioHistory"
import { shapeLabel } from "./StudioShape"
import { changeShape, gaugeBounds, type Shape } from "./StudioLayers"
import { sampleDevice } from "./StudioSample"
import { DesignCopy, type CopySource } from "./DesignCopy"
import { newRule, transferCard } from "./DesignTransfer"
import { BatteryRuleEditor } from "./BatteryRuleEditor"
import { baseOnly, editVariant, example, withRules, type Rule } from "./batteryRules"
import { edgeStep, revealLayer, saveShortcut, useDesignDrag } from "./useDesignDrag"
import { t, localizeMessage } from "./i18n"
import type { Snapshot } from "./model"
import {
  designs, equal, hasEdits, histories, targets,
  type CardSession, type Draft, type History, type Revision,
} from "./CardStudioSession"
import {
  builtInCard, cardOnly, cardSpot, clamp, decorations, isMedia, detailKinds, devicePair, editablePopup, fit, heights, hoverControls, hoverField,
  hoverTemplate, kinds, layer, layerLimit, layoutByteLimit, popupBounds, position, readLayouts, resizePopup,
  separateLayer, width, writeLayouts,
  type Design, type Kind, type Layer, type Point, type Target,
} from "./CardStudioLayout"
import "./CardStudio.css"

const names: Record<Kind, [LucideIcon, string]> = {
  icon: [Mouse, "图标"], name: [CaseSensitive, "名称"], status: [Wifi, "状态"],
  connection: [Bluetooth, "连接"], reading: [Percent, "电量"],
  bar: [BatteryMedium, "电量条"], ring: [CircleGauge, "电量环"],
  cells: [BatteryCharging, "分电池"], runtime: [Gauge, "续航"],
  health: [HeartPulse, "健康度"], voltage: [Zap, "电压"],
  image: [ImageIcon, "图片"], gif: [Images, "GIF 动图"], svg: [PenTool, "SVG 矢量图"],
  statusLight: [CircleDot, "状态指示灯"], scale: [Ruler, "低电刻度尺"], tag: [Tag, "文字标签"],
  corners: [Scan, "边角框"], divider: [Minus, "分割线"],
  history: [ChartArea, "历史电量图"], historyStats: [ArrowLeftRight, "历史统计"],
  batteryInfo: [BatteryFull, "电池信息"], lowAlert: [BellRing, "低电提醒"],
  updated: [Clock, "更新时间"], text: [Type, "文字"], shape: [Square, "图形"],
  hoverTitle: [Heading, "弹窗标题"], refresh: [RefreshCw, "刷新"],
  pin: [Pin, "固定浮窗"], settings: [Settings2, "设置"],
  inspect: [SquareMousePointer, "设备详情"], open: [AppWindow, "主界面"],
}
const titles: Record<Target, [LucideIcon, string]> = {
  overview: [LayoutGrid, "设备总览"],
  tray: [PanelBottom, "托盘弹窗"],
  hover: [MousePointer2, "悬停详情"],
}
const name = (kind: Kind, target: Target) => target === "hover" && kind === "connection"
  ? t("连接方式") : t(names[kind][1])
const materials = kinds.filter(k => !hoverControls.includes(k) && !decorations.includes(k))
const hoverMaterials = [...materials.filter(k => !detailKinds.includes(k)), ...detailKinds]
function Tool({ title, icon: Icon, run, disabled, active, danger }: {
  title: string; icon: LucideIcon; run: () => void; disabled?: boolean; active?: boolean; danger?: boolean
}) {
  return <Tooltip delay={350}><Button size="sm" isIconOnly aria-label={title} isDisabled={disabled}
    aria-pressed={active} variant={danger ? "danger-soft" : active ? "secondary" : "ghost"} onPress={run}>
    <Icon size={16} aria-hidden />
  </Button><Tooltip.Content>{title}</Tooltip.Content></Tooltip>
}

function Range({ title, value, min, max, set, done, step = 1 }: {
  title: string; value: number; min: number; max: number; set: (value: number) => void
  done?: () => void; step?: number
}) {
  return <Slider className="studio-slider" value={value} minValue={min} maxValue={max} step={step}
    onChange={n => typeof n === "number" && set(n)} onChangeEnd={done}>
    <Label>{title}</Label><Slider.Output />
    <Slider.Track><Slider.Fill /><Slider.Thumb /></Slider.Track>
  </Slider>
}

function Paint({ title, value, set }: { title: string; value: string; set: (s: string) => void }) {
  return <div className="studio-paint">
    <label>
      <input type="color" aria-label={title} value={value || "#4285d4"} onChange={e => set(e.target.value)} />
      <span style={{ background: value || undefined }} aria-hidden>{!value && <Plus size={14} />}</span>
      {title}
    </label>
    {value && <Tool title={t("恢复自动配色")} icon={RotateCcw} run={() => set("")} />}
  </div>
}

function PopupDimensions({ design, scale, setScale, update }: {
  design: Design; scale: boolean; setScale: (value: boolean) => void
  update: (design: Design, merge?: string) => void
}) {
  // Always calculate an input gesture from its initial layout. Typing a new
  // width through intermediate values must not repeatedly shrink the artwork.
  const original = useRef<Design | null>(null)
  const [draft, setDraft] = useState<{ axis: "width" | "height"; text: string }>()
  function change(axis: "width" | "height", value: number) {
    const base = original.current ??= design
    const [min, max] = popupBounds[axis]
    if (value < min || value > max || !Number.isFinite(value)) return
    update(resizePopup(base, axis === "width" ? value : base.width!, axis === "height" ? value : base.height, scale), axis)
  }
  function finish() {
    original.current = null
    setDraft(undefined)
  }
  return <div className="studio-dimensions">
    {(["width", "height"] as const).map(axis => {
      const label = axis === "width" ? t("弹窗宽度") : t("弹窗高度")
      const [min, max] = popupBounds[axis]
      const value = design[axis]!
      return <div className="studio-axis" key={axis}>
        <Slider className="studio-slider" value={value} minValue={min} maxValue={max}
          onChange={v => typeof v === "number" && change(axis, v)} onChangeEnd={finish}>
          <Label>{label}</Label>
          <Slider.Track><Slider.Fill /><Slider.Thumb /></Slider.Track>
        </Slider>
        <Input aria-label={label} type="number" inputMode="numeric" min={min} max={max} step={1}
          value={draft?.axis === axis ? draft.text : value} onFocus={e => e.target.select()}
          onChange={e => {
            setDraft({ axis, text: e.target.value })
            change(axis, e.target.valueAsNumber)
          }}
          onBlur={e => {
            if (e.target.value) change(axis, clamp(e.target.valueAsNumber, min, max))
            finish()
          }}
          onKeyDown={e => { if (e.key === "Enter") e.currentTarget.blur() }} />
      </div>
    })}
    <Switch className="studio-label" isSelected={scale} onChange={setScale}>
      <Switch.Content className="w-full justify-between">
        <span>{t("同步缩放图层")}</span>
        <Switch.Control><Switch.Thumb /></Switch.Control>
      </Switch.Content>
    </Switch>
  </div>
}

function Inspector({ design, separated, index, target, update, select, scale, setScale, source, replaceMedia, surfaceImage, surfaceError }: {
  surfaceImage: (action: SurfaceAction) => void
  surfaceError: string
  replaceMedia: () => void
  source: Source
  separated?: Design
  design: Design; index: number; target: Target
  update: (design: Design, merge?: string) => void
  select: (index: number) => void
  scale: boolean; setScale: (value: boolean) => void
}) {
  const item = design.items[index]
  const items = design.items.slice()
  const resizing = useRef<Layer[] | null>(null)
  function edit(patch: Partial<Layer>, merge?: string) {
    items[index] = fit({ ...item, ...patch }, target, design.height, design.width)
    const key = Object.keys(patch)[0]
    update({ ...design, items }, merge ? index + merge : ["size", "opacity", "text", "color"].includes(key) ? index + key : "")
  }
  const outline = design.outline
  function reorder(to: number, copy = false) {
    if (!copy) items.splice(index, 1)
    items.splice(to, 0, copy ? fit({ ...item, x: item.x + 10, y: item.y + 10 }, target, design.height, design.width) : item)
    update({ ...design, items })
    select(to)
  }
  const typography = item && !isMedia(item.kind) && !["icon", "bar", "ring", "shape", "history", "statusLight", "scale", "corners", "divider"].includes(item.kind)
  const layerTitle = (layer: Layer, i: number) => (i + 1) + " · " +
    (layer.kind === "shape" ? shapeLabel(layer.geometry?.type) : layer.text || name(layer.kind, target)) +
    (layer.cell ? " · " + cellName(layer.cell,source.d.kind) : "")
  return (
    <aside className="studio-inspector">
      <div className="studio-line studio-layer-choice">
        <Button size="sm" variant={item ? "ghost" : "secondary"} onPress={() => select(-1)}>
          <PencilRuler size={15} />{t("卡片")}
        </Button>
        <Select className="studio-layers" aria-label={t("图层")}
          placeholder={t("图层") + " · " + items.length} isDisabled={!items.length}
          value={item ? String(index) : null} onChange={key => key != null && select(Number(key))}>
          <Select.Trigger className="w-full">
            {!item && <Layers size={14} aria-hidden />}<Select.Value /><Select.Indicator />
          </Select.Trigger>
          <Select.Popover className="studio-layer-options">
            <ListBox>
              {items.map((l, i) => {
                const label = layerTitle(l, i)
                return <ListBox.Item key={i} id={String(i)} textValue={label}>
                  <span className="min-w-0 wrap-anywhere" title={label}>{label}</span><ListBox.ItemIndicator />
                </ListBox.Item>
              }).reverse()}
            </ListBox>
          </Select.Popover>
        </Select>
      </div>
      {!item ? <>
        {target === "hover" && <PopupDimensions design={design} update={update} scale={scale} setScale={setScale} />}
        <StudioOutlines design={design} target={target} update={update} pick={surfaceImage} />
        {!outline && !design.mask &&
          <Range title={t("圆角")} min={0} max={140} value={design.radius}
            set={radius => update({ ...design, radius }, "radius")} />}
        {target !== "hover" && <Range title={t("高度")} min={heights[target][0]} max={heights[target][1]}
          value={design.height} set={height => {
            // Dragging the track back and forth must not permanently pile
            // layers against the bottom edge at the smallest height visited.
            resizing.current ??= items
            update({ ...design, height, items: resizing.current.map(l => fit(l, target, height)) }, "height")
          }} done={() => { resizing.current = null }} />}
        <BackgroundImageTool design={design} update={update} pick={surfaceImage} />
        {surfaceError && <p role="alert" className="text-danger">{surfaceError}</p>}
        {!design.mask?.background && <>
          <Paint title={t("背景")} value={design.background}
            set={background => update({ ...design, background }, "background")} />
          <Paint title={t("渐变终点")} value={design.gradient}
            set={gradient => update({ ...design, gradient }, "gradient")} />
        </>}
        <Paint title={t("前景")} value={design.ink} set={ink => update({ ...design, ink }, "ink")} />
      </> : <>
        <div className="studio-line">
          <Tool title={t("下移一层")} icon={ArrowDown} disabled={index === 0} run={() => reorder(index - 1)} />
          <Tool title={t("上移一层")} icon={ArrowUp} disabled={index === items.length - 1} run={() => reorder(index + 1)} />
          <Tool title={t("复制图层")} icon={Copy} disabled={items.length >= layerLimit(target)} run={() => reorder(index + 1, true)} />
          <Tool title={t("删除图层")} icon={Trash2} danger run={() => {
            items.splice(index, 1)
            update({ ...design, items })
            select(-1)
          }} />
        </div>
        {separated && <Button className="studio-separate" size="sm" variant="secondary" onPress={() => {
          update(separated)
          select(index)
        }}>
          {separated.height > design.height
            ? t("移至底部并增高") + " +" + (separated.height - design.height)
            : t("移至空位")}
        </Button>}
        {isMedia(item.kind) && <MediaTools item={item} patch={edit} replace={replaceMedia} />}
        {item.kind === "divider" && <DividerTools item={item} patch={edit} />}
        {(item.kind === "text" || item.kind === "tag") && <Input aria-label={t("文字内容")} maxLength={96} value={item.text}
          onChange={e => edit({ text: e.target.value })} />}
        {item.kind === "tag" && <Paint title={t("标签背景")} value={item.track ?? ""}
          set={track => edit({track:track || undefined}, "track")} />}
        {item.kind === "cells" && <CellTools item={item} d={source.d} edit={edit}
          capacity={layerLimit(target)-items.length+1} split={layers=>{
            items.splice(index,1,...layers)
            update({...design,items})
            select(index)
          }} />}
        {item.kind === "icon" && <>
          <IconPicker layer value={item.icon} kind={source.d.pref.display_icon ?? source.d.icon ?? source.d.kind}
            pixel={item.pixel} setPixel={pixel => edit({ pixel: pixel || undefined })}
            disabled={false} change={icon => edit({ icon })} />
          {!item.pixel && <Range title={t("图标线宽")} value={item.stroke ?? 1.75} min={.75} max={4} step={.25}
            set={stroke => edit({ stroke }, "stroke")} />}
        </>}
        {item.chart && <ChartTools value={item.chart} {...source}
          metric={item.metric} selectMetric={item.kind === "historyStats" ? metric => edit({ metric }) : undefined}
          change={(chart, merge) => edit({ chart }, merge)} />}
        {hoverControls.includes(item.kind) && <>
          <div className="studio-line studio-control-mode">
            {([
              [t("图标"), true, false], [t("图文"), true, true], [t("文字"), false, true],
            ] as const).map(([label, showIcon, showLabel]) => {
              const active = showIcon === (item.showIcon !== false) && showLabel === (item.showLabel !== false)
              return <Button key={label} size="sm" variant={active ? "secondary" : "ghost"} aria-pressed={active}
                onPress={() => edit({ showIcon, showLabel, w: !showLabel || item.w > 48 ? item.w : showIcon ? 100 : 76 })}>
                {label}
              </Button>
            })}
          </div>
          {item.showLabel !== false && <Input aria-label={t("自定义标题")}
            placeholder={t("使用默认文字")} maxLength={96} value={item.text}
            onChange={e => edit({ text: e.target.value })} />}
          {item.kind === "hoverTitle" && <p>{t("在弹窗上拖动此标题可移动窗口。")}</p>}
        </>}
        {target === "hover" && (detailKinds.includes(item.kind) || item.kind === "history") && (
          <Switch className="studio-label" aria-label={t("显示标签")}
            isSelected={item.kind === "history" ? item.showLabel === true : item.showLabel !== false}
            onChange={showLabel => edit({ showLabel })}>
            <Switch.Content className="w-full justify-between">
              <span>{t("显示标签")}</span>
              <Switch.Control><Switch.Thumb /></Switch.Control>
            </Switch.Content>
          </Switch>
        )}
        {typography && <StudioFontPicker key={index} value={item.font}
          change={font => edit({ font: font || undefined })} />}
        {typography && <div className="studio-line">
          <Tool title={t("加粗")} icon={Bold} active={item.bold} run={() => edit({ bold: !item.bold })} />
          <Tool title={t("左对齐")} icon={AlignLeft} active={item.align === "left"} run={() => edit({ align: "left" })} />
          <Tool title={t("居中")} icon={AlignCenter} active={item.align === "center"} run={() => edit({ align: "center" })} />
          <Tool title={t("右对齐")} icon={AlignRight} active={item.align === "right"} run={() => edit({ align: "right" })} />
        </div>}
        {item.kind === "shape" && <ShapeInspector key={index} value={item.geometry}
          change={(geometry, merge) => edit({ geometry }, merge)} />}
        {(item.kind === "bar" || item.kind === "ring") && <>
          <GaugeTools value={item.gauge} ring={item.kind === "ring"}
            change={(g, merge) => edit(gaugeBounds(item, g, design.width ?? width[target], design.height), merge)} />
          <Paint title={t("轨道颜色")} value={item.track ?? ""} set={track => edit({ track: track || undefined }, "track")} />
          <Range title={t("轨道不透明度")} min={0} max={100} value={item.trackOpacity ?? 16}
            set={trackOpacity => edit({ trackOpacity }, "trackOpacity")} />
        </>}
        {!isMedia(item.kind) && item.kind !== "scale" && item.kind !== "statusLight" && item.kind !== "icon" && item.kind !== "history" && (item.kind !== "shape" || (item.geometry?.type ?? "rect") === "rect") &&
          <Range title={hoverControls.includes(item.kind) ? t("图标与字号") : typography ? t("字号") :
          item.kind === "corners" ? t("边框粗细") : item.kind === "divider" ? t("线宽") : item.kind === "ring" ? t("环宽") : t("圆角")}
          min={typography ? 8 : item.kind === "ring" || item.kind === "divider" || item.kind === "corners" ? 1 : 0} max={item.kind === "ring" ? 46 : item.kind === "corners" ? 12 : 64}
          value={item.size} set={size => edit(typography ? { size, h: Math.max(item.h, size * 1.2) } : { size })} />}
        <Range title={t("不透明度")} min={5} max={100} value={item.opacity}
          set={opacity => edit({ opacity })} />
        {!isMedia(item.kind) && <Paint title={t("颜色")} value={item.color} set={color => edit({ color })} />}
      </>}
    </aside>
  )
}

type Gesture = {
  origin: Point; base: Design
  left: number; top: number
  resize?: { zoom: number; minHeight: number; stageTop: number }
  add?: Kind; shape?: Shape; at?: number; corner?: string
}

export type CardEntry = { key: string; target: Target }

export function CardStudio({ snap, session, entry }: {
  snap: Snapshot
  session: CardSession
  entry?: CardEntry
}) {
  const saved = useMemo(() => readLayouts(snap.settings.card_layouts), [snap.settings.card_layouts])
  const pixel = useContext(PixelContext)
  const [target, setTarget] = useState<Target>(() => entry?.target ?? session.resume()?.target ?? "overview")
  const [global, setGlobal] = useState(() => session.resume()?.global ?? histories(saved))
  const [drafts, setDrafts] = useState(() => session.resume()?.drafts ?? new Map<string, Draft>())
  const [scope, setScope] = useState<string | null>(() => entry?.key ?? session.resume()?.scope ?? null)
  const [tooLarge, setTooLarge] = useState(false)
  const [picking, setPicking] = useState(false)
  const [mediaError, setMediaError] = useState("")
  const [surfaceError, setSurfaceError] = useState("")
  const pendingMedia = useRef(false)
  const [index, select] = useState(() => entry ? -1 : session.resume()?.index ?? -1)
  const [chosen, choose] = useState(() => entry ? -1 : session.resume()?.variant ?? -1)
  const [preview, setPreview] = useState<Design>()
  const [scale, setScale] = useState(() => session.resume()?.scale ?? true)
  const [device, setDevice] = useState(() => entry?.key ?? session.resume()?.device ?? "")
  const [ghost, setGhost] = useState<{ x: number; y: number; kind: Kind; shape?: Shape }>()
  const stage = useRef<HTMLDivElement>(null)
  const applyButton = useRef<HTMLButtonElement>(null)
  const { drag, begin, cancel, followScroll } = useDesignDrag<Gesture>(() => {
    setPreview(undefined)
    setGhost(undefined)
  })
  const last = useRef({ key: "", at: 0 })
  const demo = useMemo(sampleDevice, [snap.locale])
  const devices = snap.devices.filter(d => !d.pref.hidden)
  const labels = useMemo(() => designNames(snap.devices), [snap.devices])
  const choices = useMemo(() => {
    const names = new Map(labels)
    for (const key of [...Object.keys(saved.byDevice || {}), ...drafts.keys(), ...(scope ? [scope] : [])]) {
      if (!names.has(key)) names.set(key, key)
    }
    return names
  }, [labels, saved.byDevice, drafts, scope])
  const d = snap.devices.find(d => d.key === (scope ?? device)) || demo
  const edits = scope == null ? global : drafts.get(scope) ?? histories(devicePair(saved, scope))
  const current = edits[target]
  const base = current.now ?? global[target].now
  const inheritedTray = edits.tray.now ?? global.tray.now
  const root = useMemo(() => {
    if (base) return target === "hover" ? editablePopup(base) : base
    if (target === "hover" && inheritedTray) return editablePopup(hoverTemplate(inheritedTray,snap.settings))
    return builtInCard(target,snap.settings,scope == null ? undefined : d,pixel)
  }, [target, base, inheritedTray, snap.settings, d, scope, pixel])
  const rules = root.rules ?? []
  const variant = rules[chosen] ? chosen : -1
  const rule = rules[variant]
  const source = useMemo(() => rule?.design ?? baseOnly(root), [rule, root])
  const sample = useMemo(() => rule ? example(d, rule.condition) : d, [rule, d])
  const design = preview ?? source
  useLayoutEffect(() => setSurfaceError(""), [scope, target, variant, index, design.mask?.media.id, design.mask?.background, design.mask?.removeMatte, design.backgroundImage?.id, design.outline, design.radius])
  const selected = design.items[index]
  const overlapped = selected && design.items.some((layer, i) => i > index &&
    layer.x < selected.x + selected.w && layer.x + layer.w > selected.x &&
    layer.y < selected.y + selected.h && layer.y + layer.h > selected.y)
  const w = design.width ?? width[target]
  const reserveCells = scope == null || d.key !== scope || !d.live || !!d.batteries?.length
  const separated = useMemo(() => separateLayer(source, target, index, reserveCells), [source, target, index, reserveCells])
  const savedPair = scope == null ? saved : devicePair(saved, scope)
  const dirty = (key: Target) => !equal(savedPair?.[key], edits[key].now)
  const modified = useMemo(() => {
    const changed = new Set<string>()
    for (const [key, draft] of drafts) {
      if (hasEdits(devicePair(saved, key), draft)) changed.add(key)
    }
    return changed
  }, [saved, drafts])
  const changed = modified.size > 0 || hasEdits(saved, global)
  function copyAreas() {
    const byKey = new Map(snap.devices.map(device => [device.key, device]))
    return [target, ...targets.filter(key => key !== target)].map(from => {
      const sources: CopySource<Design>[] = []
      const draftsFor = (key: string, surface = from) => {
        const original = devicePair(saved, key)?.[surface]
        const draft = drafts.get(key)
        const layout = draft ? draft[surface].now : original
        return { layout, dirty: !equal(layout, original) }
      }
      // A device following the common layout is still a valid source.
      // Its hover window can also inherit the device's own tray card.
      function deviceSource(key:string): CopySource<Design> | undefined {
        const device = byKey.get(key)
        const title = choices.get(key) ?? key
        const own = draftsFor(key)
        const common = {kind:"device" as const, title, device}
        if (own.layout) return {...common,layout:own.layout,dirty:own.dirty,
          detail:key === scope ? t("当前设备") : undefined}
        if (!device || device.pref.hidden) return
        const shared = global[from].now
        const detail = t("跟随默认")
        if (shared) return {...common,detail,layout:shared,dirty:own.dirty || !equal(shared,saved[from])}
        if (from === "hover") {
          const tray = draftsFor(key,"tray")
          const layout = tray.layout ?? global.tray.now
          if (layout) return {...common,detail:t("沿用托盘卡片"),layout:hoverTemplate(layout,snap.settings),
            dirty:own.dirty || tray.dirty || (!tray.layout && !equal(layout,saved.tray))}
        }
        return {...common,detail,layout:builtInCard(from,snap.settings,device,pixel),dirty:own.dirty}
      }
      const active: CopySource<Design> = { kind:"current", title:t("当前设计"), layout:root, omit:variant }
      if (from === target && rule) sources.push(active)
      if (scope != null && from !== target) {
        const own = deviceSource(scope)
        if (own) sources.push(own)
      }
      const shared = global[from].now
      if (shared && (scope != null || from !== target)) {
        sources.push({kind:"shared", title:t("通用设计"), layout:shared, dirty:!equal(shared,saved[from])})
      }
      if (savedPair?.[from] && !equal(savedPair[from],edits[from].now)) {
        sources.push({kind:"saved", title:t("已保存的设计"), layout:savedPair[from]})
      }
      const builtin = builtInCard(from,snap.settings,scope == null ? undefined : d,pixel)
      sources.push({kind:"builtin", title:t("内置默认设计"), layout:builtin})
      if (from === target && !rule && rules.length) sources.push(active)
      const following:CopySource<Design>[] = []
      for (const key of choices.keys()) {
        if (key === scope) continue
        const item = deviceSource(key)
        if (item) (item.detail ? following : sources).push(item)
      }
      sources.push(...following)
      // Legacy and inherited hover layouts gain editable window controls.
      // Count those layers in the source list as well as the preview.
      if (from === "hover") for (const source of sources) source.layout = editablePopup(source.layout)
      return {title:t(titles[from][1]), sources, convert:(base:Design)=>transferCard(base,from,target)}
    })
  }
  const { retain } = session
  useLayoutEffect(() => {
    retain(changed ? { target, global, drafts, device, scope, variant, index, scale } : null)
  }, [changed, target, global, drafts, device, scope, variant, index, scale, retain])
  // A shared, untouched hover template is already active. Writing it out
  // would freeze today's settings and prevent future template updates.
  const starter = !changed && !base && (target !== "hover" || scope != null)
  const limit = layerLimit(target)
  const atLimit = source.items.length >= limit
  function switchScope(key: string | null) {
    cancel()
    choose(-1)
    if (key != null) setDevice(key)
    setScope(key)
    last.current.key = ""
    select(-1)
  }
  function replace(next: History) {
    const draft = { ...edits, [target]: next }
    if (scope == null) setGlobal(draft)
    else setDrafts(new Map(drafts).set(scope, draft))
    setTooLarge(false)
  }
  function updateRoot(now: Revision, merge = "") {
    if (equal(current.now, now)) return
    const at = performance.now()
    const combine = merge && merge === last.current.key && at - last.current.at < 550
    last.current = { key: merge, at }
    replace({
      before: combine ? current.before : [...current.before.slice(-49), current.now],
      now, after: [],
    })
  }
  function changeRule(id: number) {
    cancel()
    choose(id)
    select(-1)
    last.current.key = ""
  }
  function changeRules(next: Rule<Design>[], id: number) {
    changeRule(id)
    updateRoot(withRules(root, next))
  }
  function update(now: Revision, merge = "") {
    if (!now) changeRule(-1)
    updateRoot(now && editVariant(root, variant, now), merge && variant + "/" + merge)
  }
  function undo(redo = false) {
    const from = redo ? current.after : current.before
    if (!from.length) return
    const next = redo ?
      { before: [...current.before, current.now], now: from[0], after: from.slice(1) } :
      { before: from.slice(0, -1), now: from.at(-1), after: [current.now, ...current.after] }
    replace(next)
    last.current.key = ""
    // Inspector edits reuse untouched layers. Keep the selection when only
    // its properties changed, but never jump to another layer after reorder.
    const previous = next.now?.rules?.[variant]?.design ?? next.now
    if (!next.now?.rules?.[variant]) choose(-1)
    const sameLayer = selected && previous?.items[index]?.kind === selected.kind
      && previous.items.length === design.items.length
      && previous.items.every((layer, i) => i === index || layer === design.items[i])
    if (!sameLayer) select(-1)
    stage.current?.focus({ preventScroll: true })
  }
  function save() {
    if (session.saving) return
    // Include drafts for every device and retain overrides for disconnected
    // devices. An omitted target inherits the latest shared design.
    const data = designs(global)
    const pairs = new Map(Object.entries(saved.byDevice || {}))
    for (const [key, draft] of drafts) pairs.set(key, designs(draft))
    if (starter) {
      if (scope == null) data[target] = root
      else pairs.set(scope, { ...pairs.get(scope), [target]: root })
      updateRoot(root)
    }
    const card_layouts = writeLayouts({ ...data, byDevice: Object.fromEntries(pairs) })
    if (new TextEncoder().encode(card_layouts).length > layoutByteLimit) {
      setTooLarge(true)
      return
    }
    void session.apply(card_layouts)
  }
  function discard() {
    cancel()
    choose(-1)
    setGlobal(histories(saved))
    setDrafts(new Map())
    setTooLarge(false)
    last.current.key = ""
    select(-1)
  }
  function add(base: Design, kind: Kind, x?: number, y?: number, shape?: Shape) {
    const item = target === "hover" && detailKinds.includes(kind)
      ? hoverField(kind)
      : layer(kind, 0, 0, { text: kind === "text" ? t("自定义文字") : kind === "tag" ? t("文字标签") : "" })
    // Old chart layers without this field retain their full plotting area.
    if (target === "hover" && kind === "history") item.showLabel = true
    if (shape) {
      item.geometry = changeShape(shape)
      item.opacity = 100
      item.size = 0
      if (shape !== "rect" && shape !== "ellipse" && shape !== "line" && shape !== "wave") {
        item.w = item.h = Math.min(52, base.height)
      }
      if (shape === "line") item.h = 12
    }
    item.x = (x ?? w / 2) - item.w / 2
    item.y = (y ?? base.height / 2) - item.h / 2
    const fitted = fit(item, target, base.height, base.width)
    let placed = fitted
    if (x == null && y == null) {
      const spot = cardSpot(base, target, fitted)
      // Reserve the cells slot on shared layouts and for devices with
      // multiple batteries, including when their readings are stale.
      placed = spot ?? (!reserveCells
        ? cardSpot(base, target, fitted, base.items.filter(l => l.kind !== "cells"))
        : undefined) ?? fitted
    }
    return { ...base, items: [...base.items, placed] }
  }
  async function pickSurface(action: SurfaceAction) {
    if (pendingMedia.current) return
    pendingMedia.current=true
    setPicking(true)
    setSurfaceError("")
    try {
      const matte = action === "matte"
      const media = await chooseSurfaceImage(action !== "background", matte ? design.mask?.media : undefined, matte)
      if (!media) return
      if (action === "background") {
        const next = { ...design, backgroundImage: media }
        if (next.mask) next.mask = { ...next.mask, background: false }
        update(next)
      } else {
        const next = { ...design, radius: 0, mask: { media, background: design.mask?.background ?? false, removeMatte: matte } }
        delete next.outline
        update(next)
      }
    } catch (e) { setSurfaceError(mediaMessage(e)) }
    finally { pendingMedia.current=false;setPicking(false) }
  }
  async function pick(next:Design, at:number, adding:boolean, reveal=false) {
    const item=next.items[at]
    if (!item || !isMedia(item.kind) || pendingMedia.current) return
    pendingMedia.current=true
    setPicking(true)
    setMediaError("")
    try {
      const asset=await chooseMedia(item.kind)
      if (!asset) return
      const items=next.items.slice()
      const replacement={...item,media:asset.media}
      if (adding) {
        // Contain the asset inside the drop target without stretching it.
        const scale=Math.min(item.w/asset.width,item.h/asset.height)
        const w=Math.max(8,Math.round(asset.width*scale)), h=Math.max(4,Math.round(asset.height*scale))
        Object.assign(replacement,{w,h,x:item.x+(item.w-w)/2,y:item.y+(item.h-h)/2})
      }
      items[at]=fit(replacement,target,next.height,next.width)
      if (adding) insert({...next,items},reveal)
      else update({...next,items})
    } catch (e) { setMediaError(mediaMessage(e)) }
    finally { pendingMedia.current=false;setPicking(false) }
  }
  function insert(next: Design, reveal = true) {
    const added=next.items.at(-1)
    if (added && isMedia(added.kind) && !added.media) {
      void pick(next,next.items.length-1,true,reveal)
      return
    }
    update(next)
    select(next.items.length - 1)
    stage.current?.focus({ preventScroll: true })
    if (reveal) revealLayer(stage)
  }
  function start(e: PointerEvent, action: Partial<Gesture>) {
    if (!stage.current) return
    const { left, top } = stage.current.getBoundingClientRect()
    if (!begin(e, {
      origin: [e.clientX, e.clientY], left, top, base: design, ...action,
    }, stage.current)) return
    followScroll(() => move(e, false))
    stage.current.focus({ preventScroll: true })
    if (action.at != null) select(action.at)
  }
  // A tall design and its palette need not fit in the same viewport. Scroll
  // the settings pane while a captured pointer rests at its vertical edges.
  function scrollAtEdge(e: PointerEvent) {
    const pane = stage.current?.closest(".workspace")
    if (!pane || pane.scrollHeight <= pane.clientHeight) return
    const { top, bottom } = pane.getBoundingClientRect()
    const step = edgeStep(e.clientY, top, bottom)
    if (step) pane.scrollTop += step
  }
  function move(e: PointerEvent, end: boolean) {
    const g = drag.current
    if (!g || e.pointerId !== g.id) return
    const box = stage.current?.getBoundingClientRect()
    if (!box?.width || !box.height) return
    const { base, origin, at } = g
    const dx = e.clientX - origin[0], dy = e.clientY - origin[1]
    if (!end) followScroll(() => move(e, false), Math.hypot(dx, dy) >= 4 ? () => scrollAtEdge(e) : undefined)
    const x = (e.clientX - box.left) * w / box.width
    const y = (e.clientY - box.top) * base.height / box.height
    let next: Design | undefined
    if (g.resize) {
      // The stage centers short cards vertically and grows with tall ones.
      // Convert the bottom-right grip's travel back to logical design units.
      const { zoom, minHeight, stageTop } = g.resize
      const initialHeight = base.height * zoom
      const scroll = stageTop - stage.current!.parentElement!.getBoundingClientRect().top
      const bottom = Math.max(initialHeight, (initialHeight + minHeight) / 2) + dy + scroll
      const height = bottom < minHeight ? 2 * bottom - minHeight : bottom
      next = resizePopup(base, base.width! + dx * 2 / zoom, height / zoom, scale)
    } else if (g.add) {
      if (Math.hypot(dx, dy) < 4) {
        if (end) next = add(base, g.add, undefined, undefined, g.shape)
      } else if (x >= 0 && x <= w && y >= 0 && y <= base.height) {
        next = add(base, g.add, x, y, g.shape)
      }
      setGhost(next ? undefined : { x: e.clientX, y: e.clientY, kind: g.add, shape: g.shape })
    } else if (at != null) {
      const items = base.items.slice()
      const item = { ...items[at] }
      const grid = e.shiftKey ? 8 : 1
      const shiftX = Math.round((dx + g.left - box.left) * w / box.width / grid) * grid
      const shiftY = Math.round((dy + g.top - box.top) * base.height / box.height / grid) * grid
      if (g.corner) {
        if (g.corner.includes("w")) {
          const right = item.x + item.w
          item.x = clamp(item.x + shiftX, 0, right - 8)
          item.w = right - item.x
        } else item.w = clamp(item.w + shiftX, 8, w - item.x)
        if (g.corner.includes("n")) {
          const bottom = item.y + item.h
          item.y = clamp(item.y + shiftY, 0, bottom - 4)
          item.h = bottom - item.y
        } else item.h = clamp(item.h + shiftY, 4, base.height - item.y)
      } else {
        item.x += shiftX
        item.y += shiftY
      }
      items[at] = fit(item, target, base.height, base.width)
      next = { ...base, items }
    }
    if (end) {
      cancel()
      if (next && !equal(base, next)) {
        if (g.add) insert(next, Math.hypot(dx, dy) < 4)
        else update(next)
      }
    } else setPreview(next)
  }
  function keys(e: KeyboardEvent) {
    if ((e.target as Element).closest(".design-copy")) return
    if (saveShortcut(e, applyButton, !!drag.current || session.saving || !!(e.target as Element).closest("[role=alertdialog]"))) return
    if ((e.target as Element).closest("input, textarea, [role=listbox], [role=menu]")) return
    const key = e.key.toLowerCase()
    if (e.key === "Escape") {
      cancel()
      select(-1)
    } else if (!drag.current && e.ctrlKey && (key === "z" || key === "y")) {
      e.preventDefault()
      undo(key === "y" || e.shiftKey)
    } else if (selected && !drag.current && stage.current?.contains(e.target as Node)) {
      const items = design.items.slice()
      if (key === "delete" || key === "backspace") {
        items.splice(index, 1)
        select(-1)
      } else if (key.startsWith("arrow")) {
        const step = e.shiftKey ? 8 : 1
        const x = selected.x + (key === "arrowright" ? step : key === "arrowleft" ? -step : 0)
        const y = selected.y + (key === "arrowdown" ? step : key === "arrowup" ? -step : 0)
        items[index] = e.altKey ? {
          ...selected, w: clamp(selected.w + x - selected.x, 8, w - selected.x),
          h: clamp(selected.h + y - selected.y, 4, design.height - selected.y),
        } : fit({ ...selected, x, y }, target, design.height, design.width)
      } else return
      e.preventDefault()
      update({ ...design, items }, key.startsWith("arrow") ? "move" + index : "")
      if (key.startsWith("arrow")) revealLayer(stage)
    }
  }
  const title = t("卡片画布")
  const scopeNote = <span className="studio-scope-note">
    <span>{scope == null ? t("单独设计的设备保留原样。") :
      current.now ? t("仅此设备") : t("跟随通用，编辑后独立")}</span>
    {scope != null && !d.key && <span>{t("示例数据")}</span>}
    {!!modified.size && <span>{t("待应用 {n} 台").replace("{n}", String(modified.size))}</span>}
  </span>
  function material(kind: Kind) {
    const Icon = names[kind][0]
    return <button type="button" disabled={atLimit} key={kind} data-add={kind}
      aria-label={hoverControls.includes(kind) ? t("添加{item}").replace("{item}", name(kind, target)) : undefined}
      onPointerDown={e => start(e, { add: kind })}
      onClick={e => { if (e.detail === 0) insert(add(design, kind)) }}>
      <Icon size={16} aria-hidden />{name(kind, target)}
    </button>
  }
  return (
    <Card className="card-studio" inert={picking || undefined} aria-busy={picking} data-retain={changed ? "" : undefined} onKeyDown={keys} onPointerMove={e => move(e, false)}
      onPointerUp={e => move(e, true)} onPointerCancel={cancel} onLostPointerCapture={cancel}>
      <div className="studio-toolbar">
        <div className="studio-line studio-targets" role="group" aria-label={t("设计位置")}>
          {targets.map(key => {
            const [Icon, label] = titles[key]
            const title = t(label)
            return <Button key={key} size="sm" variant={target === key ? "secondary" : "ghost"}
              data-target={key} aria-label={title}
              aria-pressed={target === key} onPress={() => {
                cancel()
                setTarget(key)
                choose(-1)
                last.current.key = ""
                select(-1)
              }}>
              <Icon size={15} />{title}
              {dirty(key) && <span className="studio-dot" aria-hidden />}
            </Button>
          })}
        </div>
        <div className="studio-line">
          <StyleFiles key={target+":"+scope} kind={"card-"+target} editor data={root}
            parse={value=>cardFile(target,value)}
            disabled={picking || session.saving || !!preview}
            validate={validateSurfaceImages}
            apply={loaded=>{ changeRule(-1); updateRoot(loaded) }} />
          <Tool title={t("撤销")} icon={Undo2} run={() => undo()} disabled={!current.before.length} />
          <Tool title={t("重做")} icon={Redo2} run={() => undo(true)} disabled={!current.after.length} />
          <Button variant="ghost" size="sm" isDisabled={!current.now} onPress={() => { update(undefined); select(-1) }}>
            <RotateCcw size={14} />{scope == null ? t("恢复内置") : t("恢复跟随")}
          </Button>
          <Button ref={applyButton} size="sm" data-saved={!changed && !starter ? "" : undefined}
            isPending={session.saving} isDisabled={session.saving || (!changed && !starter)} onPress={save}>
            <Check size={15} />{starter ? t("使用模板") :
              changed ? t("应用设计") : t("已应用")}
          </Button>
        </div>
      </div>
      <div className="studio-scope">
        <div className="studio-line" role="group" aria-label={t("应用范围")}>
          <Button size="sm" variant={scope == null ? "secondary" : "ghost"} aria-pressed={scope == null}
            onPress={() => switchScope(null)}>{t("所有设备")}</Button>
          <Button size="sm" variant={scope != null ? "secondary" : "ghost"} aria-pressed={scope != null}
            isDisabled={!choices.size}
            onPress={() => switchScope(scope ?? (choices.has(device) ? device : devices[0]?.key ?? [...choices.keys()][0]))}>
            {t("指定设备")}
          </Button>
        </div>
        {scope != null && <Select className="studio-owner" aria-label={t("编辑设备")}
          value={scope} onChange={key => key != null && switchScope(String(key))}>
          <Select.Trigger><Select.Value /><Select.Indicator /></Select.Trigger>
          <Select.Popover><ListBox>
            {[...choices].map(([key, title]) => (
              <ListBox.Item key={key} id={key} textValue={title}>
                <span className="truncate" title={title + "\n" + key}>{title}</span>
                {modified.has(key) && " •"}<ListBox.ItemIndicator />
              </ListBox.Item>
            ))}
          </ListBox></Select.Popover>
        </Select>}
        {scope == null && scopeNote}
        {changed && <AlertDialog>
          <Button className="ms-auto" variant="ghost" size="sm" isDisabled={session.saving}>{t("放弃草稿")}</Button>
          <AlertDialog.Backdrop isKeyboardDismissDisabled={false}>
            <AlertDialog.Container>
              <AlertDialog.Dialog className="max-w-md">
                <AlertDialog.Header>
                  <AlertDialog.Heading>{t("放弃所有未应用的卡片设计？")}</AlertDialog.Heading>
                </AlertDialog.Header>
                <AlertDialog.Body>
                  <p className="text-sm leading-6 text-muted">
                    {t("将清除本窗口中所有设备的总览、托盘和悬停草稿。已应用的设计会保留。")}
                  </p>
                </AlertDialog.Body>
                <AlertDialog.Footer>
                  <Button slot="close" variant="tertiary">{t("取消")}</Button>
                  <Button slot="close" variant="danger" onPress={discard}>{t("放弃草稿")}</Button>
                </AlertDialog.Footer>
              </AlertDialog.Dialog>
            </AlertDialog.Container>
          </AlertDialog.Backdrop>
        </AlertDialog>}
      </div>
      <BatteryRuleEditor rules={rules} selected={variant} change={changeRule} disabled={session.saving}
        copy={<DesignCopy<Design> areas={copyAreas} width={width[target]} disabled={session.saving}
          destination={scope == null ? t("所有设备") : choices.get(scope) ?? scope}
          condition={rule?.condition}
          render={(copy,condition)=><CardFace design={copy.layout} target={target} settings={snap.settings}
            d={condition ? example(d,condition) : sample} updated={snap.updated} editing />}
          apply={(copy,all)=>{
            changeRule(all ? -1 : variant)
            if (all) updateRoot(copy.layout)
            else update(copy.layout)
          }} />}
        add={condition => changeRules([...rules, newRule({layout:root},condition)], rules.length)}
        edit={condition => changeRules(rules.map((r, i) => i === variant ? { ...r, condition } : r), variant)}
        remove={() => changeRules(rules.filter((_, i) => i !== variant), -1)} />
      {session.error && <p role="alert">{localizeMessage(session.error)}</p>}
      {tooLarge && <p role="alert">{t("设计总大小超过 2 MiB，请减少图层或恢复部分设备跟随。")}</p>}
      <div className="studio-workbench">
        <div className="studio-editor">
          <div className="studio-preview">
            {scope != null ? scopeNote : <Select className="studio-example" aria-label={t("预览设备")}
              value={d.key || "#sample"} onChange={k => setDevice(k === "#sample" ? "" : String(k))}>
              <Select.Trigger><Select.Value /><Select.Indicator /></Select.Trigger>
              <Select.Popover><ListBox>
                <ListBox.Item id="#sample" textValue={t("示例数据")}>{t("示例数据")}</ListBox.Item>
                {devices.map(v => <ListBox.Item key={v.key} id={v.key} textValue={labels.get(v.key)}>
                  <span className="min-w-0 wrap-anywhere" title={labels.get(v.key)}>{labels.get(v.key)}</span>
                </ListBox.Item>)}
              </ListBox></Select.Popover>
            </Select>}
            <div className="studio-size">
              {selected ? "X " + selected.x + "  Y " + selected.y + " · " + selected.w + " × " + selected.h :
                w + " × " + design.height}
            </div>
          </div>
          <div className="studio-stage" onPointerDown={() => select(-1)}>
            <div className="studio-art" ref={stage} tabIndex={0} aria-label={title}
              style={{ aspectRatio: w + "/" + design.height, maxWidth: w }}>
              <CardFace design={design} target={target} settings={snap.settings} d={sample} updated={snap.updated} editing
                builtinHover={target === "hover" && !base && !inheritedTray && !preview} />
              {design.items.map((item, i) => (
                <button type="button" key={i} className="studio-hit" style={position(item, target, design.height, design.width)}
                  data-layer-kind={item.kind} aria-label={name(item.kind, target) + " " + (i + 1) +
                    (item.cell ? " · " + cellName(item.cell,d.kind) : "")} aria-pressed={i === index}
                  onPointerDown={e => start(e, { at: i })}
                  onClick={e => { if (e.detail === 0) select(i) }} />
              ))}
              {selected && <div className="studio-selection" style={position(selected, target, design.height, design.width)}>
                {overlapped && <div className="studio-grip" title={t("拖动所选图层")}
                  onPointerDown={e => start(e, { at: index })} />}
                {["nw", "sw", "ne", "se"].map(corner => <span key={corner} data-corner={corner}
                  onPointerDown={e => start(e, { at: index, corner })} />)}
              </div>}
              {!selected && target === "hover" && <span className="studio-resize"
                title={t("拖动调整弹窗宽高")}
                onPointerDown={e => {
                  const art = stage.current!
                  const parent = art.parentElement!
                  const style = getComputedStyle(parent)
                  const minHeight = parseFloat(style.minHeight) - parseFloat(style.paddingTop) - parseFloat(style.paddingBottom)
                  start(e, { resize: { zoom: art.getBoundingClientRect().width / w, minHeight,
                    stageTop: parent.getBoundingClientRect().top } })
                }}><MoveDiagonal2 size={13} /></span>}
            </div>
          </div>
          <div className="studio-help">
            <span>{atLimit ? t("已达 {n} 个图层上限").replace("{n}", String(limit)) :
              t("拖入或点击添加，拖动角点缩放。")}</span>
            {target === "hover" && <Button variant="secondary" size="sm"
              isDisabled={!design.items.some(l => hoverControls.includes(l.kind))} onPress={() => {
                update(cardOnly(design))
                select(-1)
                stage.current?.focus({ preventScroll: true })
              }}>
              <ChevronsDownUp size={15} />{t("只保留卡片")}
            </Button>}
            <Button variant="ghost" size="sm" isDisabled={!design.items.length} onPress={() => {
              update({ ...design, items: [] })
              select(-1)
              stage.current?.focus({ preventScroll: true })
            }}>{t("清空画布")}</Button>
          </div>
          <div className="studio-tools" data-hover-fields={target === "hover"}>
            {(target === "hover" ? hoverMaterials : materials).map(material)}
          </div>
          {target === "hover" && <div className="studio-tools studio-actions" data-hover-fields="true">
            {hoverControls.map(material)}
          </div>}
          <section className="studio-decorations" aria-label={t("装饰元素")}>
            <h3>{t("装饰元素")}</h3>
            <div className="studio-tools">{decorations.map(material)}</div>
            <p className="studio-hint">{t("图片和动图最大 8 MB，SVG 最大 1 MB。")}</p>
            {mediaError && <p role="alert" className="text-danger">{mediaError}</p>}
          </section>
          <ShapeShelf disabled={atLimit} start={(e, shape) => start(e, { add: "shape", shape })}
            insert={shape => insert(add(design, "shape", undefined, undefined, shape))} />
          <p className="studio-hint">
            {target === "hover" && (snap.settings.pinned ? t("取消固定浮窗后可查看单设备悬停详情。") :
              snap.settings.hover === false ? t("请在“托盘 → 显示规则”中打开“悬停显示电量”。") :
              t("单设备图标使用此画布，合并图标和固定浮窗使用托盘弹窗。"))}{" "}
            {!base && target !== "hover" && (
              dirty(target) ? t("应用后恢复内置卡片。") :
              t("正在预览可编辑模板。"))}{" "}
            {t("方向键微调，Alt + 方向键缩放，Delete 删除，Ctrl + S 应用设计。")}
            {design.items.some(l => l.kind === "runtime") && !snap.settings.record && " " + t("需先开启电量记录。")}
          </p>
        </div>
        <Inspector key={JSON.stringify([scope, target])} design={design} index={index} target={target}
          surfaceImage={action=>void pickSurface(action)} surfaceError={surfaceError}
          separated={separated} replaceMedia={()=>void pick(design,index,false)}
          source={{ d, record: snap.settings.record, updated: snap.updated }}
          update={update} select={i => {
            select(i)
            if (i >= 0) revealLayer(stage)
          }} scale={scale} setScale={setScale} />
      </div>
      {ghost && createPortal(<div className="studio-ghost" style={{ left: ghost.x + 10, top: ghost.y + 10 }}>
        {ghost.shape ? shapeLabel(ghost.shape) : name(ghost.kind, target)}
      </div>, document.body)}
    </Card>
  )
}
