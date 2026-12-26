import { useLayoutEffect, useMemo, useRef, useState, type KeyboardEvent, type PointerEvent } from "react"
import { createPortal } from "react-dom"
import { AlertDialog, Button, Card, Dropdown, Header, Input, Label, ListBox, Select, Slider, Switch, Tooltip } from "@heroui/react"
import {
  AlignCenter, AlignLeft, AlignRight, ArrowDown, ArrowUp, BatteryCharging, BatteryMedium, Bluetooth,
  Bold, CaseSensitive, Check, ChevronDown, CircleGauge, Clock, Copy, Gauge, HeartPulse, Layers, LayoutGrid,
  BatteryFull, BellRing, Mouse, MousePointer2, PanelBottom, PencilRuler, Percent, Plus, Redo2, RotateCcw, Square, Trash2, Type, Undo2,
  AppWindow, ChevronsDownUp, Heading, MoveDiagonal2, Pin, RefreshCw, Settings2, SquareMousePointer,
  ChartArea, ArrowLeftRight, Wifi, Zap, type LucideIcon,
} from "lucide-react"
import { CardFace, hasCellReadings } from "./Devices"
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
import { edgeStep, revealLayer, saveShortcut, useDesignDrag } from "./useDesignDrag"
import { t, localeCode, localizeMessage } from "./i18n"
import type { Snapshot } from "./model"
import {
  designs, equal, hasEdits, histories, targets,
  type CardSession, type Draft, type History, type Revision,
} from "./CardStudioSession"
import {
  cardOnly, cardSpot, clamp, detailKinds, devicePair, editablePopup, fit, heights, hoverControls, hoverField,
  hoverTemplate, kinds, layer, layerLimit, layoutByteLimit, popupBounds, position, readLayouts, resizePopup,
  separateLayer, template, width, writeLayouts,
  type Design, type Kind, type Layer, type Point, type Target,
} from "./CardStudioLayout"
import "./CardStudio.css"

const names: Record<Kind, [LucideIcon, string, string]> = {
  icon: [Mouse, "图标", "Icon"], name: [CaseSensitive, "名称", "Name"], status: [Wifi, "状态", "Status"],
  connection: [Bluetooth, "连接", "Link"], reading: [Percent, "电量", "Level"],
  bar: [BatteryMedium, "电量条", "Bar"], ring: [CircleGauge, "电量环", "Ring"],
  cells: [BatteryCharging, "分电池", "Cells"], runtime: [Gauge, "续航", "Runtime"],
  health: [HeartPulse, "健康度", "Health"], voltage: [Zap, "电压", "Voltage"],
  history: [ChartArea, "历史电量图", "History chart"], historyStats: [ArrowLeftRight, "历史统计", "History stats"],
  batteryInfo: [BatteryFull, "电池信息", "Battery info"], lowAlert: [BellRing, "低电提醒", "Low alert"],
  updated: [Clock, "更新时间", "Updated"], text: [Type, "文字", "Text"], shape: [Square, "图形", "Shape"],
  hoverTitle: [Heading, "弹窗标题", "Title"], refresh: [RefreshCw, "刷新", "Refresh"],
  pin: [Pin, "固定浮窗", "Pin"], settings: [Settings2, "设置", "Settings"],
  inspect: [SquareMousePointer, "设备详情", "Details"], open: [AppWindow, "主界面", "Open app"],
}
const tr = (cn: string, en: string) => localeCode().startsWith("zh") ? cn : en
const titles: Record<Target, [LucideIcon, string, string]> = {
  overview: [LayoutGrid, "设备总览", "Overview"],
  tray: [PanelBottom, "托盘弹窗", "Tray popup"],
  hover: [MousePointer2, "悬停详情", "Hover details"],
}
const name = (kind: Kind, target: Target) => target === "hover" && kind === "connection"
  ? tr("连接方式", "Connection") : tr(names[kind][1], names[kind][2])
