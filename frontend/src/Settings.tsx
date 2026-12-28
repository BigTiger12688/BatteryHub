import { microsoftStore } from "./distribution"
import { Feedback } from "./Feedback"
import { t, localizeMessage, dateLocale } from "./i18n"
import { LevelSettings } from "./Levels"
import { CardStudio, type CardEntry } from "./CardStudio"
import type { CardSession } from "./CardStudioSession"
import { readLayouts } from "./CardStudioLayout"
import { ThemePicker } from "./ThemePicker"
import { TraySettings, type TrayView } from "./Personalization"
import { ShortcutSettings } from "./ShortcutSettings"
import { SoundSettings, SoundShortcut } from "./SoundSettings"
import { useEffect, useMemo, useState, type ReactNode } from "react"
import {
  Alert,
  AlertDialog,
  Button,
  Card,
  Input,
  ListBox,
  NumberField,
  Select,
  Spinner,
  Switch,
  Tabs,
} from "@heroui/react"
import {
  Bell,
  ChevronRight,
  CircleHelp,
  Database,
  Download,
  FileText,
  FolderOpen,
  History,
  Languages,
  Plus,
  RefreshCw,
  ScanLine,
  SlidersHorizontal,
  Trash2,
  X,
  type LucideIcon,
} from "lucide-react"
import { action, call, type Settings, type Snapshot, type UpdateResult } from "./model"

type Patch = (patch: Partial<Settings>) => void
type Item = [string, string]
type Usb = { name: string; vid: number; pid: number }
type Run = (name: string, data?: Record<string, unknown>) => void
type GroupProps = { snap: Snapshot; change: Patch }

function Section({
  title,
  icon: Icon,
  children,
}: {
  title: string
  icon: LucideIcon
  children: ReactNode
}) {
  return (
    <Card className="settings-section min-w-0 gap-1 px-5 pt-5 pb-2">
      <div className="settings-title mb-1 flex items-center gap-2">
        <Icon size={17} aria-hidden className="text-muted" />
        <Card.Title>{title}</Card.Title>
      </div>
      <div className="divide-y divide-separator">{children}</div>
    </Card>
  )
}

function Row({ title, hint, children }: { title: string; hint?: string; children: ReactNode }) {
  return (
    <div className="setting-row flex min-w-0 flex-wrap items-center justify-between gap-x-4 gap-y-2 py-3">
      <div className="min-w-0 flex-1 basis-40">
        <div className="text-sm font-medium">{title}</div>
        {hint && <div className="mt-1 text-xs leading-5 text-muted [overflow-wrap:anywhere]">{hint}</div>}
      </div>
      {children}
    </div>
  )
}

function Toggle({
  title,
  hint,
  value,
  disabled,
  set,
}: {
  title: string
  hint?: string
  value: boolean
  disabled?: boolean
  set: (value: boolean) => void
}) {
  return (
    <Row title={title} hint={hint}>
      <Switch aria-label={title} isSelected={value} onChange={set} isDisabled={disabled}>
        <Switch.Content>
          <Switch.Control>
            <Switch.Thumb />
          </Switch.Control>
        </Switch.Content>
      </Switch>
    </Row>
  )
}

export function Choice({
  label,
  options,
  value,
  set,
  disabled,
  wide = false,
  placeholder,
}: {
  label: string
  options: Item[]
  value: string | null
  set: (id: string) => void
  disabled?: boolean
  wide?: boolean
  placeholder?: string
}) {
  return (
    <Select
      aria-label={label}
      className={wide ? "w-full min-w-0" : "w-44 max-w-full"}
      value={value}
      placeholder={placeholder ?? (options.length ? t("请选择") : t("没有可用设备"))}
      isDisabled={disabled || options.length === 0}
      onChange={(key) => {
        if (typeof key === "string") set(key)
      }}
    >
      <Select.Trigger className="h-auto! min-h-9 w-full min-w-0 py-1.5">
        <Select.Value className="min-w-0 whitespace-normal! wrap-anywhere text-start" />
        <Select.Indicator />
      </Select.Trigger>
      <Select.Popover>
        <ListBox>
          {options.map(([key, name]) => (
            <ListBox.Item key={key} id={key} textValue={name}>
              <span className="min-w-0 wrap-anywhere">{name}</span>
              <ListBox.ItemIndicator />
            </ListBox.Item>
          ))}
        </ListBox>
      </Select.Popover>
    </Select>
  )
}

function Amount({
  title,
  hint,
  value,
  min,
  max,
  unit,
  set,
}: {
  title: string
  hint?: string
  value: number
  min: number
  max: number
  unit: string
  set: (n: number) => void
}) {
  return (
    <Row title={title} hint={hint}>
      <div className="flex items-center gap-2">
        <NumberField
          aria-label={title + "（" + unit + "）"}
          minValue={min}
          maxValue={max}
          value={value}
          className="w-36"
          formatOptions={{ useGrouping: false }}
          isWheelDisabled
          onChange={(n) => {
            if (typeof n === "number" && Number.isInteger(n) && n !== value)
              set(Math.max(min, Math.min(n, max)))
          }}
        >
          <NumberField.Group>
            <NumberField.DecrementButton />
            <NumberField.Input className="min-w-0 flex-1 text-center tabular-nums" />
            <NumberField.IncrementButton />
          </NumberField.Group>
        </NumberField>
        <span className="min-w-5 whitespace-nowrap text-sm text-muted">{unit}</span>
      </div>
    </Row>
  )
}

