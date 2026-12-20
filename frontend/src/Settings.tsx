import shortcutsTsv from "../../src/lang/shortcuts.tsv?raw"
import { t } from "./i18n"
import { useEffect, useState, type KeyboardEvent, type ReactNode } from "react"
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
  CircleHelp,
  Download,
  FileText,
  FolderOpen,
  History,
  Keyboard,
  Monitor,
  Plus,
  RefreshCw,
  RotateCcw,
  ScanLine,
  SlidersHorizontal,
  Trash2,
  X,
  type LucideIcon,
} from "lucide-react"
import { action, call, type Settings, type Snapshot } from "./model"

type Patch = (patch: Partial<Settings>) => void
type Item = [string, string]
type Endpoint = { id: string; name: string }
type Ports = { inputs: Endpoint[]; outputs: Endpoint[] }
type Usb = { name: string; vid: number; pid: number }
type Release = { version: string; trusted: boolean }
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
    <Card className="min-w-0 gap-1 px-5 pt-5 pb-2">
      <div className="mb-1 flex items-center gap-2">
        <Icon size={17} aria-hidden className="text-muted" />
        <Card.Title>{title}</Card.Title>
      </div>
      <div className="divide-y divide-separator">{children}</div>
    </Card>
  )
}

function Row({ title, hint, children }: { title: string; hint?: string; children: ReactNode }) {
  return (
    <div className="flex min-w-0 flex-wrap items-center justify-between gap-x-5 gap-y-2 py-3.5">
      <div className="min-w-0 flex-1 basis-40">
        <div className="text-sm font-medium">{title}</div>
        {hint && <div className="mt-1 text-xs leading-5 text-muted">{hint}</div>}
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

function Choice({
  label,
  options,
  value,
  set,
  disabled,
  wide = false,
}: {
  label: string
  options: Item[]
  value: string | null
  set: (id: string) => void
  disabled?: boolean
  wide?: boolean
}) {
  return (
    <Select
      aria-label={label}
      className={wide ? "w-full min-w-0" : "w-44 max-w-full"}
      value={value}
      placeholder={options.length ? t("请选择") : t("没有可用设备")}
      isDisabled={disabled || options.length === 0}
      onChange={(key) => {
        if (typeof key === "string") set(key)
      }}
    >
      <Select.Trigger className="w-full min-w-0">
        <Select.Value className="truncate" />
        <Select.Indicator />
      </Select.Trigger>
      <Select.Popover>
        <ListBox>
          {options.map(([key, name]) => (
            <ListBox.Item key={key} id={key} textValue={name}>
              <span className="min-w-0 break-words">{name}</span>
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
  hint: string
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
        <span className="w-5 text-sm text-muted">{unit}</span>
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
}: {
  label: string
  title: string
  body: string
  accept: () => void
  disabled?: boolean
  danger?: boolean
}) {
  return (
    <AlertDialog>
      <Button isDisabled={disabled} variant={danger ? "danger-soft" : "primary"} size="sm">
        {danger ? <Trash2 size={14} aria-hidden /> : <Download size={14} aria-hidden />}
        {label}
      </Button>
      <AlertDialog.Backdrop>
        <AlertDialog.Container>
          <AlertDialog.Dialog className="max-w-md">
            <AlertDialog.Header>
              <AlertDialog.Heading>{title}</AlertDialog.Heading>
            </AlertDialog.Header>
            <AlertDialog.Body>
              <p className="text-sm leading-6 text-muted">{body}</p>
            </AlertDialog.Body>
            <AlertDialog.Footer>
              <Button slot="close" variant="tertiary">
                {t("取消")}
              </Button>
              <Button slot="close" variant={danger ? "danger" : "primary"} onPress={accept}>
                {label}
              </Button>
            </AlertDialog.Footer>
          </AlertDialog.Dialog>
        </AlertDialog.Container>
      </AlertDialog.Backdrop>
    </AlertDialog>
  )
}

function General({
  snap,
  change,
  run,
  busy,
}: GroupProps & { run: (name: string) => void; busy: boolean }) {
  const s = snap.settings
  return (
    <>
      <Section title={t("外观与启动")} icon={Monitor}>
        <Row title={t("主题")}>
          <Choice
            label={t("主题")}
            value={s.dark === null ? "system" : s.dark ? "dark" : "light"}
            options={[
              ["system", t("跟随系统")],
              ["light", t("浅色")],
              ["dark", t("深色")],
            ]}
            set={(v) => change({ dark: v === "system" ? null : v === "dark" })}
          />
        </Row>
        <Row title={t("显示语言")}>
          <Choice
            label={t("显示语言")}
            value={s.language ?? "system"}
            options={[["system", t("跟随系统")], ...snap.languages]}
            set={(v) => change({ language: v === "system" ? null : v })}
          />
        </Row>
        <Toggle
          title={t("开机自启")}
          hint={t("登录 Windows 后自动启动 BatteryHub。")}
          value={snap.startup}
          disabled={snap.demo || busy}
          set={() => run("startup")}
        />
      </Section>
      <Section title={t("系统托盘")} icon={SlidersHorizontal}>
        <Toggle
          title={t("悬停显示电量")}
          hint={t("将鼠标移到托盘图标上，查看各设备的电量。")}
          value={s.hover}
          set={(hover) => change({ hover })}
        />
        <Toggle
          title={t("显示电量百分比")}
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
        <Amount
          title={t("低电量图标阈值")}
          hint={t("仅影响托盘图标的低电量提示。")}
          value={s.tray_low}
          min={1}
          max={100}
          unit="%"
          set={(tray_low) => change({ tray_low })}
        />
      </Section>
    </>
  )
}

function Monitoring({ snap, change, clear, busy }: GroupProps & { clear: () => void; busy: boolean }) {
  const s = snap.settings
  return (
    <>
      <Section title={t("监控频率")} icon={ScanLine}>
        <Amount
          title={t("轮询间隔")}
          hint={t("常规设备每 5–3600 秒读取一次。LARK A2 单独每 3 秒读取。")}
          value={s.interval}
          min={5}
          max={3600}
          unit={t("秒")}
          set={(interval) => change({ interval })}
        />
        <Row title={t("蓝牙手柄闲置断开")} hint={t("仅适用于支持闲置检测的蓝牙手柄。")}>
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
        <Amount
          title={t("低电量阈值")}
          hint={t("设为 0 关闭默认提醒。单独设置的设备优先使用自身阈值。")}
          value={s.threshold}
          min={0}
          max={100}
          unit="%"
          set={(threshold) => change({ threshold })}
        />
        <Toggle
          title={t("分级提醒")}
          hint={t("电量降至 10% 和 5% 时，根据阈值追加提醒。")}
          value={s.tiers}
          set={(tiers) => change({ tiers })}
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

const bindings = [
  "麦克风静音",
  "主音量静音",
  "打开音频页",
  "轮换输出设备",
  "轮换输入设备",
  "指定设备静音",
  "切换到指定设备",
]
function defaultBinding(id: number) {
  return id <= 5 ? "7," + " MDVOI".charCodeAt(id) : "0,0"
}

function bindingText(code: string) {
  const [mods, key] = code.split(",").map(Number)
  if (!key) return t("未设置")
  const label =
    key === 32
      ? t("空格")
      : key >= 112 && key <= 135
        ? "F" + (key - 111)
        : (key >= 48 && key <= 57) || (key >= 65 && key <= 90)
          ? String.fromCharCode(key)
          : "VK " + key
  return [mods & 2 && "Ctrl", mods & 1 && "Alt", mods & 4 && "Shift", mods & 8 && "Win", label]
    .filter(Boolean)
    .join(" + ")
}

// Match the decimal MOD_* and VK values consumed by RegisterHotKey.
function bindingFromEvent(event: KeyboardEvent): string | null {
  const mods = +event.altKey + 2 * +event.ctrlKey + 4 * +event.shiftKey + 8 * +event.metaKey
  const code = event.code
  const key = /^(Key[A-Z]|Digit[0-9])$/.test(code)
    ? code.charCodeAt(code.length - 1)
    : /^F([1-9]|1\d|2[0-4])$/.test(code)
      ? Number(code.slice(1)) + 111
      : code === "Space"
        ? 32
        : 0
  return mods & 11 && key ? mods + "," + key : null
}

function Shortcut({
  id,
  value,
  occupied,
  change,
}: {
  id: number
  value: string | undefined
  occupied: (code: string) => boolean
  change: (code?: string) => void
}) {
  const [recording, record] = useState(false)
  const [message, report] = useState("")
  const label = t(bindings[id - 1])
  const current = value ?? defaultBinding(id)
  function commit(code?: string) {
    const restored = code ?? defaultBinding(id)
    if (restored !== "0,0" && occupied(restored)) {
      report(t("此组合键已分配给其他操作。"))
      return
    }
    record(false)
    report("")
    change(code)
  }
  function capture(event: KeyboardEvent) {
    if (!recording) return
    if (event.key === "Tab") {
      record(false)
      return
    }
    event.preventDefault()
    event.stopPropagation()
    if (event.repeat || ["Alt", "Shift", "Control", "Meta"].includes(event.key)) return
    if (event.key === "Escape") {
      record(false)
      report("")
      return
    }
    if (event.key === "Delete" || event.key === "Backspace") {
      commit("0,0")
      return
    }
    const code = bindingFromEvent(event)
    if (code) commit(code)
    else report(t("请用 Ctrl、Alt 或 Win 搭配字母、数字、空格或功能键。"))
  }
  return (
    <Row title={label} hint={message || (recording ? t("按 Esc 取消，按 Delete 清除。") : undefined)}>
      <div className="flex max-w-full flex-wrap items-center gap-1">
        <div role="group" onKeyDownCapture={capture}>
          <Button
            aria-label={label + t("快捷键") + " " + bindingText(current)}
            size="sm"
            variant={recording ? "primary" : "secondary"}
            onPress={() => {
              report("")
              record(!recording)
            }}
            onBlur={() => record(false)}
          >
            {recording ? t("请按组合键…") : bindingText(current)}
          </Button>
        </div>
        <Button
          isIconOnly
          size="sm"
          variant="ghost"
          aria-label={t("恢复默认 ·") + " " + label}
          isDisabled={value === undefined}
          onPress={() => commit()}
        >
          <RotateCcw size={14} aria-hidden />
        </Button>
        <Button
          isIconOnly
          size="sm"
          variant="ghost"
          aria-label={t("清除 ·") + " " + label}
          isDisabled={current === "0,0"}
          onPress={() => commit("0,0")}
        >
          <X size={15} aria-hidden />
        </Button>
      </div>
    </Row>
  )
}

function Rotation({
  label,
  items,
  order,
  set,
}: {
  label: string
  items: Endpoint[]
  order: string[]
  set: (order: string[]) => void
}) {
  const ids = new Set(items.map((item) => item.id))
  const options = [
    ...items,
    ...order.filter((id) => !ids.has(id)).map((id, i) => ({ id, name: t("已断开设备") + " " + (i + 1) })),
  ]
  return (
    <div className="flex min-w-0 flex-col gap-2 py-3">
      <div className="flex items-center justify-between">
        <span className="text-sm font-medium">{label}</span>
        <Button size="sm" variant="ghost" isDisabled={!order.length} onPress={() => set([])}>
          {t("使用全部")}
        </Button>
      </div>
      <Select
        aria-label={label}
        selectionMode="multiple"
        value={order}
        className="w-full min-w-0"
        isDisabled={!options.length}
        placeholder={options.length ? t("所有可用设备") : t("没有可用设备")}
        onChange={(keys) => {
          if (!Array.isArray(keys)) return
          const chosen = keys.map(String)
          set([
            ...order.filter((id) => chosen.includes(id)),
            ...chosen.filter((id) => !order.includes(id)),
          ])
        }}
      >
        <Select.Trigger className="min-w-0">
          <Select.Value className="truncate" />
          <Select.Indicator />
        </Select.Trigger>
        <Select.Popover>
          <ListBox>
            {options.map((item) => {
              const index = order.indexOf(item.id)
              return (
                <ListBox.Item id={item.id} key={item.id} textValue={item.name}>
                  <span>
                    {index === -1 ? "" : index + 1 + ". "}
                    {item.name}
                  </span>
                  <ListBox.ItemIndicator />
                </ListBox.Item>
              )
            })}
          </ListBox>
        </Select.Popover>
      </Select>
      {order.length > 0 && order.filter((id) => ids.has(id)).length < 2 && (
        <p className="text-xs text-warning">{t("轮换需要至少两个已连接的设备。")}</p>
      )}
    </div>
  )
}

function ShortcutGuide() {
  const [lookup, setLookup] = useState("")
  const keyword = lookup.trim().toLowerCase().replaceAll(" ", "")
  const rows = shortcutsTsv
    .trim()
    .split(/\r?\n/)
    .slice(1)
    .filter((line) => line.toLowerCase().replaceAll(" ", "").includes(keyword))
  return (
    <Section title={t("快捷键参考")} icon={Keyboard}>
      <Input
        aria-label={t("搜索快捷键")}
        placeholder={t("搜索组合键、应用或英文说明")}
        value={lookup}
        onChange={(e) => setLookup(e.target.value)}
      />
      <div className="max-h-60 overflow-auto mt-3 text-sm divide-y divide-separator">
        {rows.length === 0 && <p className="py-3 text-muted">{t("没有匹配的快捷键")}</p>}
        {rows.map((line, i) => {
          const [code, title, app] = line.split("\t")
          return (
            <div key={i} className="flex gap-4 py-2">
              <kbd className="min-w-28">{code}</kbd>
              <span className="flex-1">{title}</span>
              <span className="text-muted">{app}</span>
            </div>
          )
        })}
      </div>
    </Section>
  )
}
function Shortcuts({ snap, change }: GroupProps) {
  const { hotkeys, shortcuts, cycle } = snap.settings
  const [ports, setPorts] = useState<Ports>({ inputs: [], outputs: [] })
  const [status, setStatus] = useState("")
  const [revision, refresh] = useState(0)
  useEffect(() => {
    if (!hotkeys || snap.demo) return
    let active = true
    setStatus(t("正在读取音频设备…"))
    void call<Ports>("sound", { action: "list", key: "", value: 0 })
      .then((list) => {
        if (active) {
          setPorts(list)
          setStatus("")
        }
      })
      .catch(() => {
        if (active) setStatus(t("无法读取音频设备，请重试。"))
      })
    return () => {
      active = false
    }
  }, [hotkeys, snap.demo, revision])
  const devices: Item[] = [
    ...ports.outputs.map((item): Item => [item.id, t("输出 ·") + " " + item.name]),
    ...ports.inputs.map((item): Item => [item.id, t("输入 ·") + " " + item.name]),
  ]
  function assign(id: string, code?: string) {
    const next = { ...shortcuts }
    if (code) next[id] = code
    else delete next[id]
    change({ shortcuts: next })
  }
  return (
    <>
      <Section title={t("全局快捷键")} icon={Keyboard}>
        <Toggle
          title={t("启用快捷键")}
          value={hotkeys}
          set={(hotkeys) => change({ hotkeys })}
          hint={t("点击组合键即可修改。至少包含 Ctrl、Alt 或 Win 之一。")}
        />
        {hotkeys &&
          bindings.map((_, i) => (
            <Shortcut
              id={i + 1}
              key={i}
              value={shortcuts[i + 1]}
              change={(code) => assign(String(i + 1), code)}
              occupied={(code) =>
                bindings.some((_, j) => j !== i && (shortcuts[j + 1] ?? defaultBinding(j + 1)) === code)
              }
            />
          ))}
      </Section>
      {hotkeys && (
        <Section title={t("快捷键使用的音频设备")} icon={SlidersHorizontal}>
          <Row
            title={t("轮换顺序")}
            hint={
              status ||
              (snap.demo ? t("演示模式不读取系统设备。") : t("按选择顺序轮换。留空时轮换全部设备。"))
            }
          >
            <Button
              variant="secondary"
              size="sm"
              isDisabled={snap.demo}
              onPress={() => refresh((n) => n + 1)}
            >
              <RefreshCw size={14} aria-hidden />
              {t("刷新")}
            </Button>
          </Row>
          <Rotation
            label={t("输出设备")}
            items={ports.outputs}
            order={cycle[0]}
            set={(list) => change({ cycle: [list, cycle[1]] })}
          />
          <Rotation
            label={t("输入设备")}
            items={ports.inputs}
            order={cycle[1]}
            set={(list) => change({ cycle: [cycle[0], list] })}
          />
          {["device6", "device7"].map((key, i) => {
            const current = shortcuts[key]
            const missing = current && !devices.some(([id]) => id === current)
            return (
              <Row title={t(bindings[i + 5])} key={key}>
                <Choice
                  label={t(bindings[i + 5])}
                  wide
                  value={current || "none"}
                  options={[
                    ["none", t("未指定")],
                    ...(missing ? [[current, t("已断开设备")] as Item] : []),
                    ...devices,
                  ]}
                  set={(id) => assign(key, id === "none" ? undefined : id)}
                />
              </Row>
            )
          })}
        </Section>
      )}
      <ShortcutGuide />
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
function Identification({ snap, change }: GroupProps) {
  const { ignored, experimental } = snap.settings
  const [devices, setDevices] = useState<Usb[]>([])
  const [text, setText] = useState("")
  const [reading, setReading] = useState(false)
  const [error, setError] = useState(false)
  const [revision, refresh] = useState(0)
  useEffect(() => {
    if (snap.demo) return
    let active = true
    setReading(true)
    setError(false)
    void action<Usb[]>("ids")
      .then((next) => {
        if (active) setDevices(next)
      })
      .catch(() => {
        if (active) setError(true)
      })
      .finally(() => {
        if (active) setReading(false)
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
        <Toggle
          title={t("实验性探测")}
          value={experimental}
          set={(experimental) => change({ experimental })}
          hint={t("为部分未知设备尝试读取电量。可能唤醒设备或暂时影响音频，遇到异常请关闭。")}
        />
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
          {error && (
            <p role="alert" className="text-xs text-danger">
              {t("未能读取设备列表，请重试。")}
            </p>
          )}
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

function About({
  snap,
  change,
  run,
  pending,
  release,
}: GroupProps & {
  run: (name: string) => void
  pending: string
  release?: Release | null
}) {
  const disabled = !!pending || snap.demo
  return (
    <>
      <Section title={t("版本与更新")} icon={Download}>
        <Row
          title={"BatteryHub " + snap.version}
          hint={release === null ? t("已是最新版本。") : t("从 GitHub 检查正式版本。")}
        >
          <Button size="sm" variant="secondary" isDisabled={disabled} onPress={() => run("check")}>
            {pending === "check" ? <Spinner size="sm" /> : <RefreshCw size={14} aria-hidden />}
            {t("检查更新")}
          </Button>
        </Row>
        {release && (
          <Row
            title={t("发现新版本") + " " + release.version}
            hint={
              release.trusted
                ? t("安装前将校验下载文件和签名。")
                : t("当前版本无法验证此安装包，请前往发布页查看。")
            }
          >
            {release.trusted ? (
              <Confirm
                label={t("下载并安装")}
                title={t("安装 BatteryHub") + " " + release.version + "？"}
                body={t("下载并验证通过后将启动 Windows 安装程序。请先保存其他工作。")}
                disabled={disabled}
                accept={() => run("install")}
              />
            ) : (
              <Button size="sm" isDisabled={disabled} onPress={() => run("downloads")}>
                {t("前往发布页")}
              </Button>
            )}
          </Row>
        )}
        <Toggle
          title={t("自动检查更新")}
          hint={t("运行期间每天检查一次，仅在有新版本时提醒。")}
          value={snap.settings.auto_update}
          set={(auto_update) => change({ auto_update })}
        />
      </Section>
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
        <Row
          title={t("设备适配与问题反馈")}
          hint={t("可先查看本地报告，再决定是否前往 GitHub 填写反馈。")}
        >
          <Button size="sm" variant="secondary" isDisabled={disabled} onPress={() => run("support")}>
            <CircleHelp size={15} aria-hidden />
            {t("获取支持")}
          </Button>
        </Row>
        <Row title={t("GitHub 发布页")}>
          <Button size="sm" variant="secondary" isDisabled={disabled} onPress={() => run("downloads")}>
            <Download size={15} aria-hidden />
            {t("查看版本")}
          </Button>
        </Row>
      </Section>
    </>
  )
}

export function SettingsPage({
  snap,
  save,
}: {
  snap: Snapshot
  save: (patch: Partial<Settings>) => Promise<void>
}) {
  const [pending, setPending] = useState("")
  const [error, setError] = useState("")
  const [status, setStatus] = useState("")
  const [release, setRelease] = useState<Release | null>()
  const change: Patch = (patch) => {
    setError("")
    setStatus("")
    void save(patch).catch((e) => setError(String(e)))
  }
  async function run(name: string) {
    if (pending || snap.demo) return
    setPending(name)
    setError("")
    setStatus("")
    try {
      if (name === "check") {
        setRelease(undefined)
        setRelease(await action<Release | null>("check"))
      } else if (name === "install") {
        if (!release?.trusted) return
        await action("install", { version: release.version })
        setStatus(t("已启动安装程序。"))
      } else {
        await action(name)
        if (name === "clear") setStatus(t("已清除全部电量历史。"))
      }
    } catch (e) {
      setError(String(e))
    } finally {
      setPending("")
    }
  }
  const groups: [string, string, ReactNode][] = [
    ["general", t("常规"), <General snap={snap} change={change} run={run} busy={!!pending} />],
    [
      "monitor",
      t("监控与提醒"),
      <Monitoring snap={snap} change={change} clear={() => void run("clear")} busy={!!pending} />,
    ],
    ["shortcuts", t("快捷键"), <Shortcuts snap={snap} change={change} />],
    ["devices", t("设备识别"), <Identification snap={snap} change={change} />],
    [
      "about",
      t("关于"),
      <About snap={snap} change={change} run={run} pending={pending} release={release} />,
    ],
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
      <Tabs className="w-full min-w-0" defaultSelectedKey="general">
        <Tabs.ListContainer className="max-w-full overflow-x-auto">
          <Tabs.List aria-label={t("设置分类")}>
            {groups.map(([id, name]) => (
              <Tabs.Tab id={id} key={id}>
                {name}
                <Tabs.Indicator />
              </Tabs.Tab>
            ))}
          </Tabs.List>
        </Tabs.ListContainer>
        {groups.map(([id, , panel]) => (
          <Tabs.Panel key={id} id={id} className="flex w-full min-w-0 flex-col gap-4 pt-4">
            {panel}
          </Tabs.Panel>
        ))}
      </Tabs>
    </div>
  )
}