const materials = kinds.filter(k => k !== "batteryInfo" && k !== "lowAlert" && !hoverControls.includes(k))
const hoverMaterials = [...materials.filter(k => !detailKinds.includes(k)), ...detailKinds]
const cut: Point[] = [[6, 0], [94, 0], [100, 15], [100, 85], [94, 100], [6, 100], [0, 85], [0, 15]]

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
    {value && <Tool title={tr("恢复自动配色", "Reset color")} icon={RotateCcw} run={() => set("")} />}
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
      const label = axis === "width" ? tr("弹窗宽度", "Popup width") : tr("弹窗高度", "Popup height")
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
        <span>{tr("同步缩放图层", "Scale layers")}</span>
        <Switch.Control><Switch.Thumb /></Switch.Control>
      </Switch.Content>
    </Switch>
  </div>
}

function Inspector({ design, separated, index, target, update, select, scale, setScale, source }: {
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
  const typography = item && !["icon", "bar", "ring", "shape", "history"].includes(item.kind)
  return (
    <aside className="studio-inspector">
      <div className="studio-line">
        <Button size="sm" variant={item ? "ghost" : "secondary"} onPress={() => select(-1)}>
          <PencilRuler size={15} />{tr("卡片", "Card")}
        </Button>
        <Select className="studio-layers" aria-label={tr("图层", "Layers")}
          placeholder={tr("图层", "Layers") + " · " + items.length} isDisabled={!items.length}
          value={item ? String(index) : null} onChange={key => key != null && select(Number(key))}>
          <Select.Trigger className="w-full"><Layers size={14} /><Select.Value /><Select.Indicator /></Select.Trigger>
          <Select.Popover>
            <ListBox>
              {items.map((l, i) => {
                const label = (i + 1) + " · " + (l.kind === "shape" ? shapeLabel(l.geometry?.type) : l.text || name(l.kind, target))
                return <ListBox.Item key={i} id={String(i)} textValue={label}>
                  <span className="truncate">{label}</span><ListBox.ItemIndicator />
                </ListBox.Item>
              }).reverse()}
            </ListBox>
          </Select.Popover>
        </Select>
      </div>
      {!item ? <>
        {target === "hover" && <PopupDimensions design={design} update={update} scale={scale} setScale={setScale} />}
        <div className="studio-line studio-shapes">
          {[
            [tr("矩形", "Rectangle"), 0], [tr("圆角", "Rounded"), 16],
            [tr("胶囊", "Pill"), 140], [tr("自定义轮廓", "Custom outline"), -1],
          ].map(([title, radius]) => (
            <Button key={title} size="sm" aria-label={String(title)}
              variant={outline ? radius === -1 ? "secondary" : "ghost" : radius === design.radius ? "secondary" : "ghost"}
              onPress={() => update({ ...design, outline: radius === -1 ? cut : undefined, radius: Math.max(0, +radius) })}>
              <span title={String(title)} style={{ borderRadius: Number(radius) / 3, clipPath: radius === -1 ?
                "polygon(20% 0,80% 0,100% 30%,100% 70%,80% 100%,20% 100%,0 70%,0 30%)" : undefined }} />
            </Button>
          ))}
        </div>
        {outline ? <p>{tr("拖动卡片边缘的圆点塑形。", "Drag the edge points to reshape the card.")}</p> :
          <Range title={tr("圆角", "Radius")} min={0} max={140} value={design.radius}
            set={radius => update({ ...design, radius }, "radius")} />}
        {target !== "hover" && <Range title={tr("高度", "Height")} min={heights[target][0]} max={heights[target][1]}
          value={design.height} set={height => {
            // Dragging the track back and forth must not permanently pile
            // layers against the bottom edge at the smallest height visited.
            resizing.current ??= items
            update({ ...design, height, items: resizing.current.map(l => fit(l, target, height)) }, "height")
          }} done={() => { resizing.current = null }} />}
        <Paint title={tr("背景", "Background")} value={design.background}
          set={background => update({ ...design, background }, "background")} />
        <Paint title={tr("渐变终点", "Gradient end")} value={design.gradient}
          set={gradient => update({ ...design, gradient }, "gradient")} />
        <Paint title={tr("前景", "Foreground")} value={design.ink} set={ink => update({ ...design, ink }, "ink")} />
      </> : <>
        <div className="studio-line">
          <Tool title={tr("下移一层", "Send backward")} icon={ArrowDown} disabled={index === 0} run={() => reorder(index - 1)} />
          <Tool title={tr("上移一层", "Bring forward")} icon={ArrowUp} disabled={index === items.length - 1} run={() => reorder(index + 1)} />
          <Tool title={tr("复制图层", "Duplicate layer")} icon={Copy} disabled={items.length >= layerLimit(target)} run={() => reorder(index + 1, true)} />
          <Tool title={tr("删除图层", "Delete layer")} icon={Trash2} danger run={() => {
            items.splice(index, 1)
            update({ ...design, items })
            select(-1)
          }} />
        </div>
        {separated && <Button size="sm" variant="secondary" onPress={() => {
          update(separated)
          select(index)
        }}>
          {separated.height > design.height
            ? tr("移至底部并增高", "Move below and grow") + " +" + (separated.height - design.height)
            : tr("移至空位", "Move to free space")}
        </Button>}
        {item.kind === "text" && <Input aria-label={tr("文字内容", "Text content")} maxLength={96} value={item.text}
          onChange={e => edit({ text: e.target.value })} />}
        {item.kind === "cells" && !hasCellReadings(source.d) && <p className="text-xs text-muted leading-5">
          {tr("设备暂未提供分电池数据。收到读数后会在这里显示。",
            "No individual battery data yet. Readings will appear here when available.")}
        </p>}
        {item.kind === "icon" && <>
          <IconPicker layer value={item.icon} kind={source.d.pref.display_icon ?? source.d.icon ?? source.d.kind}
            disabled={false} change={icon => edit({ icon })} />
          <Range title={t("图标线宽")} value={item.stroke ?? 1.75} min={.75} max={4} step={.25}
            set={stroke => edit({ stroke }, "stroke")} />
        </>}
        {item.chart && <ChartTools value={item.chart} {...source}
          metric={item.metric} selectMetric={item.kind === "historyStats" ? metric => edit({ metric }) : undefined}
          change={(chart, merge) => edit({ chart }, merge)} />}
        {hoverControls.includes(item.kind) && <>
          <div className="studio-line studio-control-mode">
            {([
              [tr("图标", "Icon"), true, false], [tr("图文", "Both"), true, true], [tr("文字", "Text"), false, true],
            ] as const).map(([label, showIcon, showLabel]) => {
              const active = showIcon === (item.showIcon !== false) && showLabel === (item.showLabel !== false)
              return <Button key={label} size="sm" variant={active ? "secondary" : "ghost"} aria-pressed={active}
                onPress={() => edit({ showIcon, showLabel, w: !showLabel || item.w > 48 ? item.w : showIcon ? 100 : 76 })}>
                {label}
              </Button>
            })}
          </div>
          {item.showLabel !== false && <Input aria-label={tr("自定义标题", "Custom caption")}
            placeholder={tr("使用默认文字", "Use default text")} maxLength={96} value={item.text}
            onChange={e => edit({ text: e.target.value })} />}
          {item.kind === "hoverTitle" && <p>{tr("在弹窗上拖动此标题可移动窗口。", "Drag this title to move the popup.")}</p>}
        </>}
        {target === "hover" && detailKinds.includes(item.kind) && (
          <Switch className="studio-label" aria-label={tr("显示标签", "Show label")} isSelected={item.showLabel !== false}
            onChange={showLabel => edit({ showLabel })}>
            <Switch.Content className="w-full justify-between">
              <span>{tr("显示标签", "Show label")}</span>
              <Switch.Control><Switch.Thumb /></Switch.Control>
            </Switch.Content>
          </Switch>
        )}
        {typography && <StudioFontPicker key={index} value={item.font}
          change={font => edit({ font: font || undefined })} />}
        {typography && <div className="studio-line">
          <Tool title={tr("加粗", "Bold")} icon={Bold} active={item.bold} run={() => edit({ bold: !item.bold })} />
          <Tool title={tr("左对齐", "Align left")} icon={AlignLeft} active={item.align === "left"} run={() => edit({ align: "left" })} />
          <Tool title={tr("居中", "Center")} icon={AlignCenter} active={item.align === "center"} run={() => edit({ align: "center" })} />
          <Tool title={tr("右对齐", "Align right")} icon={AlignRight} active={item.align === "right"} run={() => edit({ align: "right" })} />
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
        {item.kind !== "icon" && item.kind !== "history" && (item.kind !== "shape" || (item.geometry?.type ?? "rect") === "rect") &&
          <Range title={hoverControls.includes(item.kind) ? tr("图标与字号", "Icon and text size") : typography ? tr("字号", "Text size") :
          item.kind === "ring" ? tr("环宽", "Thickness") : tr("圆角", "Radius")}
          min={typography ? 8 : item.kind === "ring" ? 1 : 0} max={item.kind === "ring" ? 46 : 64}
          value={item.size} set={size => edit(typography ? { size, h: Math.max(item.h, size * 1.2) } : { size })} />}
        <Range title={tr("不透明度", "Opacity")} min={5} max={100} value={item.opacity}
          set={opacity => edit({ opacity })} />
        <Paint title={tr("颜色", "Color")} value={item.color} set={color => edit({ color })} />
      </>}
    </aside>
  )
}

type Gesture = {
  origin: Point; base: Design
  left: number; top: number
  resize?: { zoom: number; minHeight: number; stageTop: number }
  add?: Kind; shape?: Shape; at?: number; corner?: string; point?: number
}

export type CardEntry = { key: string; target: Target }

export function CardStudio({ snap, session, entry }: {
  snap: Snapshot
  session: CardSession
  entry?: CardEntry
}) {
  const saved = useMemo(() => readLayouts(snap.settings.card_layouts), [snap.settings.card_layouts])
  const [target, setTarget] = useState<Target>(() => entry?.target ?? session.resume()?.target ?? "overview")
  const [global, setGlobal] = useState(() => session.resume()?.global ?? histories(saved))
  const [drafts, setDrafts] = useState(() => session.resume()?.drafts ?? new Map<string, Draft>())
  const [scope, setScope] = useState<string | null>(() => entry?.key ?? session.resume()?.scope ?? null)
  const [tooLarge, setTooLarge] = useState(false)
  const [index, select] = useState(() => entry ? -1 : session.resume()?.index ?? -1)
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
  const source = target === "hover"
    ? editablePopup(base ?? hoverTemplate(edits.tray.now ?? global.tray.now, snap.settings))
    : base ?? template(target)
  const design = preview ?? source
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
  // Only independent designs on this surface are useful sources. A draft
  // that was reset to shared must not resurrect its previous saved layout.
  const copies = useMemo(() => scope == null ? [] : [...choices].flatMap(([key, title]) => {
    if (key === scope) return []
    const original = devicePair(saved, key)?.[target]
    const draft = drafts.get(key)
    const layout = draft ? draft[target].now : original
    return layout ? [{ key, title, layout, dirty: !equal(layout, original) }] : []
  }), [choices, scope, saved, drafts, target])
  const { retain } = session
  useLayoutEffect(() => {
    retain(changed ? { target, global, drafts, device, scope, index, scale } : null)
  }, [changed, target, global, drafts, device, scope, index, scale, retain])
  const starter = !changed && !base
  const limit = layerLimit(target)
  const atLimit = source.items.length >= limit
  function switchScope(key: string | null) {
    cancel()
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
  function update(now: Revision, merge = "") {
    if (equal(current.now, now)) return
    const at = performance.now()
    const combine = merge && merge === last.current.key && at - last.current.at < 550
    last.current = { key: merge, at }
    replace({
      before: combine ? current.before : [...current.before.slice(-49), current.now],
      now, after: [],
    })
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
    const sameLayer = selected && next.now?.items[index]?.kind === selected.kind
      && next.now.items.length === design.items.length
      && next.now.items.every((layer, i) => i === index || layer === design.items[i])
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
      if (scope == null) data[target] = design
      else pairs.set(scope, { ...pairs.get(scope), [target]: design })
      update(design)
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
    setGlobal(histories(saved))
    setDrafts(new Map())
    setTooLarge(false)
    last.current.key = ""
    select(-1)
  }
  function add(base: Design, kind: Kind, x?: number, y?: number, shape?: Shape) {
    const item = target === "hover" && detailKinds.includes(kind)
      ? hoverField(kind)
      : layer(kind, 0, 0, { text: kind === "text" ? tr("自定义文字", "Your text") : "" })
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
  function insert(next: Design, reveal = true) {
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
    const { base, origin, point, at } = g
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
    } else if (point != null && base.outline) {
      const outline = base.outline.slice()
      outline[point] = [clamp(x / w * 100, 0, 100), clamp(y / base.height * 100, 0, 100)]
      next = { ...base, outline }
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
  const title = tr("卡片画布", "Card canvas")
  const scopeNote = <span className="studio-scope-note">
    <span>{scope == null ? tr("单独设计的设备保留原样。", "Individual overrides stay in place.") :
      current.now ? tr("仅此设备", "Only this device") : tr("跟随通用，编辑后独立", "Shared until edited")}</span>
    {scope != null && !d.key && <span>{tr("示例数据", "Sample data")}</span>}
    {!!modified.size && <span>{tr(`待应用 ${modified.size} 台`, `${modified.size} device drafts`)}</span>}
  </span>
  function material(kind: Kind) {
    const Icon = names[kind][0]
    return <button type="button" disabled={atLimit} key={kind} data-add={kind}
      aria-label={hoverControls.includes(kind) ? tr("添加", "Add ") + name(kind, target) : undefined}
      onPointerDown={e => start(e, { add: kind })}
      onClick={e => { if (e.detail === 0) insert(add(design, kind)) }}>
      <Icon size={16} aria-hidden />{name(kind, target)}
    </button>
  }
  return (
    <Card className="card-studio" data-retain={changed ? "" : undefined} onKeyDown={keys} onPointerMove={e => move(e, false)}
      onPointerUp={e => move(e, true)} onPointerCancel={cancel} onLostPointerCapture={cancel}>
      <div className="studio-toolbar">
        <div className="studio-line studio-targets" role="group" aria-label={tr("设计位置", "Card location")}>
          {targets.map(key => {
            const [Icon, cn, en] = titles[key]
            const title = tr(cn, en)
            return <Button key={key} size="sm" variant={target === key ? "secondary" : "ghost"}
              data-target={key} aria-label={title}
              aria-pressed={target === key} onPress={() => {
                cancel()
                setTarget(key)
                last.current.key = ""
                select(-1)
              }}>
              <Icon size={15} />{title}
              {dirty(key) && <span className="studio-dot" aria-hidden />}
            </Button>
          })}
        </div>
        <div className="studio-line">
          <Tool title={tr("撤销", "Undo")} icon={Undo2} run={() => undo()} disabled={!current.before.length} />
          <Tool title={tr("重做", "Redo")} icon={Redo2} run={() => undo(true)} disabled={!current.after.length} />
          <Button variant="ghost" size="sm" isDisabled={!current.now} onPress={() => { update(undefined); select(-1) }}>
            <RotateCcw size={14} />{scope == null ? tr("恢复内置", "Use default") : tr("恢复跟随", "Use shared design")}
          </Button>
          <Button ref={applyButton} size="sm" isPending={session.saving} isDisabled={session.saving || (!changed && !!base)} onPress={save}>
            <Check size={15} />{starter ? tr("使用模板", "Apply template") :
              changed ? tr("应用设计", "Apply designs") : tr("已应用", "Applied")}
          </Button>
        </div>
      </div>
      <div className="studio-scope">
        <div className="studio-line" role="group" aria-label={tr("应用范围", "Scope")}>
          <Button size="sm" variant={scope == null ? "secondary" : "ghost"} aria-pressed={scope == null}
            onPress={() => switchScope(null)}>{tr("所有设备", "All devices")}</Button>
          <Button size="sm" variant={scope != null ? "secondary" : "ghost"} aria-pressed={scope != null}
            isDisabled={!choices.size}
            onPress={() => switchScope(scope ?? (choices.has(device) ? device : devices[0]?.key ?? [...choices.keys()][0]))}>
            {tr("指定设备", "Specific device")}
          </Button>
        </div>
        {scope != null && <Select className="studio-owner" aria-label={tr("编辑设备", "Device to edit")}
          value={scope} onChange={key => key != null && switchScope(String(key))}>
          <Select.Trigger><Select.Value /><Select.Indicator /></Select.Trigger>
          <Select.Popover><ListBox>
            {[...choices].map(([key, title]) => (
              <ListBox.Item key={key} id={key} textValue={title}>
                <span className="truncate" title={key}>{title}</span>
                {modified.has(key) && " •"}<ListBox.ItemIndicator />
              </ListBox.Item>
            ))}
          </ListBox></Select.Popover>
        </Select>}
        {!!copies.length && <Dropdown>
          <Button variant="secondary" size="sm" isDisabled={session.saving}>
            <Copy size={14} aria-hidden />{t("从设备复制")}<ChevronDown size={14} aria-hidden />
          </Button>
          <Dropdown.Popover className="tray-device-menu">
            <Dropdown.Menu aria-label={t("从设备复制")} onAction={key => {
              const item = copies.find(item => item.key === key)
              if (!item) return
              cancel()
              update(structuredClone(item.layout))
              select(-1)
            }}>
              <Dropdown.Section>
                <Header>{tr("只复制布局，设备数据不变。", "Copy only the layout. Device data stays the same.")}</Header>
                {copies.map(({ key, title, layout, dirty }) =>
                  <Dropdown.Item key={key} id={key} textValue={title}>
                    <Label className="min-w-0 truncate" title={title}>{title}</Label>
                    <span className="ms-auto text-xs text-muted shrink-0">
                      {dirty && tr("草稿 · ", "Draft · ")}
                      {tr(`${layout.items.length} 个图层`, `${layout.items.length} layers`)}
                    </span>
                  </Dropdown.Item>
                )}
              </Dropdown.Section>
            </Dropdown.Menu>
          </Dropdown.Popover>
        </Dropdown>}
        {scope == null && scopeNote}
        {changed && <AlertDialog>
          <Button className="ms-auto" variant="ghost" size="sm" isDisabled={session.saving}>{tr("放弃草稿", "Discard drafts")}</Button>
          <AlertDialog.Backdrop isKeyboardDismissDisabled={false}>
            <AlertDialog.Container>
              <AlertDialog.Dialog className="max-w-md">
                <AlertDialog.Header>
                  <AlertDialog.Heading>{tr("放弃所有未应用的卡片设计？", "Discard all unapplied card designs?")}</AlertDialog.Heading>
                </AlertDialog.Header>
                <AlertDialog.Body>
                  <p className="text-sm leading-6 text-muted">
                    {tr("将清除本窗口中所有设备的总览、托盘和悬停草稿。已应用的设计会保留。",
                      "This clears overview, tray and hover drafts for every device in this window. Applied designs are kept.")}
                  </p>
                </AlertDialog.Body>
                <AlertDialog.Footer>
                  <Button slot="close" variant="tertiary">{t("取消")}</Button>
                  <Button slot="close" variant="danger" onPress={discard}>{tr("放弃草稿", "Discard drafts")}</Button>
                </AlertDialog.Footer>
              </AlertDialog.Dialog>
            </AlertDialog.Container>
          </AlertDialog.Backdrop>
        </AlertDialog>}
      </div>
      {session.error && <p role="alert">{localizeMessage(session.error)}</p>}
      {tooLarge && <p role="alert">{tr("设计总大小超过 2 MiB，请减少图层或恢复部分设备跟随。", "Designs exceed 2 MiB. Remove layers or reset some overrides.")}</p>}
      <div className="studio-workbench">
        <div className="studio-editor">
          <div className="studio-preview">
            {scope != null ? scopeNote : <Select className="studio-example" aria-label={tr("预览设备", "Preview device")}
              value={d.key || "#sample"} onChange={k => setDevice(k === "#sample" ? "" : String(k))}>
              <Select.Trigger><Select.Value /><Select.Indicator /></Select.Trigger>
              <Select.Popover><ListBox>
                <ListBox.Item id="#sample" textValue={tr("示例数据", "Sample data")}>{tr("示例数据", "Sample data")}</ListBox.Item>
                {devices.map(v => <ListBox.Item key={v.key} id={v.key} textValue={labels.get(v.key)}>{labels.get(v.key)}</ListBox.Item>)}
              </ListBox></Select.Popover>
            </Select>}
            <div className="studio-size">
              {selected ? "X " + selected.x + "  Y " + selected.y + " · " + selected.w + " × " + selected.h :
                w + " × " + design.height}
            </div>
          </div>
          <div className="studio-stage" onPointerDown={() => select(-1)}>
            <div className="studio-art" ref={stage} tabIndex={0} aria-label={title}
              style={{ aspectRatio: w + "/" + design.height, maxWidth: w * 1.35 }}>
              <CardFace design={design} target={target} settings={snap.settings} d={d} updated={snap.updated} />
              {design.items.map((item, i) => (
                <button type="button" key={i} className="studio-hit" style={position(item, target, design.height, design.width)}
                  data-layer-kind={item.kind} aria-label={name(item.kind, target) + " " + (i + 1)} aria-pressed={i === index}
                  onPointerDown={e => start(e, { at: i })}
                  onClick={e => { if (e.detail === 0) select(i) }} />
              ))}
              {selected && <div className="studio-selection" style={position(selected, target, design.height, design.width)}>
                {overlapped && <div className="studio-grip" title={t("拖动所选图层")}
                  onPointerDown={e => start(e, { at: index })} />}
                {["nw", "sw", "ne", "se"].map(corner => <span key={corner} data-corner={corner}
                  onPointerDown={e => start(e, { at: index, corner })} />)}
              </div>}
              {!selected && design.outline?.map(([x, y], i) => (
                <span className="studio-node" key={i} style={{ left: x + "%", top: y + "%" }}
                  onPointerDown={e => start(e, { point: i })} />
              ))}
              {!selected && target === "hover" && <span className="studio-resize"
                title={tr("拖动调整弹窗宽高", "Drag to resize popup")}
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
            <span>{atLimit ? tr(`已达 ${limit} 个图层上限`, `${limit}-layer limit reached`) :
              tr("拖入或点击添加，拖动角点缩放。", "Drag or click to add. Drag corners to resize.")}</span>
            {target === "hover" && <Button variant="secondary" size="sm"
              isDisabled={!design.items.some(l => hoverControls.includes(l.kind))} onPress={() => {
                update(cardOnly(design))
                select(-1)
                stage.current?.focus({ preventScroll: true })
              }}>
              <ChevronsDownUp size={15} />{tr("只保留卡片", "Card only")}
            </Button>}
            <Button variant="ghost" size="sm" isDisabled={!design.items.length} onPress={() => {
              update({ ...design, items: [] })
              select(-1)
              stage.current?.focus({ preventScroll: true })
            }}>{tr("清空画布", "Clear canvas")}</Button>
          </div>
          <div className="studio-tools" data-hover-fields={target === "hover"}>
            {(target === "hover" ? hoverMaterials : materials).map(material)}
          </div>
          {target === "hover" && <div className="studio-tools studio-actions" data-hover-fields="true">
            {hoverControls.map(material)}
          </div>}
          <ShapeShelf disabled={atLimit} start={(e, shape) => start(e, { add: "shape", shape })}
            insert={shape => insert(add(design, "shape", undefined, undefined, shape))} />
          <p className="studio-hint">
            {target === "hover" && (snap.settings.pinned ? tr("取消固定浮窗后可查看单设备悬停详情。", "Unpin the panel to view a device on hover.") :
              snap.settings.hover === false ? tr("请在“托盘 → 显示规则”中打开“悬停显示电量”。", "Enable hover previews in Tray → Visibility.") :
              tr("单设备图标使用此画布，合并图标和固定浮窗使用托盘弹窗。", "Individual icons use this canvas. Shared icons and pinned panels use the tray list."))}{" "}
            {!base && target !== "hover" && (
              dirty(target) ? tr("应用后恢复内置卡片。", "Apply to restore built-in cards.") :
              tr("正在预览可编辑模板。", "Previewing the starter template."))}{" "}
            {tr("方向键微调，Alt + 方向键缩放，Delete 删除，Ctrl + S 应用设计。", "Arrows move, Alt + arrows resize, Delete removes, Ctrl + S applies edits.")}
            {design.items.some(l => l.kind === "runtime") && !snap.settings.record && " " + t("需先开启电量记录。")}
          </p>
        </div>
        <Inspector key={JSON.stringify([scope, target])} design={design} index={index} target={target}
          separated={separated}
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