function Confirm({
  label,
  title,
  body,
  accept,
  disabled,
  danger = false,
  startup = false,
}: {
  label: string
  title: string
  body: string
  accept: () => void
  disabled?: boolean
  danger?: boolean
  startup?: boolean
}) {
  return (
    <AlertDialog>
      <Button isDisabled={disabled} variant={danger ? "danger-soft" : "primary"} size="sm">
        {danger ? <Trash2 size={14} aria-hidden /> : startup ? <RefreshCw size={14} aria-hidden /> : <Download size={14} aria-hidden />}
        {label}
      </Button>
      <AlertDialog.Backdrop>
        <AlertDialog.Container>
          <AlertDialog.Dialog className="max-w-md">
            <AlertDialog.Header>
              <AlertDialog.Heading>{title}</AlertDialog.Heading>
            </AlertDialog.Header>
            <AlertDialog.Body>
              <p className="text-sm leading-6 text-muted [overflow-wrap:anywhere]">{body}</p>
            </AlertDialog.Body>
            <AlertDialog.Footer>
              <Button slot="close" variant="tertiary">
                {t("取消")}
              </Button>
              <Button
                slot="close"
                variant={danger ? "danger" : "primary"}
                isDisabled={disabled}
                onPress={accept}
              >
                {label}
              </Button>
            </AlertDialog.Footer>
          </AlertDialog.Dialog>
        </AlertDialog.Container>
      </AlertDialog.Backdrop>
    </AlertDialog>
  )
}

function useCardDesigns(settings: Settings) {
  return useMemo(() => {
    const layouts = readLayouts(settings.card_layouts)
    const scopes = [layouts, ...Object.values(layouts.byDevice ?? {})]
    return {
      overview: scopes.some(scope => scope.overview),
      tray: scopes.some(scope => scope.tray || scope.hover),
    }
  }, [settings.card_layouts])
}

const resetGroups = [
  ["theme","主题"],["tray","托盘与任务栏"],["game","游戏模式"],["island","灵动岛"],
  ["keys","快捷键"],["alerts","低电提醒"],["monitor","监控频率"],["updates","更新"],
] as const

function ResetPanel({ snap, run, busy }: {snap:Snapshot; run:Run; busy:boolean}) {
  const [selected, choose] = useState<string[]>([])
  const disabled = busy || snap.demo
  const summary = resetGroups.filter(([key])=>selected.includes(key)).map(([key,label])=>
    key==="alerts" ? t(label)+" · "+t("提示声音") : t(label)).join(" / ")
  return <Section title={t("恢复默认")} icon={RefreshCw}>
    <details className="min-w-0 py-2 text-sm wrap-anywhere">
      <summary className="cursor-pointer py-2">{t("选择要重置的设置")}</summary>
      <p className="my-2 text-xs leading-5 text-muted">{t("仅重置所选设置。保留设备、历史和设计，并自动备份上一次设置。")}</p>
      <div className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,14rem),1fr))] gap-x-5">
        {resetGroups.map(([key,label])=><Toggle key={key} title={key==="alerts" ? t(label)+" · "+t("提示声音") : t(label)}
          disabled={disabled} value={selected.includes(key)}
          set={v=>choose(old=>v?[...old,key]:old.filter(k=>k!==key))}/>)}
      </div>
      <div className="mt-2 flex flex-wrap justify-end gap-2">
        {snap.undoPreferences && <Confirm startup label={t("恢复上次备份")} title={t("恢复上次备份")+"?"}
          body={t("仅重置所选设置。保留设备、历史和设计，并自动备份上一次设置。")}
          disabled={disabled} accept={()=>run("resetGroups",{groups:"undo"})}/>}
        <Confirm startup label={t("恢复默认")} title={t("恢复默认")+"?"} body={summary}
          disabled={disabled || !selected.length} accept={()=>{run("resetGroups",{groups:selected});choose([])}}/>
      </div>
    </details>
  </Section>
}

