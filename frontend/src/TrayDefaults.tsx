import { useEffect, useState } from "react"
import { Button, Card, Dropdown, Label, ListBox, Select, Switch } from "@heroui/react"
import { Battery, Check, ChevronDown, ChevronLeft, ChevronRight, Layers, Mouse, PencilRuler, RotateCcw, ZoomIn, ZoomOut } from "lucide-react"
import { deviceIcon } from "./Devices"
import { Options, faceHint, iconColors as colors, meterFaces as faces, symbolFaces as symbols } from "./DeviceDisplay"
import { ConfirmAction } from "./Feedback"
import { IconPreview, type IconLayout } from "./IconLayout"
import { IconStudio } from "./IconStudio"
import { Meter, previewMeters, type MeterImage } from "./Levels"
import { sampleDevice } from "./StudioSample"
import { localizeMessage, t } from "./i18n"
import { usePendingAppearance, useSwatch } from "./usePendingAppearance"
import { call, followSharedTray, hasTrayDesign, iconsVisible, type Device, type Settings, type Snapshot } from "./model"
import { formatReading } from "./reading"
import { useDarkMode } from "./useAppTheme"

type Props = {
  snap: Snapshot
  change: (patch: Partial<Settings>) => void
  save: (patch: Partial<Settings>) => Promise<void>
}
type Face = Settings["tray_style"]
const sampleCount = 8
const common = "default"
const deviceId = (d: Device) => "device:" + d.key
type Preview = { source: string | null; icons: [string | null, number[]][]; visibility?: string }
const examples = ["mouse", "keyboard", "microphone", "headset", "gamepad"]

function Source({ devices, focus, set }: {
  devices: Device[]; focus?: string | null; set: (key: string | null) => void
}) {
  const options = devices.filter(d => d.pref.display_location !== "taskbar" && !d.pref.hidden)
  const absent = !!focus && !options.some(d => d.key === focus)
  return <div className="tray-source">
    <p>{t("电量来源")}</p>
    <Select className="w-full min-w-0" aria-label={t("电量来源")} value={focus ? "device:" + focus : "auto"}
      onChange={id => { if (typeof id === "string") set(id === "auto" ? null : id.slice(7)) }}>
      <Select.Trigger className="w-full min-w-0">
        <Select.Value className="truncate" /><Select.Indicator />
      </Select.Trigger>
      <Select.Popover>
        <ListBox>
          <ListBox.Item id="auto" textValue={t("自动显示最低电量")}>
            {t("自动显示最低电量")}<ListBox.ItemIndicator />
          </ListBox.Item>
          {absent && <ListBox.Item id={"device:" + focus} textValue={t("优先设备暂不可用")} isDisabled>
            {t("优先设备暂不可用")}
          </ListBox.Item>}
          {options.map(d => <ListBox.Item key={d.key} id={"device:" + d.key} textValue={d.title}>
            <span className="min-w-0 break-words">{d.title}</span><ListBox.ItemIndicator />
          </ListBox.Item>)}
        </ListBox>
      </Select.Popover>
    </Select>
  </div>
}

function Presets({ style, color: committed, kind, dark, setStyle, setColor }: {
  style: Face; color: string; kind?: string; dark: boolean
  setStyle: (next: Face) => void; setColor: (next: string) => void
}) {
  const [samples, setSamples] = useState<MeterImage[]>([])
  const [color, paint, flush] = useSwatch(committed, setColor)
  useEffect(() => {
    let canceled = false
    const timer = setTimeout(() => {
      const sample = async (style: Face, symbol?: string) =>
        (await previewMeters({ levels: [20, 10, 5], style, color, kind: symbol, percent: 76, light: !dark }))[0]
      void Promise.all([
        ...faces.map(([style]) => sample(style)),
        ...symbols.flatMap(([style]) => (kind ? [kind] : examples).map(icon => sample(style, icon))),
      ]).then(data => { if (!canceled) setSamples(data) }).catch(() => {
        if (!canceled) setSamples([])
      })
    }, 45)
    return () => { canceled = true; clearTimeout(timer) }
  }, [color, dark, kind])
  const single = !!kind
  const colorTitle = t(style === "device" ? "电量条颜色" : "图标颜色")
  return <>
    <div className="tray-faces" role="group" aria-label={t("图标样式")} data-single={single}>
      {faces.map(([face, name], i) => <button key={face} aria-pressed={style === face}
        onClick={() => setStyle(face)}>
        {samples[i] ? <Meter pixels={samples[i]} size={26} /> : <Battery size={25} />}
        <span>{t(name)}</span>
      </button>)}
      {symbols.map(([face, label], row) => <button key={face} className={single ? undefined : "tray-device-face"}
        title={faceHint(face)} aria-pressed={style === face} onClick={() => setStyle(face)}>
        <span className="flex flex-wrap items-center justify-center gap-3" aria-hidden>
          {samples.length ? (kind ? [kind] : examples).map((name, i, list) =>
            <Meter key={name} pixels={samples[i + faces.length + row * list.length]} size={26} />
          ) : <Mouse size={24} />}
        </span>
        <span>{t(label)}</span>
      </button>)}
    </div>
    {style !== "classic" && <div className="tray-ink">
      <div className="display-field">
        <span>{colorTitle}</span>
        <code className="display-caption">{color.toUpperCase()}</code>
      </div>
      <div className="tray-swatches" role="group" aria-label={colorTitle}>
        {colors.map(c => <button key={c} aria-label={c} aria-pressed={color.toLowerCase() === c}
          style={{background: c}} onClick={() => paint(c, true)}>
          {color.toLowerCase() === c && <Check size={15} color="#14181b" strokeWidth={3} />}
        </button>)}
        <input type="color" value={color} aria-label={t("自定义颜色")} title={t("自定义颜色")}
          onChange={e => paint(e.target.value)} onBlur={flush} />
      </div>
      <p className="display-caption">{faceHint(style)}</p>
    </div>}
  </>
}

