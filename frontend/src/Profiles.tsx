import { t } from "./i18n"
import { useEffect, useRef, useState } from "react"
import { invoke, isTauri } from "@tauri-apps/api/core"
import {
  Button,
  Card,
  Chip,
  Input,
  Label,
  ListBox,
  Select,
  Switch,
  TextArea,
  TextField,
} from "@heroui/react"
import {
  Battery,
  BatteryCharging,
  Check,
  FileJson,
  Play,
  Plus,
  Radio,
  Save,
  ScanLine,
  ShieldCheck,
  Trash2,
  Upload,
  Usb,
  X,
} from "lucide-react"

const kinds = {
  mouse: "鼠标",
  keyboard: "键盘",
  headset: "耳机",
  gamepad: "手柄",
  microphone: "麦克风",
  speaker: "音箱",
  phone: "手机",
  other: "其他",
}
const sources = {
  manual: "手动记录",
  feature: "HID Feature",
  input: "HID Input",
  heart: "LARK · HEART_GET",
}
type Mode = keyof typeof sources
type Layout = {
  type: "input" | "feature"
  vid: number
  pid: number
  usagePage: number
  usage: number
  reportId: number
  length: number
  prefix: number[]
  offset: number
  mask: number
  min: number
  max: number
  charge?: { offset: number; mask: number; inverted: boolean }
}
type Profile = {
  name: string
  kind: string
  intervalSec: number
  source: Layout | { type: "manual"; percent: number; charging: boolean } | { type: "heart"; pid: number }
}
type Saved = { id: string; enabled: boolean; profile: Profile }
type Candidate = {
  name: string
  vid: number
  pid: number
  usagePage: number
  usage: number
  feature: number
  input: number
  featureIds: number[]
  inputIds: number[]
  heart: boolean
}
type Reading = {
  percent: number
  charging: boolean
  batteries?: { name: string; percent: number; online: boolean; charging: boolean }[]
}

const hex = (n: number, size = 2) => n.toString(16).toUpperCase().padStart(size, "0")
const example: Profile = {
  name: "示例接收器",
  kind: "headset",
  intervalSec: 60,
  source: {
    type: "feature",
    vid: 4660,
    pid: 43981,
    usagePage: 65280,
    usage: 1,
    reportId: 1,
    length: 4,
    prefix: [170],
    offset: 2,
    mask: 127,
    min: 0,
    max: 100,
    charge: { offset: 3, mask: 1, inverted: false },
  },
}