function General({
  snap,
  change,
  run,
  busy,
  openTray,
}: GroupProps & { run: Run; busy: boolean; openTray: (view: TrayView) => void }) {
  const s = snap.settings
  const status = snap.startupStatus
  const alternate = status === "other" || status === "duplicate"
  const managed = status === "disabled" || status === "external" || status === "unknown"
  return (
    <>
      <Section title={t("语言与启动")} icon={Languages}>
        <Row title={t("显示语言")}>
          <Choice
            label={t("显示语言")}
            value={s.language ?? "system"}
            options={[["system", t("跟随系统")], ...snap.languages]}
            set={(v) => change({ language: v === "system" ? null : v })}
          />
        </Row>
        {alternate || status === "broken" ? (
          <Row title={t("开机自启")}>
            <div className="flex flex-wrap items-center gap-2">
              {alternate && <Confirm startup label={t("仅启动当前版本")} title={t("开机自启")}
                body={t("替换现有启动项。便携版登录后以普通权限运行。")}
                disabled={busy || snap.demo} accept={() => run("startupSwitch", {status, path: snap.startupPath})} />}
              <Switch aria-label={t("开机自启")} isSelected={snap.startup} isDisabled>
                <Switch.Content><Switch.Control><Switch.Thumb /></Switch.Control></Switch.Content>
              </Switch>
            </div>
          </Row>
        ) : managed ? (
          <Row title={t("开机自启")}>
            <Button size="sm" variant="secondary" isDisabled={busy} onPress={() => run("startupSettings")}>
              {t("启动应用")}
            </Button>
          </Row>
        ) : (
          <Toggle
            title={t("开机自启")}
            value={snap.startup}
            disabled={snap.demo || busy}
            set={(enabled) => run("startup", { enabled })}
          />
        )}
      </Section>
      <Section title={t("托盘与任务栏")} icon={SlidersHorizontal}>
        {([
          ["icons", "托盘图标", s.tray_mode === "device" ? "每台设备一个图标" : "单个图标"],
          ["devices", "设备设置", "设备图标与显示位置"],
          ["rules", "显示规则", "悬停与固定"],
        ] as const).map(([section, title, hint]) => <Row key={section} title={t(title)} hint={t(hint)}>
          <Button size="sm" variant="secondary" onPress={() => openTray({ section })} aria-label={t(title)}>
            {t("设置")}<ChevronRight size={14} />
          </Button>
        </Row>)}
      </Section>
      <ResetPanel snap={snap} run={run} busy={busy}/>
    </>
  )
}

function HoverRules({ snap, change }: GroupProps) {
  const s = snap.settings
  const designs = useCardDesigns(s)
  return (
    <Section title={t("悬停与固定")} icon={SlidersHorizontal}>
      <Toggle
        title={t("悬停显示电量")}
        hint={t("悬停在单设备图标上查看该设备详情。合并图标和固定浮窗显示设备列表。")}
        value={s.hover}
        set={(hover) => change({ hover })}
      />
      <Toggle
        title={t("浮窗显示百分比")}
        hint={designs.tray ? t("当前使用自定义卡片，此项仅影响内置布局。") : t("关闭后，浮窗只用圆环表示电量。")}
        value={s.hover_percent}
        disabled={!s.hover && !s.pinned}
        set={(hover_percent) => change({ hover_percent })}
      />
      <Toggle
        title={t("固定电量列表")}
        hint={t("移开鼠标后仍保留列表。")}
        value={s.pinned}
        set={(pinned) => change({ pinned })}
      />
      <Toggle title={t("锁定浮窗位置")} value={!!s.hover_locked}
        set={(hover_locked) => change({ hover_locked })} />
    </Section>
  )
}

function Monitoring({ snap, change, clear, busy }: GroupProps & { clear: () => void; busy: boolean }) {
  const s = snap.settings
  const designs = useCardDesigns(s)
  return (
    <>
      <Section title={t("监控频率")} icon={ScanLine}>
        <Amount
          title={t("轮询间隔")}
          hint={t("正常轮询间隔为 5–3600 秒。部分设备使用独立间隔。")}
          value={s.interval}
          min={5}
          max={3600}
          unit={t("秒")}
          set={(interval) => change({ interval })}
        />
        <Toggle
          title={t("空闲时降低轮询频率")}
          hint={t("恢复操作后按正常间隔读取。充电或低电量时不降频。")}
          value={s.adaptive_poll ?? true}
          set={(adaptive_poll) => change({ adaptive_poll })}
        />
        <Row title={t("蓝牙设备闲置断开")} hint={t("适用于支持的键盘、鼠标、手柄和音频设备，详见使用帮助。")}>
          <Choice
            label={t("闲置时间")}
            value={String(s.idle_minutes)}
            options={[
              ["0", t("从不")],
              ["10", t("10 分钟")],
              ["15", t("15 分钟")],
              ["30", t("30 分钟")],
              ["60", t("60 分钟")],
            ]}
            set={(v) => change({ idle_minutes: Number(v) })}
          />
        </Row>
      </Section>
      <Section title={t("电量提醒")} icon={Bell}>
        <Toggle
          title={t("使用 Windows 系统通知")}
          hint={t("在 Windows 通知中心接收提醒，关闭 BatteryHub 自定义卡片。")}
          value={s.system_notifications}
          set={(system_notifications) => change({ system_notifications })}
        />
        <Toggle title={t("充满时提醒")} value={s.full} set={(full) => change({ full })} />
        <Toggle
          title={t("预计续航不足 8 小时提醒")}
          hint={s.record ? t("根据历史耗电情况估算剩余使用时间。") : t("需先开启电量记录。")}
          value={s.warn_today}
          disabled={!s.record}
          set={(warn_today) => change({ warn_today })}
        />
      </Section>
      <Section title={t("本地历史")} icon={History}>
        <Toggle
          title={t("记录电量变化")}
          hint={t("关闭后保留已有记录。")}
          value={s.record}
          set={(record) => change({ record })}
        />
        <Toggle
          title={t("总览卡片显示预估时间")}
          hint={designs.overview ? t("当前使用自定义卡片，此项仅影响内置布局。") : s.record ? t("续航根据实际放电记录估算，使用强度变化会影响结果。") : t("需先开启电量记录。")}
          value={s.card_runtime}
          disabled={!s.record}
          set={(card_runtime) => change({ card_runtime })}
        />
        <Toggle
          title={t("浮窗显示预估时间")}
          hint={designs.tray ? t("当前使用自定义卡片，此项仅影响内置布局。") : s.record ? t("连续放电记录不足时，不估算剩余使用时间。") : t("需先开启电量记录。")}
          value={s.hover_runtime}
          disabled={!s.record}
          set={(hover_runtime) => change({ hover_runtime })}
        />
        <Row title={t("清除所有历史")} hint={t("保留设备名称和提醒设置。")}>
          <Confirm
            danger
            label={t("清除历史")}
            title={t("清除所有设备的电量历史？")}
            body={t("本机保存的全部电量记录将被删除，清除后无法恢复。")}
            accept={clear}
            disabled={busy || snap.demo}
          />
        </Row>
      </Section>
    </>
  )
}

