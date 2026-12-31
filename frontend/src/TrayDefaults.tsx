import { ResetDeviceIcons } from "./ResetDeviceIcons"
import { InlineSample } from "./NativeBadgePreview"
import { defaultDeviceTrayStyle, inlineFace } from "./IconPresets"
import { useTrayVersion } from "./pixelRatio"
import { SliderControl } from "./GameOverlaySettings"
import { StyleFiles } from "./StyleFiles"
import { trayFile } from "./styleDocument"
import { useEffect, useState } from "react"
import { Autocomplete, Button, Card, Dropdown, Label, ListBox, Select, Switch } from "@heroui/react"
import { deviceMatcher } from "./deviceMatcher"
import { DeviceSearch } from "./DeviceSearch"
import { Battery, ChevronDown, ChevronLeft, ChevronRight, Layers, Mouse, PencilRuler, RotateCcw, ZoomIn, ZoomOut } from "lucide-react"
import { deviceIcon } from "./Devices"
import { OutlineChoice, Options, faceHint, meterFaces as faces, symbolFaces as symbols } from "./DeviceDisplay"
import { PresetPalette, type Foregrounds } from "./IconPalette"
import { ConfirmAction } from "./Feedback"
import { IconPreview } from "./IconLayout"
import { activeRule } from "./batteryRules"
import { IconStudio } from "./IconStudio"
import { Meter, presetSize, symbolPresetSize, previewMeters, usePresetSides, type MeterImage } from "./Levels"
import { sampleDevice } from "./StudioSample"
import { common, deviceId, template, useSavedDesigns, type Design } from "./useIconDesigns"
import { localizeMessage, t } from "./i18n"
import { usePendingAppearance, useSwatch } from "./usePendingAppearance"
import { call, hasTrayDesign, iconsVisible, type Device, type Settings, type Snapshot } from "./model"
import { iconReading } from "./reading"
import { useDarkMode } from "./useAppTheme"

type Props = {
  snap: Snapshot
  names: Map<string,string>
  change: (patch: Partial<Settings>) => void
  save: (patch: Partial<Settings>) => Promise<void>
}
type Face = Settings["tray_style"]
const sampleCount = 8
type Preview = { light?: boolean; source: string | null; icons: [string | null, number[]][]; visibility?: string }
const examples = ["mouse", "keyboard", "microphone", "headset", "gamepad"]

