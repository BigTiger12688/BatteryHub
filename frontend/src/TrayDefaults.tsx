import { useEffect, useRef, useState } from "react"
import { Button, Card, ListBox, Select } from "@heroui/react"
import { Battery, Check, Layers, Mouse, PencilRuler, RotateCcw } from "lucide-react"
import { Options, iconColors as colors } from "./DeviceDisplay"
import { ConfirmAction } from "./Feedback"
import { IconPreview, type IconLayout } from "./IconLayout"
import { IconStudio } from "./IconStudio"
import { Meter } from "./Levels"
import { sampleDevice } from "./StudioSample"
import { t } from "./i18n"
import { call, hasTrayDesign, iconsVisible, type Device, type Settings, type Snapshot } from "./model"
import { formatReading } from "./reading"
import { useDarkMode } from "./useAppTheme"

type Props = {
  snap: Snapshot
  change: (patch: Partial<Settings>) => void
  save: (patch: Partial<Settings>) => Promise<void>
}
type Face = Settings["tray_style"]
type Preview = { source: string | null; icons: [string | null, number[]][] }
const faces = [["classic", "经典"], ["battery", "彩色电池"], ["ring", "圆环"], ["number", "数字"]] as const
const symbols = [["device", "设备图标"], ["glyph", "彩色线稿"]] as const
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
  const [samples, setSamples] = useState<number[][]>([])
  const [swatch, setSwatch] = useState<string>()
  const color = swatch ?? committed
  const pending = useRef<{ timer: number; save: () => void } | undefined>(undefined)
  function flush() {
    const job = pending.current
    if (!job) return
    pending.current = undefined
    clearTimeout(job.timer)
    job.save()
  }
  // A native picker sends many changes. Flush the last one to the originating
  // mode when it closes or the user switches modes immediately.
  useEffect(() => () => flush(), [])
  useEffect(() => { if (!pending.current) setSwatch(undefined) }, [committed])
  function paint(next: string, now = false) {
    setSwatch(next)
    clearTimeout(pending.current?.timer)
    const save = () => setColor(next)
    pending.current = { timer: window.setTimeout(flush, 200), save }
    if (now) flush()
  }
  useEffect(() => {
    let canceled = false
    const timer = setTimeout(() => {
      const sample = async (style: Face, symbol?: string) =>
        (await call<number[][]>("preview_meters", { levels: [20, 10, 5], style, color, kind: symbol, percent: 76, light: !dark }))[0]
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
  return <>
    <div className="tray-faces" role="group" aria-label={t("图标样式")} data-single={single}>
      {faces.map(([face, name], i) => <button key={face} aria-pressed={style === face}
        onClick={() => setStyle(face)}>
        {samples[i] ? <Meter pixels={samples[i]} size={26} /> : <Battery size={25} />}
        <span>{t(name)}</span>
      </button>)}
      {symbols.map(([face, label], row) => <button key={face} className={single ? undefined : "tray-device-face"}
        aria-pressed={style === face} onClick={() => setStyle(face)}>
        <span className="flex flex-wrap items-center justify-center gap-3" aria-hidden>
          {samples.length ? (kind ? [kind] : examples).map((name, i, list) =>
            <Meter key={name} pixels={samples[i + faces.length + row * list.length]} size={single ? 26 : 22} />
          ) : <Mouse size={24} />}
        </span>
        <span>{t(label)}</span>
      </button>)}
    </div>
    {style !== "classic" && <div className="tray-ink">
      <div className="display-field">
        <span>{t("图标颜色")}</span>
        <code className="display-caption">{color.toUpperCase()}</code>
      </div>
      <div className="tray-swatches" role="group" aria-label={t("图标颜色")}>
        {colors.map(c => <button key={c} aria-label={c} aria-pressed={color.toLowerCase() === c}
          style={{background: c}} onClick={() => paint(c, true)}>
          {color.toLowerCase() === c && <Check size={15} color="#14181b" strokeWidth={3} />}
        </button>)}
        <input type="color" value={color} aria-label={t("自定义颜色")} title={t("自定义颜色")}
          onChange={e => paint(e.target.value)} onBlur={flush} />
      </div>
      <p className="display-caption">{t(style === "device" ? single ? "显示电量来源的设备图案，底部短线表示电量。" : "每台设备按类型显示图标，底部短线表示电量。"
        : style === "glyph" ? "仅显示设备轮廓，低电时变色。悬停查看电量。" : "低电量时自动改用黄、橙、红三档警示色。")}</p>
    </div>}
  </>
}

function template(single: boolean, layout: IconLayout | null, image: string | null): Partial<Settings> {
  return single ? { single_tray_layout: layout, single_tray_image: image }
    : { device_tray_layout: layout, device_tray_image: image }
}

function Profile({ snap, change, save }: Props) {
  const { settings: s, devices } = snap
  const single = s.tray_mode !== "device"
  const dark = useDarkMode(s.dark)
  const [preview, show] = useState<Preview>()
  const [editing, edit] = useState<Device>()
  const style = single ? s.tray_style || "classic" : s.device_tray_style || "device"
  const color = single ? s.tray_color || colors[0] : s.device_tray_color || "#58a6ff"
  const layout = single ? s.single_tray_layout : s.device_tray_layout
  const image = single ? s.single_tray_image : s.device_tray_image
  const tray = devices.filter(d => iconsVisible(d, s) && d.pref.display_location !== "taskbar")
  const source = tray.find(d => d.key === preview?.source)
  const inherited = tray.filter(d => !hasTrayDesign(d.pref))
  const example = (single ? source : inherited[0]) ?? tray[0] ?? sampleDevice()
  const sample: Device = { ...example, pref: { ...example.pref, tray_icon: null,
    tray_color: color, tray_layout: layout, tray_image: image } }
  const heading = t(single ? "合并图标" : "逐台默认图标")
  useEffect(() => {
    let disposed = false
    const timer = setTimeout(() => {
      void call<Preview>("preview_tray_slots", { light: !dark }).then(data => {
        if (!disposed && data?.icons) show(data)
      }).catch(() => { if (!disposed) show(undefined) })
    }, 60)
    return () => { clearTimeout(timer); disposed = true }
  }, [snap, dark])
  return <>
    <div className="tray-logic">
      <Options label={t("托盘模式")} value={s.tray_mode ?? "single"}
        choices={[["single", "单个图标"], ["device", "每台设备一个图标"]]}
        select={tray_mode => { if (tray_mode !== s.tray_mode) change({ tray_mode }) }} />
      {single && <Source devices={devices} focus={s.tray_focus} set={tray_focus => change({ tray_focus })} />}
      <div className="tray-current" aria-label={t("当前托盘")} data-slots={tray.length ? single ? 1 : tray.length : 0}>
        {tray.length === 0 ? <span className="display-caption">{t("当前仅保留应用菜单图标。")}</span>
          : single ? <>
            <Meter pixels={preview?.icons[0]?.[1]} size={28} />
            <div className="min-w-0">
              <strong className="block truncate" title={source?.title}>{source?.title ?? t("暂无实时读数")}</strong>
              <span className="display-caption">{t("合并设备")} · {tray.length}</span>
            </div>
            {source && <strong className="ml-auto">{source.holding && !source.level ? "≈" : ""}{formatReading(source)}</strong>}
          </> : <>
            {preview?.icons.map(([key, pixels]) => {
              const d = tray.find(device => device.key === key)
              return d && <div key={d.key} title={d.title} aria-label={d.title}>
                <Meter pixels={pixels} size={24} />
              </div>
            })}
            {tray.length > 8 && <span>+{tray.length - 8}</span>}
            <p className="display-caption w-full">{t("使用默认设计")} {inherited.length} · {t("独立设计")} {tray.length - inherited.length}</p>
          </>}
      </div>
      <p className="display-caption">{single
        ? t(s.tray_focus ? "优先设备没有可用读数时，暂时显示最低电量。悬停查看托盘设备列表。"
          : "所有参与托盘的设备共用一个图标。悬停查看列表，单击打开总览。")
        : t("每台设备单独显示，悬停查看对应详情。已单独设计的图标保留自己的外观。")}</p>
      <Button className="tray-design" variant="secondary" onPress={() => edit(sample)}>
        <PencilRuler size={16} />{t(single ? "设计合并图标" : "设计逐台默认图标")}
      </Button>
    </div>
    <div className="tray-design-profile">
      <div className="display-field">
        <strong>{heading}</strong>
        {layout && <ConfirmAction title={t("清除这份图层设计？")} accept={t("恢复预设")} description={heading}
          onConfirm={() => change(template(single, null, null))}>
          <Button variant="ghost" size="sm"><RotateCcw size={14} />{t("恢复预设")}</Button>
        </ConfirmAction>}
      </div>
      {layout ? <div className="channel-result">
        <div className="display-field display-caption">
          <span className="flex items-center gap-1"><Layers size={14} />{t("图层")} · {layout.items.length}</span>
          <span>{t("示例电量")} · 76%</span>
        </div>
        {[true, false].map(onDark => <div className="channel-backdrop" key={String(onDark)} data-dark={onDark}>
          <div style={{ width: 56, height: 56 }}>
            <IconPreview d={sample} dock={false} image={image} layout={layout} percent={76} />
          </div>
        </div>)}
      </div> : <Presets style={style} color={color} dark={dark}
        kind={single ? example.pref.display_icon ?? example.icon ?? example.kind : undefined}
        setStyle={face => change(single ? { tray_style: face } : { device_tray_style: face })}
        setColor={ink => change(single ? { tray_color: ink } : { device_tray_color: ink })} />}
    </div>
    {editing && <IconStudio d={editing} channelTitle={heading} settings={s} dock={false} deferred={false}
      onClose={() => edit(undefined)}
      onSave={async (next, artwork) => {
        await save(template(single, next, artwork))
        edit(undefined)
      }} />}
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