function usbId(pair: [number, number]) {
  return pair.map((id) => id.toString(16).toUpperCase().padStart(4, "0")).join(":")
}
function parseId(text: string): [number, number] | null {
  const match = /^(?:0x)?([0-9a-f]{4})\s*:\s*(?:0x)?([0-9a-f]{4})$/i.exec(text.trim())
  return match ? [parseInt(match[1], 16), parseInt(match[2], 16)] : null
}
type ProbeLog = {
  unit: string; rule: string; endpoint: string; attempts: number; successes: number; deferred: number
  durationMs: number; last: number; backoffMs: number
}
type ProbeData = { scope?: "pending" | "products" | "receivers"; devices: Record<string, string>; probes: ProbeLog[] }

function ProbeSettings({ snap, change, devices, reload }: GroupProps & { devices: Usb[] | null; reload: () => void }) {
  const excluded = snap.settings.probe_exclusions ?? []
  const [summary, setSummary] = useState<ProbeData>({ devices: {}, probes: [] })
  const [selected, select] = useState("")
  const [error, setError] = useState(false)
  const [version, refresh] = useState(0)
  const [resolved, setResolved] = useState<{ devices: Usb[]; version: number } | null>(null)
  const ready = resolved?.devices === devices && resolved.version === version && !error && summary.scope !== "pending"
  const [elapsed, setElapsed] = useState(0)
  useEffect(() => {
    const end = Math.max(0, ...summary.probes.map(row => row.backoffMs))
    if (!end) return
    const start = performance.now()
    const timer = window.setInterval(() => {
      const ms = performance.now() - start
      setElapsed(ms)
      if (ms >= end) window.clearInterval(timer)
    }, 1000)
    return () => window.clearInterval(timer)
  }, [summary])
  useEffect(() => {
    // Enumerating IDs also refreshes the per-receiver inventory. Do not offer
    // product-wide exclusions while the new container list is in flight.
    if (snap.demo || devices === null) return
    let current = true
    void action<ProbeData>("probeDiagnostics").then(data => {
      if (!current) return
      setSummary(data)
      setElapsed(0)
      setError(false)
      setResolved({ devices, version })
    }).catch(() => { if (current) setError(true) })
    return () => { current = false }
  }, [snap.demo, devices, version])
  const names = new Map(Object.entries(summary.devices))
  if (summary.scope === "products") {
    for (const d of devices ?? []) names.set(usbId([d.vid, d.pid]), d.name)
  }
  // Historical unscoped attempts do not prove that the product is still
  // present or that its individual receivers cannot now be distinguished.
  const units = new Set(names.keys())
  if (summary.scope !== "products") {
    for (const { unit } of summary.probes) {
      if (unit.includes("@")) units.add(unit)
    }
  }
  const describe = (unit: string) => {
    const [id, token] = unit.split("@")
    const scope = token ? "#" + token.slice(-6).toUpperCase() : t("相同 VID:PID 的全部设备")
    return [names.get(unit) || t("未连接的设备"), id, scope].join(" · ")
  }
  const options = [...units]
    .filter(unit => {
      const [id, token] = unit.split("@")
      // An unidentified sibling would also be excluded by a per-unit rule.
      // Offer only the clearly labelled whole-product option in that case.
      return !(token && names.has(id)) && !excluded.includes(unit) && !excluded.includes(id)
    })
    .map((unit): Item => [unit, describe(unit)])
  const active = ready && options.some(([key]) => key === selected)
  function exclude() {
    if (!active || snap.demo) return
    change({ probe_exclusions: [...excluded, selected] })
    select("")
  }
  const stale = summary.scope === "pending" && resolved?.devices === devices
  const pending = !snap.demo && !ready && !error && !stale
  function retry() {
    setError(false)
    if (stale) reload()
    else refresh(n => n + 1)
  }
  return <div data-probe-settings aria-busy={pending} className="min-w-0 wrap-anywhere">
    <Row title={t("排除实验性探测")} hint={t("只停止实验性探测，保留常规监测。")}>
      <Choice label={t("排除实验性探测")} wide options={ready ? options : []} value={active ? selected : null}
        placeholder={pending ? t("正在读取设备…") : error || stale ? t("未能读取设备列表，请重试。") : undefined}
        set={select} disabled={snap.demo || !ready} />
      <Button className="ms-auto" size="sm" variant="secondary" isDisabled={!active || snap.demo} onPress={exclude}>
        <Plus size={14} aria-hidden />{t("添加")}
      </Button>
    </Row>
    {excluded.map(unit => <Row key={unit} title={describe(unit)}>
      <Button className="ms-auto" size="sm" variant="secondary" isDisabled={snap.demo}
        onPress={() => change({ probe_exclusions: excluded.filter(id => id !== unit) })}>
        {t("移除排除项")}
      </Button>
    </Row>)}
    <div className="flex flex-wrap gap-2 justify-between items-center pb-2">
      <strong className="text-sm">{t("探测记录")} · {t("仅本次运行")}</strong>
      <Button className="ms-auto" size="sm" variant="secondary" isDisabled={snap.demo || pending} onPress={retry}>
        <RefreshCw size={14} aria-hidden />{t("刷新")}
      </Button>
    </div>
    {error ? <Feedback message={t("未能读取设备列表，请重试。")} /> :
      ready && !summary.probes.length && <p className="text-muted text-xs pb-3">{t("暂无探测记录")}</p>}
    {[...summary.probes].sort((a,b) => b.last - a.last).map(row =>
      <div key={row.unit+"|"+row.rule+"|"+row.endpoint} className="rounded-lg bg-surface-secondary px-3 py-2 mb-2 text-xs leading-5 tabular-nums">
        <div className="font-medium"><bdi>{describe(row.unit)}</bdi></div>
        <div className="flex flex-wrap justify-between gap-x-3 text-muted">
          <bdi className="font-mono">{row.rule}</bdi><bdi>{row.endpoint}</bdi>
          <time>{new Date(row.last*1000).toLocaleString(dateLocale())}</time>
        </div>
        <div className="flex flex-wrap gap-x-4">
          <span>{t("探测次数")} {row.attempts}</span><span>{t("成功次数")} {row.successes}</span>
          <span>{t("上次耗时")} {row.durationMs} ms</span><span>{t("推迟次数")} {row.deferred}</span>
          {row.backoffMs > elapsed && <span>{t("剩余退避时间")} {Math.ceil((row.backoffMs - elapsed) / 1000)} {t("秒")}</span>}
        </div>
      </div>)}
  </div>
}