function Source({ devices, labels, focus, set }: {
  devices: Device[]; labels: Map<string,string>; focus?: string | null; set: (key: string | null) => void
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
          {options.map(d => <ListBox.Item key={d.key} id={"device:" + d.key} textValue={labels.get(d.key)}>
            <span className="min-w-0 break-words">{labels.get(d.key)}</span><ListBox.ItemIndicator />
          </ListBox.Item>)}
        </ListBox>
      </Select.Popover>
    </Select>
  </div>
}

export function IconPresets({ setInline, automaticBar, symbolColor, digitColor, setSymbol, setDigits, showDigits, dock = false, ringSymbol, ringTrack, rounded, ringWidth, symbolWeight, style, color: committed, kind, dark, levels: [low, critical, emergency], setStyle, setColor }: Foregrounds & {
  dock?: boolean; ringSymbol?: number; ringTrack?: number
  ringWidth?: number; symbolWeight?: number; rounded?: boolean
  levels: Settings["levels"]
  style: Face | "inline"; color: string; kind?: string; dark: boolean
  setInline?: () => void; automaticBar?: boolean
  setStyle: (next: Face) => void; setColor: (next: string) => void
}) {
  const { side, symbolSide } = usePresetSides()
  const [samples, setSamples] = useState<MeterImage[]>([])
  const [color, paint, flush] = useSwatch(committed, setColor)
  useEffect(() => {
    let canceled = false
    const timer = setTimeout(() => {
      // Keep two normal examples when possible, then show each configured alert level.
      const normal = Math.min(100, Math.max(75, low + 1))
      const readings = [100, normal, low, critical, emergency]
      const sample = async (style: Face, symbol?: string, percent = 76) =>
        (await previewMeters({ dock, symbolColor, digitColor, levels: [low, critical, emergency], style, color, kind: symbol, percent, light: !dark, side: symbol ? symbolSide : side }))[0]
      void Promise.all([
        ...faces.map(([style]) => sample(style)),
        ...symbols.flatMap(([style]) => (kind ? [kind] : examples).map((icon, i) =>
          sample(style, icon, kind ? 76 : readings[i]))),
      ]).then(data => { if (!canceled) setSamples(data) }).catch(() => {
        if (!canceled) setSamples([])
      })
    }, 45)
    return () => { canceled = true; clearTimeout(timer) }
  }, [color, symbolColor, digitColor, dark, kind, side, symbolSide, low, critical, emergency, rounded, ringWidth, symbolWeight, dock, ringSymbol, ringTrack])
  const single = !!kind
  const colorTitle = t(style === "halo" ? "电量环颜色" : style === "device" || style === "inline" ? "电量条颜色" : "图标颜色")
  return <>
    <div className="tray-faces" role="group" aria-label={t("图标样式")} data-single={single}>
      {dock && setInline && <Button variant="ghost" className="tray-device-face inline-level-face"
        aria-pressed={style === "inline"} onPress={setInline}>
        <span className="flex flex-wrap items-center justify-center gap-1" aria-hidden>
          {["mouse","headset","keyboard"].map((kind,i) =>
            <InlineSample key={kind} kind={kind} percent={[76,32,low][i]} light={!dark}
              color={automaticBar && color===committed ? null : color} symbolColor={symbolColor} digitColor={digitColor}
              metrics={[low,critical,emergency,rounded,symbolWeight]}/>)}
        </span>
        <span>{t(inlineFace[1])}</span>
      </Button>}
      {faces.map(([face, name], i) => <button key={face} aria-pressed={style === face}
        onClick={() => setStyle(face)}>
        {samples[i] ? <Meter pixels={samples[i]} size={presetSize} /> : <Battery size={25} />}
        <span>{t(name)}</span>
      </button>)}
      {symbols.map(([face, label], row) => <button key={face} className={single ? undefined : "tray-device-face"}
        title={faceHint(face)} aria-pressed={style === face} onClick={() => setStyle(face)}>
        <span className="flex flex-wrap items-center justify-center gap-3" aria-hidden>
          {samples.length ? (kind ? [kind] : examples).map((name, i, list) =>
            <Meter key={name} pixels={samples[i + faces.length + row * list.length]} size={symbolPresetSize} />
          ) : <Mouse size={24} />}
        </span>
        <span>{t(label)}</span>
      </button>)}
    </div>
    {(style !== "classic" || showDigits) && <div className="tray-ink">
      <PresetPalette key={style} style={style} light={!dark} active={style !== "classic"} showDigits={showDigits}
        symbolColor={symbolColor} digitColor={digitColor} setSymbol={setSymbol} setDigits={setDigits}
        label={colorTitle} color={color} paint={paint} flush={flush} />
      <p className="display-caption">{faceHint(style)}</p>
    </div>}
  </>
}

function Profile({ snap, names: labels, change, save }: Props) {
  const { devices, settings, remember, saveDevice, count, resetDevices } = useSavedDesigns(snap, false)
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
  const appDark = useDarkMode(s.dark)
  const dark = snap.taskbarLight == null ? appDark : !snap.taskbarLight
  const [preview, show] = useState<Preview & { page: number }>()
  const [editing, edit] = useState<{ id: string; device: Device }>()
  const trayVersion = useTrayVersion()
  const [large, enlarge] = useState(false)
  const [requested, go] = useState(0)
  const style = single ? s.tray_style || "classic" : s.device_tray_style || defaultDeviceTrayStyle
  const color = single ? s.tray_color || "#22c55e" : s.device_tray_color || "#58a6ff"
  const symbolColor = single ? s.tray_symbol_color : s.device_tray_symbol_color
  const digitColor = single ? s.tray_digit_color : s.device_tray_digit_color
  const layout = single ? s.single_tray_layout : s.device_tray_layout
  const image = single ? s.single_tray_image : s.device_tray_image
  const tray = devices.filter(d => iconsVisible(d, s) && d.pref.display_location !== "taskbar")
  const selectable = devices.filter(d => !d.pref.hidden)
  const targets = new Map(selectable.map(d => [deviceId(d), d]))
  const available = selectable.filter(d => d.pref.display_location !== "taskbar")
  const inactive = (d: Device) => d.pref.display_location === "taskbar" ? t("仅任务栏")
    : !iconsVisible(d, s) ? t("图标已隐藏") : ""
  const targetName = (d: Device) => (labels.get(d.key) ?? d.title) + (inactive(d) ? " · " + inactive(d) : "")
  const pages = single ? 1 : Math.max(1, Math.ceil(tray.length / sampleCount))
  const page = Math.min(requested, pages - 1)
  const source = tray.find(d => d.key === preview?.source)
  const inherited = available.filter(d => !hasTrayDesign(d.pref))
  const example = (single ? source : inherited[0]) ?? tray[0] ?? sampleDevice()
  const shared = (d: Device): Device => ({ ...d, pref: { ...d.pref, tray_style: style, tray_icon: null,
    tray_symbol_color: symbolColor, tray_digit_color: digitColor, tray_color: color, tray_layout: layout, tray_image: image } })
  const varies = layout?.rules?.length || layout?.items.some(l => l.kind === "name" || l.kind === "history" || (l.kind === "icon" && !l.icon))
  const samples = !single && varies && inherited.length ? inherited.slice(0, 5).map(shared) : [shared(example)]
  // Hold the source steady when the lowest battery changes mid-edit.
  // The same device can still receive new history while the studio is open.
  const live = editing && (devices.find(d => d.key === editing.device.key) ?? editing.device)
  const individual = !!editing && editing.id !== common
  const custom = individual && live && hasTrayDesign(live.pref)
  function open(id: string) {
    const device = id === common ? example : selectable.find(item => deviceId(item) === id)
    if (device) edit({ id, device })
  }
  async function write(id: string, design: Design) {
    if (id !== common) return saveDevice(id, design)
    await save(template(single, design))
    remember(id, design)
  }
  const choices = [
    { id: common, label: t("通用样式（跟随默认的设备）") },
    ...selectable.map(d => ({ id: deviceId(d), label: t("仅此设备") + " · " + targetName(d) })),
  ]
  if (editing && !choices.some(c => c.id === editing.id)) {
    choices.push({ id: editing.id, label: t("仅此设备") + " · " + editing.device.title })
  }
  const describe = (d?: Device) => d ? targetName(d) + " · " + iconReading(d) : t("暂无实时读数")
  const heading = t(single ? "合并图标" : "通用样式")
  useEffect(() => {
    let disposed = false
    const timer = setTimeout(() => {
      void call<Preview>("preview_tray_slots", { light: !dark, offset: page * sampleCount, enlarged: large }).then(data => {
        if (!disposed && data?.icons) show({ ...data, page })
      }).catch(() => { if (!disposed) show(undefined) })
    }, 60)
    return () => { clearTimeout(timer); disposed = true }
  }, [snap, dark, page, trayVersion, large])
  return <>
    <div className="tray-logic">
      <Options label={t("托盘模式")} value={s.tray_mode ?? "single"}
        choices={[["single", "单个图标"], ["device", "每台设备一个图标"]]}
        select={tray_mode => { if (tray_mode !== s.tray_mode) change({ tray_mode }) }} />
      {single ? <Source devices={devices} labels={labels} focus={s.tray_focus} set={tray_focus => change({ tray_focus })} />
        : <Switch className="w-full" aria-label={t("自动显示托盘图标")} isSelected={s.tray_auto_show ?? true}
            onChange={tray_auto_show => void choose({ tray_auto_show })}>
            <Switch.Content className="w-full justify-between gap-2">
              <span>{t("自动显示托盘图标")}</span>
              <Switch.Control><Switch.Thumb /></Switch.Control>
            </Switch.Content>
          </Switch>}
      {!single && s.tray_auto_show !== false && preview?.visibility === "unavailable" &&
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
          style={tray.length ? { background: (preview?.light ?? !dark) ? "#e9edf3" : "#202124" } : undefined}
          data-slots={tray.length ? single ? 1 : tray.length : 0}>
          {tray.length === 0 ? <span className="display-caption">{t("当前仅保留应用菜单图标。")}</span>
            : single ? <Button size="sm" variant="ghost" isIconOnly
              aria-label={t("设计合并图标") + " · " + describe(source)} onPress={() => open(common)}>
              <span role="img" aria-label={describe(source)} title={describe(source)}>
                <Meter pixels={preview?.icons[0]?.[1]} />
              </span>
            </Button> : preview?.page === page && preview.icons.map(([key, pixels]) => {
              const device = tray.find(d => d.key === key)
              return device && <Button size="sm" variant="ghost" isIconOnly key={key}
                aria-label={t("设计托盘图标") + " · " + targetName(device)}
                data-device-icon={key} onPress={() => open(deviceId(device))}>
                <span title={describe(device)}><Meter pixels={pixels} /></span>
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
          <Button className="tray-design" isDisabled={!selectable.length}>
            {t("选择设备设计")}<ChevronDown size={15} />
          </Button>
          <Dropdown.Popover className="tray-device-menu tray-device-picker">
            <Autocomplete.Filter filter={(_, query, node) => {
              const d = targets.get(String(node.key))
              return !!d && deviceMatcher(query, t)(d, targetName(d))
            }}>
              <DeviceSearch autoFocus />
              <Dropdown.Menu aria-label={t("选择设备设计")} onAction={id => open(String(id))}
                renderEmptyState={() => <p className="display-caption p-3">{t("未找到设备")}</p>}>
                {selectable.map(d => {
                  const Icon = deviceIcon(d)
                  return <Dropdown.Item key={d.key} id={deviceId(d)} textValue={targetName(d)}>
                    <Icon size={16} className="shrink-0" aria-hidden />
                    <Label className="min-w-0 truncate" title={targetName(d)}>{labels.get(d.key)}</Label>
                    <span className="ms-auto text-xs text-muted shrink-0">{inactive(d) || t(hasTrayDesign(d.pref) ? "独立设计" : "跟随通用")}</span>
                  </Dropdown.Item>
                })}
              </Dropdown.Menu>
            </Autocomplete.Filter>
          </Dropdown.Popover>
        </Dropdown>}
        <Button className="tray-design" variant="secondary" onPress={() => open(common)}>
          <PencilRuler size={16} />{t(single ? "设计合并图标" : "设计通用样式")}
        </Button>
      </div>
      {!single && <ResetDeviceIcons count={count} reset={resetDevices} />}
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
          <span>{layout.rules?.length ? t("{n} 个条件").replace("{n}", String(layout.rules.length)) : t("示例电量") + " · 76%"}</span>
        </div>
        {[true, false].map(onDark => <div className="channel-backdrop tray-template-samples" key={String(onDark)} data-dark={onDark}>
          {samples.map(sample => {
            const rule = activeRule(layout.rules, sample)
            return <div key={sample.key} title={sample.title}>
              <IconPreview d={sample} dock={false} settings={s} image={rule ? rule.image : image} layout={rule?.design ?? layout}
                reading={layout.rules?.length && sample.key ? "device" : "sample"} percent={76} light={!onDark} />
            </div>
          })}
        </div>)}
      </div> : <IconPresets rounded={settings.tray_rounded_icons} ringWidth={settings.tray_ring_width} symbolWeight={settings.tray_symbol_weight} style={style} color={color} dark={dark} levels={(single && example.pref.levels) || s.levels}
        kind={single ? example.pref.display_icon ?? example.icon ?? example.kind : undefined}
        symbolColor={symbolColor} digitColor={digitColor}
        setSymbol={ink => void choose(single ? {tray_symbol_color:ink} : {device_tray_symbol_color:ink})}
        setDigits={ink => void choose(single ? {tray_digit_color:ink} : {device_tray_digit_color:ink})}
        setStyle={face => void choose(single ? { tray_style: face } : { device_tray_style: face })}
        setColor={ink => void choose(single ? { tray_color: ink } : { device_tray_color: ink })} />}
      {!layout && (style === "halo" || style === "device" || style === "glyph") && <>
        <div className="display-field">
          <OutlineChoice rounded={s.tray_rounded_icons ?? true} set={tray_rounded_icons => void choose({ tray_rounded_icons })} />
          <Button variant="ghost" size="sm" onPress={() => void choose({ tray_rounded_icons: true, tray_symbol_weight: 100, ...(style === "halo" && { tray_ring_width: 4 }) })}>
            <RotateCcw size={14} />{t("恢复默认")}
          </Button>
        </div>
        <div className="dock-tuning">
          {style === "halo" && <SliderControl label={t("电量环") + " · " + t("线宽")} min={3} max={10} unit="" value={s.tray_ring_width ?? 4}
            onCommit={tray_ring_width => void choose({ tray_ring_width })} />}
          <SliderControl label={t("图标线宽")} min={70} max={150} step={5} value={s.tray_symbol_weight ?? 100}
            onCommit={tray_symbol_weight => void choose({ tray_symbol_weight })} />
        </div>
      </>}
    </div>
    {editing && live && <IconStudio key={editing.id} d={custom ? live : shared(live)}
      sources={selectable} scope={single ? "single" : individual ? "device" : "shared"}
      names={labels}
      targets={single ? undefined : { value: editing.id, choices, select: open,
        follow: custom ? () => write(editing.id, { layout: null, image: null }) : undefined }}
      channelTitle={individual ? t("系统托盘图标") : heading} settings={single ? {...s, device_tray_symbol_color:null, device_tray_digit_color:null} : s} taskbarLight={!dark} dock={false} deferred={false}
      onClose={() => edit(undefined)}
      onSave={(layout, image) => write(editing.id, { layout, image })} />}
  </>
}

export function TrayDefaults(props: Props) {
  const mode = props.snap.settings.tray_mode ?? "single"
  return <Card className="personal-panel tray-defaults" data-tray-mode={mode}>
    <div className="flex flex-wrap items-center justify-between gap-2">
      <Card.Title className="settings-title flex items-center gap-2">
        <Battery size={17} aria-hidden />{t("托盘默认样式")}
      </Card.Title>
      <StyleFiles key={mode} kind={"tray-"+mode}
        data={props.snap.settings}
        parse={value=>trayFile(value,mode==="single")} apply={props.save} />
    </div>
    <div className="tray-profiles"><Profile key={mode} {...props} /></div>
  </Card>
}