function blank() {
  return {
    name: "",
    kind: "other",
    seconds: "60",
    mode: "manual" as Mode,
    percent: "",
    charging: false,
    vid: "",
    pid: "",
    page: "FF00",
    usage: "0001",
    report: "00",
    length: "",
    prefix: "",
    offset: "1",
    mask: "FF",
    min: "0",
    max: "100",
    hasCharge: false,
    chargeOffset: "2",
    chargeMask: "01",
    inverted: false,
  }
}
type Draft = ReturnType<typeof blank>
function draftOf(p: Profile): Draft {
  const s = p.source
  const common = { ...blank(), mode: s.type, kind: p.kind, name: p.name, seconds: String(p.intervalSec) }
  if (s.type === "manual") return { ...common, percent: String(s.percent), charging: s.charging }
  if (s.type === "heart") return { ...common, pid: hex(s.pid, 4) }
  return {
    ...common,
    vid: hex(s.vid, 4),
    pid: hex(s.pid, 4),
    page: hex(s.usagePage, 4),
    usage: hex(s.usage, 4),
    report: hex(s.reportId),
    length: String(s.length),
    prefix: s.prefix.map((b) => hex(b)).join(" "),
    offset: String(s.offset),
    mask: hex(s.mask),
    min: String(s.min),
    max: String(s.max),
    hasCharge: !!s.charge,
    chargeOffset: String(s.charge?.offset ?? 2),
    chargeMask: hex(s.charge?.mask ?? 1),
    inverted: !!s.charge?.inverted,
  }
}
function numberField(raw: string, name: string, base = 10) {
  const text = raw.trim()
  if (base === 16 ? !/^(?:0x)?[0-9a-f]{1,4}$/i.test(text) : !/^[0-9]{1,5}$/.test(text))
    throw new Error(name + (base === 16 ? " " + t("需要十六进制数") : " " + t("需要十进制整数")))
  return parseInt(text, base)
}
function profileOf(d: Draft): Profile {
  const name = d.name.trim()
  if (!name) throw new Error(t("请填写设备名称"))
  if (d.mode === "manual") {
    const percent = numberField(d.percent, t("电量"))
    if (percent > 100) throw new Error(t("电量应为 0 至 100"))
    return {
      name,
      kind: d.kind,
      intervalSec: 60,
      source: { type: "manual", percent, charging: d.charging },
    }
  }
  const intervalSec = numberField(d.seconds, t("轮询间隔"))
  const pid = numberField(d.pid, "PID", 16)
  if (d.mode === "heart") return { name, kind: "microphone", intervalSec, source: { type: "heart", pid } }
  const digits = d.prefix.replace(/\s/g, "")
  if (!/^(?:[0-9a-f]{2}){0,16}$/i.test(digits)) throw new Error(t("前缀请按字节输入，最多 16 个字节"))
  return {
    name,
    kind: d.kind,
    intervalSec,
    source: {
      type: d.mode,
      pid,
      vid: numberField(d.vid, "VID", 16),
      usagePage: numberField(d.page, t("用途页"), 16),
      usage: numberField(d.usage, t("用途"), 16),
      reportId: numberField(d.report, t("报告 ID"), 16),
      length: numberField(d.length, t("报告长度")),
      prefix: (digits.match(/../g) ?? []).map((s) => parseInt(s, 16)),
      offset: numberField(d.offset, t("电量偏移")),
      mask: numberField(d.mask, t("电量掩码"), 16),
      min: numberField(d.min, t("最小值")),
      max: numberField(d.max, t("最大值")),
      ...(d.hasCharge
        ? {
            charge: {
              offset: numberField(d.chargeOffset, t("充电偏移")),
              mask: numberField(d.chargeMask, t("充电掩码"), 16),
              inverted: d.inverted,
            },
          }
        : {}),
    },
  }
}

function Choice({
  label,
  options,
  value,
  onChange,
  disabled = false,
}: {
  label: string
  options: Record<string, string>
  value: string
  onChange: (v: string) => void
  disabled?: boolean
}) {
  return (
    <Select
      className="w-full min-w-0"
      value={value}
      onChange={(v) => {
        if (typeof v === "string") onChange(v)
      }}
      isDisabled={disabled}
    >
      <Label>{label}</Label>
      <Select.Trigger>
        <Select.Value />
        <Select.Indicator />
      </Select.Trigger>
      <Select.Popover>
        <ListBox>
          {Object.entries(options).map(([k, v]) => (
            <ListBox.Item id={k} key={k} textValue={t(v)}>
              {t(v)}
              <ListBox.ItemIndicator />
            </ListBox.Item>
          ))}
        </ListBox>
      </Select.Popover>
    </Select>
  )
}
function CheckField({
  label,
  checked,
  onChange,
  disabled,
}: {
  label: string
  checked: boolean
  onChange: (v: boolean) => void
  disabled: boolean
}) {
  return (
    <Switch isDisabled={disabled} isSelected={checked} onChange={onChange} size="sm">
      <Switch.Content>
        <Switch.Control>
          <Switch.Thumb />
        </Switch.Control>
        {label}
      </Switch.Content>
    </Switch>
  )
}

function ResultLine({ value }: { value: Reading }) {
  const Icon = value.charging ? BatteryCharging : Battery
  return (
    <div className="flex flex-wrap items-center gap-2 text-sm">
      <Icon size={19} className="text-accent" />
      <strong className="tabular-nums">{value.percent >= 0 ? value.percent + "%" : t("离线")}</strong>
      {value.charging && <span>{t("充电中")}</span>}
      {value.batteries?.map((b) => (
        <span key={b.name} className="text-muted">
          {b.name} {b.online ? b.percent + "%" + (b.charging ? " " + t("· 充电中") : "") : t("离线")}
        </span>
      ))}
    </div>
  )
}

function api<T>(action: string, data: unknown = {}) {
  return invoke<T>("profiles", { action, data })
}