export function Identification({ snap, change }: GroupProps) {
  const { ignored, experimental } = snap.settings
  const [devices, setDevices] = useState<Usb[]>([])
  const [text, setText] = useState("")
  const [completed, markCompleted] = useState(-1)
  const [error, setError] = useState(false)
  const [revision, refresh] = useState(0)
  const reading = !snap.demo && completed !== revision
  useEffect(() => {
    if (snap.demo) return
    let active = true
    setError(false)
    void action<Usb[]>("ids")
      .then((next) => {
        if (active) setDevices(next)
      })
      .catch(() => {
        if (active) {
          setDevices([])
          setError(true)
        }
      })
      .finally(() => {
        if (active) markCompleted(revision)
      })
    return () => {
      active = false
    }
  }, [snap.demo, revision])
  const pair = parseId(text)
  const id = pair && usbId(pair)
  const names = new Map(devices.map((d) => [usbId([d.vid, d.pid]), d.name]))
  const existing = new Set(ignored.map(usbId))
  const options = [...names]
    .filter(([key]) => !existing.has(key))
    .map(([key, name]): Item => [key, name + " · " + key])
  const duplicate = id !== null && existing.has(id)
  function add() {
    if (!pair || duplicate) return
    change({ ignored: [...ignored, pair] })
    setText("")
  }
  return (
    <>
      <Section title={t("设备识别")} icon={ScanLine}>
        <Toggle title={t("PlayStation 蓝牙完整报告")}
          hint={t("仅在手柄发送精简报告时尝试切换，可能影响游戏兼容性。重新连接手柄可恢复。")}
          value={!!snap.settings.playstation_full_reports}
          set={playstation_full_reports => change({ playstation_full_reports })} />
        <Toggle
          title={t("实验性探测")}
          value={experimental}
          set={(experimental) => change({ experimental })}
          hint={t("为部分未知设备尝试读取电量。可能唤醒设备或暂时影响音频，遇到异常请关闭。")}
        />
        <ProbeSettings snap={snap} change={change} devices={reading ? null : devices} reload={() => refresh(n => n + 1)} />
      </Section>
      <Section title={t("忽略 HID 设备")} icon={SlidersHorizontal}>
        <Row
          title={t("选取已连接设备")}
          hint={t("跳过所有具有相同厂商 ID 和产品 ID 的设备。也可手动填写。")}
        >
          <Button
            size="sm"
            variant="secondary"
            isDisabled={snap.demo || reading}
            onPress={() => refresh((n) => n + 1)}
          >
            {reading ? <Spinner size="sm" /> : <RefreshCw size={14} aria-hidden />}
            {t("刷新")}
          </Button>
          <Choice
            label={t("选取已连接设备")}
            wide
            options={options}
            set={setText}
            value={id && names.has(id) && !duplicate ? id : null}
            disabled={reading || snap.demo}
          />
          {error && <Feedback message={t("未能读取设备列表，请重试。")} />}
          <form
            className="flex w-full min-w-0 gap-2"
            onSubmit={(e) => {
              e.preventDefault()
              add()
            }}
          >
            <Input
              aria-label="VID:PID"
              placeholder="VID:PID"
              value={text}
              className="min-w-0 flex-1 font-mono"
              onChange={(e) => setText(e.target.value)}
              maxLength={20}
              autoComplete="off"
            />
            <Button type="submit" isDisabled={!pair || duplicate}>
              <Plus size={15} aria-hidden />
              {t("添加")}
            </Button>
          </form>
          <p role="status" className="text-xs text-muted">
            {duplicate ? t("已在忽略列表中。") : t("例如 1234:ABCD，两组各四位十六进制数。")}
          </p>
        </Row>
        {ignored.length === 0 && <p className="py-4 text-sm text-muted">{t("当前没有忽略的设备。")}</p>}
        {ignored.map((pair) => {
          const key = usbId(pair)
          return (
            <Row key={key} title={names.get(key) || t("未连接的设备")} hint={key}>
              <Button
                size="sm"
                variant="secondary"
                aria-label={t("恢复读取") + " " + key}
                onPress={() => change({ ignored: ignored.filter((p) => usbId(p) !== key) })}
              >
                {t("恢复读取")}
              </Button>
            </Row>
          )
        })}
      </Section>
    </>
  )
}