function template(single: boolean, layout: IconLayout | null, image: string | null): Partial<Settings> {
  return single ? { single_tray_layout: layout, single_tray_image: image }
    : { device_tray_layout: layout, device_tray_image: image }
}

type Design = { layout: IconLayout | null; image: string | null }

// Rust serializes layer fields in declaration order. JS insertion order can
// be different, especially after a user changes fonts or adds a shape.
function signature(layout?: IconLayout | null) {
  return JSON.stringify(layout ?? null, (_, value) => value && typeof value === "object" && !Array.isArray(value)
    ? Object.fromEntries(Object.keys(value).sort().map(k => [k, value[k]])) : value)
}

// Save-and-switch can reopen the same device (or inherit a just-saved
// template) before WebView2 receives the new snapshot. Keep only the
// affected fields until their matching snapshot arrives.
function useSavedDesigns(snap: Snapshot) {
  const [pending, setPending] = useState(new Map<string, Design>())
  const single = snap.settings.tray_mode !== "device"
  useEffect(() => {
    if (!pending.size) return
    const next = new Map(pending)
    for (const [id, design] of pending) {
      const s = snap.settings
      const pref = id === common ? null : snap.devices.find(d => deviceId(d) === id)?.pref
      const layout = pref ? pref.tray_layout : single ? s.single_tray_layout : s.device_tray_layout
      const image = pref ? pref.tray_image : single ? s.single_tray_image : s.device_tray_image
      if (pref === undefined || (pref && !design.layout ? !hasTrayDesign(pref)
        : (image ?? null) === design.image && signature(layout) === signature(design.layout))) next.delete(id)
    }
    if (next.size !== pending.size) setPending(current => current === pending ? next : current)
  }, [snap, pending, single])
  const draft = pending.get(common)
  const settings = draft ? { ...snap.settings, ...template(single, draft.layout, draft.image) } : snap.settings
  const devices = pending.size ? snap.devices.map(d => {
    const design = pending.get(deviceId(d))
    if (!design) return d
    const patch = design.layout ? { tray_layout: design.layout, tray_image: design.image } : followSharedTray
    return { ...d, pref: { ...d.pref, ...patch } }
  }) : snap.devices
  return { devices, settings, remember: (id: string, design: Design) => setPending(old => new Map(old).set(id, design)) }
}