type Confirm = "read" | "toggle" | "delete" | "save"

export function Profiles({ demo = false }: { demo?: boolean } = {}) {
  const offline = !isTauri()
  const locked = demo || offline
  const [saved, setSaved] = useState<Saved[]>([])
  const [selected, setSelected] = useState("")
  const [d, setDraft] = useState(blank)
  const [busy, setBusy] = useState(false)
  const [dirty, setDirty] = useState(false)
  const [error, setError] = useState("")
  const [note, setNote] = useState("")
  const [confirm, setConfirm] = useState<Confirm>()
  const [verified, setVerified] = useState(false)
  const [reading, setReading] = useState<Reading>()
  const [packet, setPacket] = useState("")
  const [candidates, setCandidates] = useState<Candidate[]>()
  const [showJson, setShowJson] = useState(false)
  const [raw, setRaw] = useState("")
  const file = useRef<HTMLInputElement>(null)
  const selectedRow = saved.find((r) => r.id === selected)
  const isHid = d.mode !== "manual"
  const heart = d.mode === "heart"

  useEffect(() => {
    let live = true
    if (!locked) {
      setBusy(true)
      api<Saved[]>("list")
        .then((rows) => {
          if (!live) return
          setSaved(rows)
          if (rows.length) {
            setSelected(rows[0].id)
            setDraft(draftOf(rows[0].profile))
          }
        })
        .catch((e) => {
          if (live) setError(String(e))
        })
        .finally(() => {
          if (live) setBusy(false)
        })
    }
    return () => {
      live = false
    }
  }, [locked])

  function clear() {
    setError("")
    setNote("")
    setConfirm(undefined)
    setReading(undefined)
  }
  function change(diff: Partial<Draft>) {
    clear()
    setDirty(true)
    setVerified(false)
    setDraft((prev) => ({ ...prev, ...diff }))
  }
  function select(row?: Saved) {
    clear()
    setVerified(false)
    setDirty(false)
    setSelected(row?.id ?? "")
    setDraft(row ? draftOf(row.profile) : blank())
    setPacket("")
    setCandidates(undefined)
    setShowJson(false)
  }
  async function run(work: () => Promise<void>) {
    if (busy) return
    setBusy(true)
    clear()
    try {
      await work()
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e))
    } finally {
      setBusy(false)
    }
  }

  function candidate(c: Candidate) {
    const base = { name: d.name || c.name, pid: hex(c.pid, 4) }
    if (heart) change({ ...base, kind: "microphone" })
    else {
      const mode = d.mode === "input" ? "input" : "feature"
      const ids = mode === "input" ? c.inputIds : c.featureIds
      change({
        ...base,
        vid: hex(c.vid, 4),
        page: hex(c.usagePage, 4),
        usage: hex(c.usage, 4),
        length: String(c[mode]),
        report: hex(ids[0]),
      })
    }
    setCandidates(undefined)
  }
  const choices = candidates?.filter((c) =>
    heart ? c.heart : d.mode === "input" ? c.inputIds.length : c.featureIds.length,
  )

  async function preview() {
    const profile = profileOf(d)
    if (profile.source.type === "manual") setReading(profile.source)
    else setReading(await api<Reading>("preview", { profile, packet }))
    setNote(t("模拟结果"))
  }

  async function apply(action: Confirm) {
    if (locked) return
    if (action === "read") {
      setVerified(false)
      const r = await api<Reading>("read", { id: selected, confirm: true })
      setReading(r)
      setVerified(true)
      setNote(t("实机读取成功"))
      return
    }
    const data =
      action === "save"
        ? { id: selected, profile: profileOf(d) }
        : { id: selected, confirm: true, enabled: !selectedRow?.enabled }
    const rows = await api<Saved[]>(action, data)
    setSaved(rows)
    const record =
      action === "delete"
        ? rows[0]
        : selected
          ? rows.find((row) => row.id === selected)
          : rows[rows.length - 1]
    select(record)
    if (action === "delete") setNote(t("已删除设备配置"))
    else if (action === "toggle") setNote(record?.enabled ? t("已启用") : t("已停用"))
    else setNote(isHid ? t("已保存并停用。核对协议后，可读取一次以验证配置。") : t("已保存手动电量"))
  }
  function ask(action: Confirm) {
    setConfirm(action)
    setError("")
    setNote("")
  }
  const field = (k: keyof Draft, label: string, placeholder = "", limit = 8) => (
    <TextField
      className="min-w-0"
      value={String(d[k])}
      onChange={(v) => change({ [k]: v })}
      isDisabled={busy}
    >
      <Label>{label}</Label>
      <Input className="w-full min-w-0 tabular-nums" placeholder={placeholder} maxLength={limit} />
    </TextField>
  )

  const confirmation = {
    read: heart
      ? t("已确认该 LARK 接收器支持 HEART_GET。将发送一次固定的电量查询。")
      : t("已核对报告 ID 与协议。将读取一次当前设备的电量报告。"),
    toggle: t("启用后每隔") + " " + d.seconds + " " + t("秒查询一次。拔出设备后，下一次查询会标为离线。"),
    delete: t("确定删除“") + (selectedRow?.profile.name ?? "") + t("”的本地配置？此操作无法撤销。"),
    save: t("保存更改将暂停当前设备的自动读取。修改 HID 配置后需要重新验证。"),
  }

  return (
    <section
      aria-label={t("自定义设备")}
      className="@container flex min-w-0 flex-col gap-4 text-foreground"
    >
      <div className="flex flex-wrap items-center justify-between gap-3">
        <p className="min-w-44 flex-1 text-sm text-muted">
          {locked
            ? t("演示模式仅预览，不保存配置或访问硬件。")
            : t("手动记录电量，或为未适配的 USB 设备添加读取规则。")}
        </p>
        <div className="flex flex-wrap gap-2">
          <Button
            size="sm"
            variant="tertiary"
            isDisabled={busy}
            onPress={() => {
              if (!showJson && !raw && !selected)
                setRaw(JSON.stringify({ ...example, name: t(example.name) }, null, 2))
              setShowJson(!showJson)
              clear()
            }}
          >
            <FileJson size={16} /> {showJson ? t("收起 JSON") : t("导入 / 导出")}
          </Button>
          {selectedRow && (
            <Button size="sm" variant="secondary" isDisabled={busy || dirty} onPress={() => select()}>
              <Plus size={16} /> {t("添加设备")}
            </Button>
          )}
        </div>
      </div>

      {showJson && (
        <Card>
          <Card.Header>
            <Card.Title>{t("交换设备配置")}</Card.Title>
            <Card.Description>
              {t("单个 JSON 文件，最多 8 KiB。加载后只填入表单，保存前可检查全部字段。")}
            </Card.Description>
          </Card.Header>
          <Card.Content className="gap-3">
            <TextField value={raw} onChange={setRaw} isDisabled={busy}>
              <Label>{t("配置内容")}</Label>
              <TextArea
                spellCheck={false}
                maxLength={8192}
                rows={8}
                className="w-full resize-y select-text font-mono text-xs"
              />
            </TextField>
            <input
              hidden
              ref={file}
              type="file"
              accept=".json,application/json"
              onChange={(e) => {
                const f = e.currentTarget.files?.[0]
                e.currentTarget.value = ""
                if (f)
                  void run(async () => {
                    if (f.size > 8192) throw new Error(t("文件不能超过 8 KiB"))
                    setRaw(await f.text())
                  })
              }}
            />
            <div className="flex flex-wrap gap-2">
              <Button
                size="sm"
                variant="tertiary"
                isDisabled={busy}
                onPress={() => file.current?.click()}
              >
                <Upload size={15} /> {t("选择文件")}
              </Button>
              <Button
                size="sm"
                variant="tertiary"
                isDisabled={busy}
                onPress={() => setRaw(JSON.stringify({ ...example, name: t(example.name) }, null, 2))}
              >
                {t("查看示例")}
              </Button>
              <Button
                size="sm"
                variant="tertiary"
                isDisabled={busy || !d.name.trim()}
                onPress={() =>
                  void run(async () => {
                    const obj = profileOf(d)
                    const profile = offline ? obj : await api<Profile>("validate", { profile: obj })
                    setRaw(JSON.stringify(profile, null, 2))
                    setNote(t("已生成 JSON，可选中上方内容复制"))
                  })
                }
              >
                {t("从表单生成 JSON")}
              </Button>
              <Button
                size="sm"
                variant="secondary"
                isDisabled={busy || dirty || !raw.trim() || offline}
                onPress={() =>
                  void run(async () => {
                    const p = await api<Profile>("validate", { json: raw })
                    select()
                    change(draftOf(p))
                    if (p.source.type === "feature" && p.source.reportId === 1 && p.source.length === 4)
                      setPacket("01 AA 4B 01")
                    setNote(t("配置已通过校验，请核对字段后保存"))
                  })
                }
              >
                <Check size={15} /> {t("校验并载入")}
              </Button>
            </div>
            {dirty && (
              <span className="text-xs text-muted">
                {t("请先保存或撤销当前表单的修改，再载入新配置。")}
              </span>
            )}
          </Card.Content>
        </Card>
      )}

      {saved.length > 0 && (
        <div className="flex flex-wrap items-center gap-2" aria-label={t("已保存设备")}>
          {saved.map((row) => (
            <Button
              key={row.id}
              size="sm"
              variant={selected === row.id ? "secondary" : "tertiary"}
              isDisabled={busy || dirty}
              onPress={() => select(row)}
              aria-pressed={selected === row.id}
              className="max-w-full"
            >
              {row.profile.source.type === "manual" ? <Battery size={16} /> : <Usb size={16} />}
              <span className="max-w-44 truncate">{row.profile.name}</span>
              <span className="text-xs">
                {row.enabled
                  ? row.profile.source.type === "manual"
                    ? row.profile.source.percent + "%"
                    : t("启用")
                  : t("停用")}
              </span>
            </Button>
          ))}
        </div>
      )}

      <Card>
        <Card.Header className="flex-row flex-wrap items-center justify-between gap-2">
          <Card.Title>{selectedRow ? t("编辑设备") : t("添加设备")}</Card.Title>
          {dirty ? (
            <Chip size="sm" color="warning">
              {t("未保存")}
            </Chip>
          ) : (
            selectedRow && (
              <Chip size="sm" color={selectedRow.enabled ? "success" : "default"}>
                {selectedRow.enabled ? t("已启用") : t("已停用")}
              </Chip>
            )
          )}
        </Card.Header>
        <Card.Content className="gap-4">
          <div className="grid min-w-0 grid-cols-1 gap-3 @lg:grid-cols-2 @3xl:grid-cols-3">
            {field("name", t("设备名称"), t("例如  会议室耳机"), 64)}
            <Choice
              label={t("电量来源")}
              value={d.mode}
              options={sources}
              disabled={busy}
              onChange={(v) => {
                const mode = v as Mode
                change({
                  mode,
                  ...(mode === "heart" ? { kind: "microphone", pid: "", seconds: "3" } : {}),
                })
                setCandidates(undefined)
                setPacket("")
              }}
            />
            <Choice
              label={t("设备类型")}
              value={d.kind}
              options={kinds}
              disabled={heart || busy}
              onChange={(kind) => change({ kind })}
            />
          </div>

          {!isHid ? (
            <div className="flex flex-wrap items-end gap-5">
              <div className="w-40 max-w-full">{field("percent", t("当前电量 (%)"), "0 – 100", 3)}</div>
              <div className="pb-2">
                <CheckField
                  disabled={busy}
                  label={t("正在充电")}
                  checked={d.charging}
                  onChange={(charging) => change({ charging })}
                />
              </div>
              <p className="pb-2 text-xs text-muted">{t("保存后会保留此读数，直到下次手动更新。")}</p>
            </div>
          ) : (
            <>
              <div className="space-y-3 rounded-xl bg-surface-secondary p-3">
                <div className="flex flex-wrap items-center justify-between gap-3">
                  <div className="min-w-0 flex-1">
                    <p className="text-sm font-medium">{t("选择 USB 接口")}</p>
                    <p className="mt-1 text-xs leading-relaxed text-muted">
                      {heart
                        ? t("仅兼容 VID 3547、用途 FF90 / 0001 的 LARK 接收器。0411、0412 已保留。")
                        : t(
                            "只列出厂商自定义 HID 接口，排除已适配设备与固件更新接口。扫描仅读取描述符。",
                          )}
                    </p>
                  </div>
                  <Button
                    size="sm"
                    variant="secondary"
                    isDisabled={busy || locked}
                    onPress={() =>
                      void run(async () => {
                        setCandidates(await api<Candidate[]>("candidates"))
                      })
                    }
                  >
                    <ScanLine size={15} /> {t("查找已连接设备")}
                  </Button>
                </div>
                {choices &&
                  (choices.length === 0 ? (
                    <p className="text-sm text-muted">
                      {t("没有可用的匹配接口。可核对电量来源或改用手动记录。")}
                    </p>
                  ) : (
                    <div className="flex max-h-52 flex-col gap-1 overflow-y-auto">
                      {choices.map((c, i) => {
                        const ids = d.mode === "input" ? c.inputIds : c.featureIds
                        return (
                          <Button
                            key={i}
                            variant="ghost"
                            isDisabled={busy}
                            className="h-auto min-h-11 w-full justify-start whitespace-normal text-left"
                            onPress={() => candidate(c)}
                          >
                            <Usb size={16} className="shrink-0" />
                            <span className="flex min-w-0 flex-col gap-1">
                              <span className="truncate">{c.name}</span>
                              <span className="break-all font-mono text-xs text-muted">
                                {hex(c.vid, 4)}:{hex(c.pid, 4)} · {hex(c.usagePage, 4)} /{" "}
                                {hex(c.usage, 4)}
                                {!heart &&
                                  " · ID " +
                                    ids.map((n) => hex(n)).join(", ") +
                                    " · " +
                                    (d.mode === "input" ? c.input : c.feature) +
                                    " B"}
                              </span>
                            </span>
                          </Button>
                        )
                      })}
                    </div>
                  ))}
              </div>

              <div className="grid grid-cols-2 gap-3 @2xl:grid-cols-4">
                {!heart && field("vid", "VID (Hex)", "1234", 6)}
                {field("pid", "PID (Hex)", "ABCD", 6)}
                {!heart && (
                  <>
                    {field("page", t("用途页 (Hex)"), "FF00", 6)}
                    {field("usage", t("用途 (Hex)"), "0001", 6)}
                    {field("report", t("报告 ID (Hex)"), "01", 4)}
                    {field("length", t("长度 (字节)"), "2 – 256", 3)}
                  </>
                )}
                {field("seconds", t("轮询间隔 (秒)"), "3 – 3600", 4)}
              </div>

              {!heart && (
                <>
                  <div className="border-t border-separator pt-4">
                    <h3 className="text-sm font-semibold">{t("解析电量")}</h3>
                    <p className="mt-1 text-xs leading-relaxed text-muted">
                      {t("第 0 字节是报告 ID。偏移从 1 开始，掩码取值后按量程换算成 0% 至 100%。")}
                    </p>
                  </div>
                  <div className="grid grid-cols-2 gap-3 @2xl:grid-cols-4">
                    {field("offset", t("电量偏移"), "1", 3)}
                    {field("mask", t("电量掩码 (Hex)"), "FF", 4)}
                    {field("min", t("原始最小值"), "0", 3)}
                    {field("max", t("原始最大值"), "100", 3)}
                  </div>
                  {field(
                    "prefix",
                    t("固定前缀 (Hex，可留空)"),
                    t("报告 ID 之后的固定字节，例如 AA 0F"),
                    48,
                  )}
                  <CheckField
                    disabled={busy}
                    label={t("解析充电状态")}
                    checked={d.hasCharge}
                    onChange={(hasCharge) => change({ hasCharge })}
                  />
                  {d.hasCharge && (
                    <div className="grid grid-cols-2 items-end gap-3 @xl:grid-cols-3">
                      {field("chargeOffset", t("充电偏移"), "2", 3)}
                      {field("chargeMask", t("充电掩码 (Hex)"), "01", 4)}
                      <div className="pb-2">
                        <CheckField
                          disabled={busy}
                          label={t("低电平表示充电")}
                          checked={d.inverted}
                          onChange={(inverted) => change({ inverted })}
                        />
                      </div>
                    </div>
                  )}
                </>
              )}

              <div className="flex flex-wrap items-end gap-2 border-t border-separator pt-4">
                <TextField
                  className="min-w-40 flex-1"
                  value={packet}
                  onChange={(v) => {
                    clear()
                    setPacket(v)
                  }}
                  isDisabled={busy}
                >
                  <Label>{t("模拟报告 (Hex)")}</Label>
                  <TextArea
                    rows={2}
                    maxLength={1024}
                    className="resize-y font-mono text-xs"
                    spellCheck={false}
                    placeholder={
                      heart ? t("输入 64 字节的 HEART_GET 响应") : t("包含报告 ID，例如 01 AA 4B 01")
                    }
                  />
                </TextField>
                <Button
                  variant="secondary"
                  isDisabled={busy || offline || !packet.trim()}
                  onPress={() => void run(preview)}
                >
                  <Play size={15} /> {t("模拟解析")}
                </Button>
              </div>
              <p className="flex gap-2 text-xs leading-relaxed text-muted">
                <ShieldCheck size={16} className="shrink-0" />
                {t("只使用已知电量协议。保存 HID 规则后默认停用，实机读取成功并确认启用后才会定时查询。")}
              </p>
            </>
          )}

          <div className="flex flex-wrap items-center gap-2 border-t border-separator pt-4">
            <Button
              isDisabled={busy || !dirty || locked}
              onPress={() => {
                if (selectedRow?.enabled && (selectedRow.profile.source.type !== "manual" || isHid))
                  ask("save")
                else void run(() => apply("save"))
              }}
            >
              <Save size={16} />
              {isHid ? t("保存配置") : t("保存电量")}
            </Button>
            {!isHid && (
              <Button variant="tertiary" isDisabled={busy} onPress={() => void run(preview)}>
                {t("预览")}
              </Button>
            )}
            {dirty && (
              <Button variant="tertiary" isDisabled={busy} onPress={() => select(selectedRow)}>
                <X size={16} />
                {t("撤销修改")}
              </Button>
            )}
            {selectedRow && !dirty && (
              <>
                {isHid && (
                  <Button variant="secondary" isDisabled={busy || locked} onPress={() => ask("read")}>
                    <Radio size={16} /> {t("读取一次")}
                  </Button>
                )}
                <Button
                  variant="tertiary"
                  isDisabled={busy || locked || (isHid && !selectedRow.enabled && !verified)}
                  onPress={() =>
                    !selectedRow.enabled && isHid ? ask("toggle") : void run(() => apply("toggle"))
                  }
                >
                  {selectedRow.enabled ? t("停用") : t("启用")}
                </Button>
                <Button
                  variant="danger-soft"
                  size="sm"
                  className="ml-auto"
                  isDisabled={busy || locked}
                  onPress={() => ask("delete")}
                >
                  <Trash2 size={15} /> {t("删除")}
                </Button>
              </>
            )}
          </div>
          {confirm && (
            <div
              className="flex flex-wrap items-center gap-2 rounded-xl bg-surface-secondary p-3"
              role="group"
              aria-label={t("确认操作")}
            >
              <span className="min-w-40 flex-1 text-sm">{confirmation[confirm]}</span>
              <Button variant="tertiary" size="sm" onPress={() => setConfirm(undefined)}>
                {t("取消")}
              </Button>
              <Button
                variant={confirm === "delete" ? "danger" : "primary"}
                size="sm"
                onPress={() => void run(() => apply(confirm))}
              >
                {confirm === "delete"
                  ? t("确认删除")
                  : confirm === "read"
                    ? t("确认读取")
                    : confirm === "toggle"
                      ? t("确认启用")
                      : t("保存并暂停")}
              </Button>
            </div>
          )}
          <div
            role="status"
            aria-live="polite"
            className="flex flex-wrap items-center gap-3 empty:hidden"
          >
            {busy && <span className="text-sm text-muted">{t("处理中…")}</span>}
            {note && <span className="text-sm text-muted">{note}</span>}
            {reading && <ResultLine value={reading} />}
            {error && <p className="break-all text-sm text-danger">{t(error)}</p>}
          </div>
        </Card.Content>
      </Card>
    </section>
  )
}