function updateHint(row: UpdateResult | null | undefined, library = false) {
  const checked = row?.checked
    ? new Date(row.checked * 1000).toLocaleString(dateLocale(), {
        month: "short",
        day: "numeric",
        hour: "2-digit",
        minute: "2-digit",
      })
    : ""
  let message = t("尚未检查")
  switch (row?.state) {
    case "unpublished":
      message = library ? t("暂未发布设备库") : t("当前通道暂无发布版本")
      break
    case "current":
      message = t("已是最新版本")
      break
    case "available":
      message = t("发现新版本") + " " + row.version
      break
    case "installed":
      message = t("已更新并生效")
      break
    case "error":
      message = localizeMessage(row.error) || t("检查失败，请稍后重试。")
  }
  return [message, checked].filter(Boolean).join(" · ")
}

function Updates({ snap, change, run, pending, openLibrary }: GroupProps & { openLibrary: () => void; run: Run; pending: string }) {
  const s = snap.settings
  const info = snap.updates
  const { library, active } = info ?? {}
  const software = info?.software?.version === snap.version ? null : info?.software
  const busy = !!pending || !!info?.busy
  const disabled = busy || snap.demo
  const channelChanged = software?.preview != null && software.preview !== s.preview_updates
  const version =
    !channelChanged && software?.state === "available" && typeof software.version === "string"
      ? software.version
      : null
  const configured = active?.configured ?? true
  const demoHint = t("演示模式下不会联网检查更新。")

  function checkButton(name: "check" | "checkLibrary") {
    return (
      <Button
        size="sm"
        variant="secondary"
        aria-label={name === "check" ? t("检查软件更新") : t("检查设备库更新")}
        isDisabled={disabled || (name === "checkLibrary" && !configured)}
        onPress={() => run(name)}
      >
        {pending === name ? <Spinner size="sm" /> : <RefreshCw size={14} aria-hidden />}
        {pending === name ? t("检查中") : t("检查更新")}
      </Button>
    )
  }

  return (
    <>
      <Section title={t("软件更新")} icon={Download}>
        {microsoftStore ? (
          <Row title={"BatteryHub " + snap.version}>
            <Button size="sm" variant="secondary" isDisabled={disabled} onPress={() => run("store")}>
              Microsoft Store
            </Button>
          </Row>
        ) : <>
        <Row
          title={"BatteryHub " + snap.version}
          hint={
            snap.demo
              ? demoHint
              : channelChanged
                ? t("更新通道已更改，请重新检查。")
                : updateHint(software)
          }
        >
          {checkButton("check")}
        </Row>
        {version && software && (
          <Row
            title={
              software.trusted
                ? software.downloaded
                  ? t("安装包已就绪")
                  : t("已验证更新签名")
                : t("无法验证更新签名")
            }
            hint={
              software.trusted
                ? localizeMessage(software.downloadError)
                : t("此安装包无法在应用内安装，请前往发布页查看。")
            }
          >
            {software.trusted ? (
              <div className="flex flex-wrap gap-2">
                {!software.downloaded && (
                  <Button
                    size="sm"
                    variant="secondary"
                    isDisabled={disabled}
                    onPress={() => run("predownload", { version })}
                  >
                    {pending === "predownload" && <Spinner size="sm" />}
                    {t("仅下载")}
                  </Button>
                )}
                <Confirm
                  key={version}
                  label={software.downloaded ? t("安装更新") : t("下载并安装")}
                  title={t("安装 BatteryHub") + " " + version + t("？")}
                  body={t(
                    "安装包通过校验后将启动 Windows 安装向导。安装期间 BatteryHub 会退出，请先保存更改。",
                  )}
                  disabled={disabled}
                  accept={() => run("install", { version, confirm: true })}
                />
              </div>
            ) : (
              <Button
                size="sm"
                variant="secondary"
                isDisabled={disabled}
                onPress={() => run("downloads")}
              >
                {t("前往发布页")}
              </Button>
            )}
          </Row>
        )}
        <Row
          title={t("更新通道")}
          hint={
            s.preview_updates
              ? t("部分版本可能不稳定，切回正式版不会降级。")
              : t("仅检查正式发布的版本。")
          }
        >
          <Choice
            label={t("更新通道")}
            value={s.preview_updates ? "preview" : "stable"}
            options={[
              ["stable", t("正式版")],
              ["preview", t("所有公开版本")],
            ]}
            disabled={busy}
            set={(id) => change({ preview_updates: id === "preview" })}
          />
        </Row>
        <Toggle
          title={t("定时检查")}
          hint={t("发现新版本时提醒我。")}
          value={s.auto_update}
          set={(auto_update) => change({ auto_update })}
        />
        <Toggle
          title={t("自动预下载安装包")}
          hint={t("仅下载已验证签名的版本，安装前仍需确认。")}
          value={s.download_update}
          set={(download_update) => change({ download_update })}
        />
        </>}
      </Section>
      <Section title={t("设备库更新")} icon={Database}>
        <p className="pt-1 pb-3 text-xs leading-5 text-muted">{t("设备库包含型号匹配、报告模板和电量参数，可通过 Cloudflare R2 或 GitHub 独立更新。")}</p>
        <Row
          title={
            active
              ? t("设备库") + (active.count ? " v" + active.version : "") + " · " + active.count + " " + t("条规则")
              : t("设备库")
          }
          hint={
            snap.demo
              ? demoHint
              : !configured
                ? t("当前构建未配置设备库验证公钥。")
                : updateHint(library, true)
          }
        >
          <div className="flex flex-wrap gap-2">
            <Button size="sm" variant="secondary" onPress={openLibrary}><Database size={15}/>{t("浏览设备库")}</Button>
            {checkButton("checkLibrary")}
          </div>
        </Row>
        {info?.cacheError && <Feedback message={localizeMessage(info.cacheError)} />}
        {library?.state === "available" && (
          <Row
            title={t("设备库") + " v" + library.version}
            hint={t("验证后立即生效，保留个人设备配置。")}
          >
            <Button
              size="sm"
              variant="secondary"
              isDisabled={disabled || !configured}
              onPress={() => run("installLibrary")}
            >
              {pending === "installLibrary" && <Spinner size="sm" />}
              {t("下载并启用")}
            </Button>
          </Row>
        )}
        <Toggle
          title={t("定时检查")}
          hint={t("独立检查设备适配规则，无需更新软件。")}
          value={s.auto_library}
          disabled={!configured}
          set={(auto_library) => change({ auto_library })}
        />
        <Toggle
          title={t("自动下载并启用")}
          hint={t("只启用已通过签名和规则校验的设备库。")}
          value={s.auto_apply_library}
          disabled={!configured}
          set={(auto_apply_library) => change({ auto_apply_library })}
        />
      </Section>
      <Card className="col-span-full px-5 py-1">
        <Amount
          title={t("自动检查间隔")}
          hint={microsoftStore ? t("设备库更新") : t("每次启动时都会检查软件和设备库更新。") + " " + t("软件和设备库共用此间隔，可设为 1 至 168 小时。")}
          min={1}
          max={168}
          value={s.check_hours}
          unit={t("小时")}
          set={(check_hours) => change({ check_hours })}
        />
        {(pending === "install" || (info?.busy && !pending)) && (
          <p role="status" className="flex items-center gap-2 pb-3 text-sm text-muted">
            <Spinner size="sm" />
            {pending === "install" ? t("正在校验安装包…") : t("正在检查更新…")}
          </p>
        )}
      </Card>
    </>
  )
}