function Profile({ snap, change, save }: Props) {
  const { devices, settings, remember } = useSavedDesigns(snap)
  const [s, stage] = usePendingAppearance(settings)
  const [error, fail] = useState("")
  async function choose(patch: Partial<Settings>) {
    const rollback = stage(patch)
    fail("")
    try {
      await save(patch)
    } catch (e) {
      rollback()
      fail(localizeMessage(e))
    }
  }
  const single = s.tray_mode !== "device"
  const dark = useDarkMode(s.dark)
  const [preview, show] = useState<Preview & { page: number }>()
  const [editing, edit] = useState<{ id: string; device: Device }>()
  const [large, enlarge] = useState(true)
  const [requested, go] = useState(0)
  const style = single ? s.tray_style || "classic" : s.device_tray_style || "device"
  const color = single ? s.tray_color || colors[0] : s.device_tray_color || "#58a6ff"
  const layout = single ? s.single_tray_layout : s.device_tray_layout
  const image = single ? s.single_tray_image : s.device_tray_image
  const tray = devices.filter(d => iconsVisible(d, s) && d.pref.display_location !== "taskbar")
  const available = devices.filter(d => !d.pref.hidden && d.pref.display_location !== "taskbar")
  const pages = single ? 1 : Math.max(1, Math.ceil(tray.length / sampleCount))
  const page = Math.min(requested, pages - 1)
  const source = tray.find(d => d.key === preview?.source)
  const inherited = available.filter(d => !hasTrayDesign(d.pref))
  const example = (single ? source : inherited[0]) ?? tray[0] ?? sampleDevice()
  const shared = (d: Device): Device => ({ ...d, pref: { ...d.pref, tray_style: style, tray_icon: null,
    tray_color: color, tray_layout: layout, tray_image: image } })
  const varies = layout?.items.some(l => l.kind === "name" || l.kind === "history" || (l.kind === "icon" && !l.icon))
  const samples = !single && varies && inherited.length ? inherited.slice(0, 5).map(shared) : [shared(example)]
  // Hold the source steady when the lowest battery changes mid-edit.
  // The same device can still receive new history while the studio is open.
  const live = editing && (devices.find(d => d.key === editing.device.key) ?? editing.device)
  const individual = !!editing && editing.id !== common
  const custom = individual && live && hasTrayDesign(live.pref)
  function open(id: string) {
    const device = id === common ? example : available.find(item => deviceId(item) === id)
    if (device) edit({ id, device })
  }
  async function write(id: string, design: Design) {
    const { layout, image } = design
    if (id === common) await save(template(single, layout, image))
    else {
      const patch = layout ? { tray_layout: layout, tray_image: image } : followSharedTray
      await call("device", { key: id.slice("device:".length), patch })
    }
    remember(id, design)
  }
  const choices = [
    { id: common, label: t("通用样式（跟随默认的设备）") },
    ...available.map(d => ({ id: deviceId(d), label: t("仅此设备") + " · " + d.title })),
  ]
  if (editing && !choices.some(c => c.id === editing.id)) {
    choices.push({ id: editing.id, label: t("仅此设备") + " · " + editing.device.title })
  }
  const describe = (d?: Device) => d ? d.title + " · " +
    (d.holding && !d.level ? "≈" : "") + formatReading(d) : t("暂无实时读数")
  const heading = t(single ? "合并图标" : "通用样式")
  useEffect(() => {
    let disposed = false
    const timer = setTimeout(() => {
      void call<Preview>("preview_tray_slots", { light: !dark, offset: page * sampleCount }).then(data => {
        if (!disposed && data?.icons) show({ ...data, page })
      }).catch(() => { if (!disposed) show(undefined) })
    }, 60)
    return () => { clearTimeout(timer); disposed = true }
  }, [snap, dark, page])
  return <>
    <div className="tray-logic">
      <Options label={t("托盘模式")} value={s.tray_mode ?? "single"}
        choices={[["single", "单个图标"], ["device", "每台设备一个图标"]]}
        select={tray_mode => { if (tray_mode !== s.tray_mode) change({ tray_mode }) }} />
      {single ? <Source devices={devices} focus={s.tray_focus} set={tray_focus => change({ tray_focus })} />
        : <Switch className="w-full" aria-label={t("自动显示托盘图标")} isSelected={s.tray_auto_show ?? true}
            onChange={tray_auto_show => void choose({ tray_auto_show })}>
            <Switch.Content className="w-full justify-between gap-2">
              <span>{t("自动显示托盘图标")}</span>
              <Switch.Control><Switch.Thumb /></Switch.Control>
            </Switch.Content>
          </Switch>}
      {!single && s.tray_auto_show && preview?.visibility === "unavailable" &&
        <p className="display-caption" role="status">{t("Windows 未确认全部图标可见。可从隐藏图标菜单拖到通知区域。")}</p>}
      <div className="tray-preview">
        <div className="display-field">
          <span>{t("托盘预览")}</span>
          <Button size="sm" variant="ghost" onPress={() => enlarge(!large)}>
            {large ? <ZoomOut size={14} /> : <ZoomIn size={14} />}
            {t(large ? "查看原尺寸" : "放大至两倍")}
          </Button>
        </div>
        <div className="tray-current" role="group" aria-label={t("当前托盘")}
          data-slots={tray.length ? single ? 1 : tray.length : 0}>
          {tray.length === 0 ? <span className="display-caption">{t("当前仅保留应用菜单图标。")}</span>
            : single ? <span role="img" aria-label={describe(source)} title={describe(source)}>
              <Meter pixels={preview?.icons[0]?.[1]} size={large ? 32 : 16} />
            </span> : preview?.page === page && preview.icons.map(([key, pixels]) => {
              const device = tray.find(d => d.key === key)
              return device && <Button size="sm" variant="ghost" isIconOnly key={key}
                aria-label={t("设计托盘图标") + " · " + device.title}
                data-device-icon={key} onPress={() => open(deviceId(device))}>
                <span title={describe(device)}><Meter pixels={pixels} size={large ? 32 : 16} /></span>
              </Button>
            })}
        </div>
        {!single && <div className="tray-preview-meta">
          <span className="display-caption">
            {t("跟随通用")} {inherited.length} · {t("独立设计")} {available.length - inherited.length}
          </span>
          {pages > 1 && <div>
            <Button variant="ghost" size="sm" isIconOnly aria-label={t("上一组图标")}
              isDisabled={!page} onPress={() => go(page - 1)}><ChevronLeft size={14} /></Button>
            <span className="display-caption">{page + 1} / {pages}</span>
            <Button variant="ghost" size="sm" isIconOnly aria-label={t("下一组图标")}
              isDisabled={page + 1 >= pages} onPress={() => go(page + 1)}><ChevronRight size={14} /></Button>
          </div>}
        </div>}
      </div>
      <p className="display-caption">{single
        ? t(s.tray_focus ? "优先设备没有可用读数时，暂时显示最低电量。悬停查看托盘设备列表。"
          : "所有参与托盘的设备共用一个图标。悬停查看列表，单击打开总览。")
        : t("点图标单独设计。修改通用样式会保留独立设计。")}</p>
      <div className="tray-actions">
        {!single && <Dropdown>
          <Button className="tray-design" isDisabled={!available.length}>
            {t("选择设备设计")}<ChevronDown size={15} />
          </Button>
          <Dropdown.Popover className="tray-device-menu">
            <Dropdown.Menu aria-label={t("选择设备设计")} onAction={id => open(String(id))}>
              {available.map(d => {
                const Icon = deviceIcon(d)
                return <Dropdown.Item key={d.key} id={deviceId(d)} textValue={d.title}>
                  <Icon size={16} className="shrink-0" aria-hidden />
                  <Label className="min-w-0 truncate">{d.title}</Label>
                  <span className="text-xs text-muted shrink-0">{t(hasTrayDesign(d.pref) ? "独立设计" : "跟随通用")}</span>
                </Dropdown.Item>
              })}
            </Dropdown.Menu>
          </Dropdown.Popover>
        </Dropdown>}
        <Button className="tray-design" variant="secondary" onPress={() => open(common)}>
          <PencilRuler size={16} />{t(single ? "设计合并图标" : "设计通用样式")}
        </Button>
      </div>
    </div>
    <div className="tray-design-profile">
      {error && <p role="alert" className="text-danger">{error}</p>}
      <div className="display-field">
        <strong>{heading}</strong>
        {layout && <ConfirmAction title={t("清除这份图层设计？")} accept={t("恢复预设")} description={heading}
          onConfirm={() => {
            fail("")
            void write(common, { layout: null, image: null }).catch(e => fail(localizeMessage(e)))
          }}>
          <Button variant="ghost" size="sm"><RotateCcw size={14} />{t("恢复预设")}</Button>
        </ConfirmAction>}
      </div>
      {layout ? <div className="channel-result">
        <div className="display-field display-caption">
          <span className="flex items-center gap-1"><Layers size={14} />{t("图层")} · {layout.items.length}</span>
          <span>{t("示例电量")} · 76%</span>
        </div>
        {[true, false].map(onDark => <div className="channel-backdrop tray-template-samples" key={String(onDark)} data-dark={onDark}>
          {samples.map(sample => <div key={sample.key} title={sample.title}>
            <IconPreview d={sample} dock={false} image={image} layout={layout} percent={76} light={!onDark} />
          </div>)}
        </div>)}
      </div> : <Presets style={style} color={color} dark={dark}
        kind={single ? example.pref.display_icon ?? example.icon ?? example.kind : undefined}
        setStyle={face => void choose(single ? { tray_style: face } : { device_tray_style: face })}
        setColor={ink => void choose(single ? { tray_color: ink } : { device_tray_color: ink })} />}
    </div>
    {editing && live && <IconStudio key={editing.id} d={custom ? live : shared(live)}
      targets={single ? undefined : { value: editing.id, choices, select: open,
        follow: custom ? () => write(editing.id, { layout: null, image: null }) : undefined }}
      channelTitle={individual ? t("系统托盘图标") : heading} settings={s} dock={false} deferred={false}
      onClose={() => edit(undefined)}
      onSave={(layout, image) => write(editing.id, { layout, image })} />}
  </>
}

export function TrayDefaults(props: Props) {
  const mode = props.snap.settings.tray_mode ?? "single"
  return <Card className="personal-panel tray-defaults" data-tray-mode={mode}>
    <Card.Title className="settings-title flex items-center gap-2">
      <Battery size={17} aria-hidden />{t("托盘默认样式")}
    </Card.Title>
    <div className="tray-profiles"><Profile key={mode} {...props} /></div>
  </Card>
}