function About({ disabled, run }: { disabled: boolean; run: Run }) {
  return (
    <div className="col-span-full">
      <Section title={t("诊断与支持")} icon={CircleHelp}>
        <Row title={t("数据目录")} hint={t("查看本地配置和电量记录。")}>
          <Button size="sm" variant="secondary" isDisabled={disabled} onPress={() => run("folder")}>
            <FolderOpen size={15} aria-hidden />
            {t("打开目录")}
          </Button>
        </Row>
        <Row title={t("诊断报告")} hint={t("在本机生成报告并用记事本打开。")}>
          <Button size="sm" variant="secondary" isDisabled={disabled} onPress={() => run("report")}>
            <FileText size={15} aria-hidden />
            {t("查看报告")}
          </Button>
        </Row>
        <Row title={t("申请设备支持")}>
          <Button size="sm" variant="secondary" isDisabled={disabled} onPress={() => run("support")}>
            <CircleHelp size={15} aria-hidden />
            {t("选择设备")}
          </Button>
          <Button size="sm" variant="ghost" isDisabled={disabled} onPress={() => run("requestList")}>
            {t("查看已有申请")}
          </Button>
        </Row>
        {!microsoftStore && <Row title={t("GitHub 发布页")}>
          <Button size="sm" variant="secondary" isDisabled={disabled} onPress={() => run("downloads")}>
            <Download size={15} aria-hidden />
            {t("查看版本")}
          </Button>
        </Row>}
      </Section>
    </div>
  )
}

export type SettingsTarget = CardEntry | { key: string; target: "position" } | { target: "game-sound" }

export function SettingsPage({
  snap,
  save,
  cards,
  library,
  inspect,
  entry,
}: {
  cards: CardSession
  entry?: SettingsTarget
  inspect: (key: string) => void
  library: () => void
  snap: Snapshot
  save: (patch: Partial<Settings>) => Promise<void>
}) {
  const [pending, setPending] = useState("")
  const [tab, setTab] = useState(!entry ? "general" : entry.target === "game-sound" ? "sounds"
    : entry.target === "position" ? "tray" : "cards")
  const [soundFocus, setSoundFocus] = useState<"game_sound" | "normal_sound" | undefined>(
    entry?.target === "game-sound" ? "game_sound" : undefined)
  const [trayView, setTrayView] = useState<TrayView>(() => entry?.target === "position"
    ? { section: "devices", focus: { key: entry.key, panel: "position" } }
    : { section: "icons" })
  const [cardEntry, setCardEntry] = useState<CardEntry | undefined>(
    entry?.target === "position" || entry?.target === "game-sound" ? undefined : entry)
  useEffect(() => {
    if (entry?.target === "position") {
      setCardEntry(undefined)
      setTrayView({ section: "devices", focus: { key: entry.key, panel: "position" } })
      setTab("tray")
    } else if (entry?.target === "game-sound") {
      setSoundFocus("game_sound")
      setTab("sounds")
    } else if (entry) {
      setCardEntry(entry)
      setTab("cards")
    }
  }, [entry])
  function designHover(key: string) {
    setCardEntry({ key, target: "hover" })
    setTab("cards")
    requestAnimationFrame(() => document.querySelector(".settings-tabs")?.closest(".workspace")?.scrollTo(0, 0))
  }
  const [error, setError] = useState("")
  const [status, setStatus] = useState("")
  const change: Patch = (patch) => {
    setError("")
    setStatus("")
    void save(patch).catch((e) => setError(localizeMessage(e)))
  }
  async function run(name: string, data?: Record<string, unknown>) {
    if (pending || snap.demo) return
    setPending(name)
    setError("")
    setStatus("")
    try {
      if (name === "resetGroups") {
        await call("settings",{patch:{resetGroups:data?.groups}})
        setStatus(t("已应用"))
        return
      }
      await action(name, data)
      if (name === "install") setStatus(t("已启动安装程序。"))
      if (name === "predownload") setStatus(t("安装包已下载并通过校验。"))
      if (name === "clear") setStatus(t("已清除全部电量历史。"))
    } catch (e) {
      setError(localizeMessage(e))
    } finally {
      setPending("")
    }
  }
  const groups: [string, string, ReactNode][] = [
    ["general", t("常规"), <General snap={snap} change={change} run={run} busy={!!pending}
      openTray={view => {
        setTrayView(view)
        setTab("tray")
        document.querySelector(".settings-tabs")?.closest(".workspace")?.scrollTo(0, 0)
      }} />],
    ["themes", t("主题"), <ThemePicker snap={snap} change={change} />],
    ["tray", t("托盘"), <TraySettings snap={snap} change={change} save={save} inspect={inspect}
      view={trayView} navigate={setTrayView} designHover={designHover}
      hoverRules={<HoverRules snap={snap} change={change} />} />],
    ["cards", t("卡片设计"), <CardStudio key={cardEntry && cardEntry.target + ":" + cardEntry.key}
      snap={snap} session={cards} entry={cardEntry} />],
    ["sounds", t("提示声音"), <SoundSettings snap={snap} save={save} focusField={soundFocus} />],
    ["shortcuts", t("快捷键"), <ShortcutSettings snap={snap} save={save} />],
    [
      "levels",
      t("低电提醒"),
      <LevelSettings
        quiet={!!snap.gameActive}
        soundLink={<SoundShortcut field="normal_sound" settings={snap.settings} open={() => {
          setSoundFocus("normal_sound")
          setTab("sounds")
        }} />}
        settings={snap.settings}
        change={change}
        device={snap.devices.find((d) => !d.pref.hidden && d.live)}
      />,
    ],
    [
      "monitor",
      t("监控与提醒"),
      <Monitoring snap={snap} change={change} clear={() => void run("clear")} busy={!!pending} />,
    ],
    ["devices", t("设备识别"), <Identification snap={snap} change={change} />],
    ["updates", t("更新"), <Updates openLibrary={library} snap={snap} change={change} run={run} pending={pending} />],
    ["about", t("关于"), <About disabled={!!pending || snap.demo} run={run} />],
  ]
  return (
    <div className="flex w-full min-w-0 flex-col gap-3">
      {(error || status) && (
        <Alert status={error ? "danger" : "success"}>
          <Alert.Indicator />
          <Alert.Content>
            <Alert.Description>{error || status}</Alert.Description>
          </Alert.Content>
          <Button
            isIconOnly
            size="sm"
            aria-label={t("关闭提示")}
            variant="ghost"
            onPress={() => {
              setError("")
              setStatus("")
            }}
          >
            <X size={14} aria-hidden />
          </Button>
        </Alert>
      )}
      <Tabs variant="secondary" className="settings-tabs w-full min-w-0"
        selectedKey={tab} onSelectionChange={key => {
          setCardEntry(undefined)
          setSoundFocus(undefined)
          setTab(String(key))
        }}>
        <Tabs.ListContainer className="max-w-full">
          <Tabs.List aria-label={t("设置分类")}>
            {groups.map(([id, name]) => (
              <Tabs.Tab id={id} key={id}>
                {name}
                {id === "cards" && cards.dirty && <span className="studio-dot" data-card-draft="" aria-hidden />}
                <Tabs.Indicator />
              </Tabs.Tab>
            ))}
          </Tabs.List>
        </Tabs.ListContainer>
        {groups.map(([id, , panel]) => (
          <Tabs.Panel key={id} id={id} className={"settings-page w-full min-w-0 pt-5 " + id}>
            {panel}
          </Tabs.Panel>
        ))}
      </Tabs>
    </div>
  )
}
