import larkSample from "../../docs/custom-device.lark-a2.json"
import combinedSample from "../../docs/custom-device.multi-report.json"
import { useEffect, useState, useRef, useLayoutEffect } from "react"
import { isTauri } from "@tauri-apps/api/core"
import {
  AlertDialog,
  Button,
  Card,
  Chip,
  Description,
  Input,
  Label,
  ListBox,
  Modal,
  Select,
  Spinner,
  Switch,
  TextArea,
  TextField,
} from "@heroui/react"
import {
  ArrowLeft,
  ArrowRight,
  BatteryCharging,
  BatteryMedium,
  BookOpen,
  Check,
  ChevronRight,
  FileJson,
  Copy,
  Headphones,
  Mic,
  FlaskConical,
  Info,
  Pause,
  Play,
  Plus,
  RefreshCw,
  ScanLine,
  ShieldCheck,
  Trash2,
  Upload,
  Usb,
} from "lucide-react"
import { t, localizeMessage } from "./i18n"
import { action, call } from "./model"
import { formatReading } from "./reading"
import inputSample from "../../docs/custom-device.input.json"
import featureSample from "../../docs/custom-device.example.json"

import { copy } from "./clipboard"
import { buildTitle, kindHint, deviceKinds } from "./PartsPicker"
import {
  ReportPlan, ConfirmTaskQuery, buildPlan, editPlan, hasQuery, replyLabels, queryHint, queryTitle,
} from "./ReportPlan"
import { MultiEditor, PartReadings, ScaleSelect } from "./MultiEditor"
import {
  browserPreview,
  buildParts,
  checkParts,
  editParts,
  local,
  multiTitle,
  partName,
  referenceHint,
  replyPackets,
  scaleNames,
  setScale,
  templates,
  templateKeys,
  templateOf,
  title,
  type Endpoint,
  type Mode,
  type Profile,
  type Reading,
  type Report,
  type Scale,
  type Template,
} from "./multiProfile"

type Candidate = Endpoint & {
  name: string
  input: number
  feature: number
  output?: number
  outputIds?: number[]
  inputIds: number[]
  featureIds: number[]
  ambiguous: boolean
}
type RecordRow = { id: string; enabled: boolean; profile: Profile }
type Match = { offset: number; mask: number; report: Report }
type Sample = { percent: number; matches: Match[]; readable: Report[] }
type Request = "sample" | "test" | "remove" | "pause" | "enable" | "save"
const panel = "min-w-0 gap-4 p-5"
const caption = "text-xs leading-5 text-muted"
const columns = "grid min-w-0 grid-cols-1 gap-4 @lg:grid-cols-2"
const hex = (n: number, size = 2) => n.toString(16).toUpperCase().padStart(size, "0")
const ids = (c: Endpoint) =>
  hex(c.vid, 4) + ":" + hex(c.pid, 4) + " · " + hex(c.usagePage, 4) + " / " + hex(c.usage, 4)
const reportName = (r: Report) =>
  "HID " + (r.type === "input" ? "Input" : "Feature") + " · ID " + hex(r.reportId) + " · " + r.length + " B"
const types: Mode[] = ["input", "feature"]
const lark = larkSample as Profile
const api = <T,>(op: string, data: unknown = {}) => call<T>("profiles", { action: op, data })
const errorMessage = localizeMessage

function reports(c: Candidate): Report[] {
  const { vid, pid, usagePage, usage } = c
  return types.flatMap((type) =>
    (type === "input" ? c.inputIds : c.featureIds).map((reportId) => ({
      vid,
      pid,
      usagePage,
      usage,
      type,
      reportId,
      length: c[type],
    })),
  )
}

const modelId = (c: Endpoint) => hex(c.vid, 4) + ":" + hex(c.pid, 4)
const keyOf = (r: Report) => ids(r) + " · " + reportName(r)
function devices(rows: Candidate[]) {
  const grouped = new Map<string, Candidate[]>()
  for (const c of rows) {
    if (!c.inputIds.length && !c.featureIds.length) continue
    const key = modelId(c)
    const list = grouped.get(key) ?? []
    list.push(c)
    grouped.set(key, list)
  }
  return Array.from(grouped.values(), (list) => ({
    ...list[0],
    ambiguous: list.some((c) => c.ambiguous),
    options: list.flatMap(reports),
  }))
}
function decodeRound(
  requests: Report[],
  responses: ({ matches: Omit<Match, "report">[] } | null)[],
  percent: number,
): Sample {
  const readable: Report[] = []
  const matches = responses.flatMap((res, i) => {
    if (!res) return []
    const report = requests[i]
    readable.push(report)
    return res.matches.map((m) => ({ ...m, report }))
  })
  return { percent, matches, readable }
}

function example(type: Mode): Profile {
  // Use the same fixtures as the downloadable guide so the byte layouts
  // cannot drift from the examples people import.
  if (type === "feature") return { ...(featureSample as Profile), name: t("示例接收器") }
  const preset = structuredClone(inputSample) as Profile
  if (preset.source.batteries?.length === 1)
    preset.source.batteries[0].name = local("电池", "電池", "Battery")
  return {
    ...preset,
    name: t("示例手柄"),
  }
}

function fields(p?: Profile) {
  const s = p && !p.source.batteries ? p.source : undefined
  return {
    batteries: p?.source.batteries ? editParts(p.source.batteries) : undefined,
    connection: p?.source.connection,
    plan: editPlan(p?.source),
    name: p?.name ?? "",
    kind: p?.kind ?? "other",
    interval: String(p?.intervalSec ?? 60),
    offset: s ? String(s.offset) : "",
    mask: hex(s?.mask ?? 255),
    min: String(s?.min ?? 0),
    max: String(s?.max ?? 100),
    prefix: p?.source.prefix?.map((n) => hex(n)).join(" ") ?? "",
    charging: !!s?.charge,
    flag: s?.charge ? String(s.charge.offset) : "",
    bit: hex(s?.charge?.mask ?? 1),
    inverted: !!s?.charge?.inverted,
  }
}
type Draft = ReturnType<typeof fields>

function build(report: Report, d: Draft): Profile {
  const integer = (raw: string, label: string, base = 10) => {
    const v = raw.trim()
    if (base === 16 ? !/^(0x)?[a-f\d]{1,2}$/i.test(v) : !/^\d{1,4}$/.test(v))
      throw Error(label + " · " + (base === 16 ? t("需要十六进制数") : t("需要十进制整数")))
    return parseInt(v, base)
  }
  const prefix = d.prefix.replace(/\s/g, "")
  if (!/^(?:[\da-f]{2}){0,16}$/i.test(prefix)) throw Error(t("前缀请按字节输入，最多 16 个字节"))
  const intervalSec = integer(d.interval, t("读取间隔"))
  if (intervalSec < 3 || intervalSec > 3600) throw Error(t("读取间隔须为 3 至 3600 秒。"))
  const { vid, pid, type, usagePage, usage, reportId, length } = report
  // Only the declared fields are serialized. Local approval is never part of a profile.
  const source = {
    vid,
    pid,
    type,
    usagePage,
    usage,
    reportId,
    length,
    prefix: (prefix.match(/../g) ?? []).map((v) => parseInt(v, 16)),
    ...buildPlan(d.plan, d.prefix),
    ...(d.connection ? { connection: d.connection } : {}),
  }
  return {
    name: d.name.trim(),
    kind: d.kind,
    intervalSec,
    source: d.batteries
      ? { ...source, batteries: buildParts(d.batteries) }
      : {
          ...source,
          offset: integer(d.offset, t("电量位置")),
          mask: integer(d.mask, t("电量掩码"), 16),
          min: integer(d.min, t("最小值")),
          max: integer(d.max, t("最大值")),
          ...(d.charging
            ? {
                charge: {
                  offset: integer(d.flag, t("充电位置")),
                  mask: integer(d.bit, t("充电掩码"), 16),
                  inverted: d.inverted,
                },
              }
            : {}),
        },
  }
}

// A single hit can be a coincidental match with an unrelated status byte.
// Require two distinct reference levels, not two reads of the same level.
function common(a: Sample, b: Sample): Match[] {
  if (a.percent === b.percent) return []
  return a.matches.flatMap((left) => {
    const right = b.matches.find((m) => m.offset === left.offset && keyOf(m.report) === keyOf(left.report))
    return right ? [{ ...left, mask: Math.min(left.mask, right.mask) }] : []
  })
}

function SelectField({
  label,
  options,
  value,
  hint,
  disabled,
  change,
}: {
  label: string
  options: [string, string][]
  value: string
  hint: string
  disabled: boolean
  change: (v: string) => void
}) {
  return (
    <Select
      className="min-w-0"
      isDisabled={disabled}
      value={value}
      onChange={(v) => {
        if (typeof v === "string") change(v)
      }}
    >
      <Label>{label}</Label>
      <Select.Trigger className="min-w-0 shadow-none border border-separator">
        <Select.Value className="min-w-0 truncate" />
        <Select.Indicator />
      </Select.Trigger>
      <Select.Popover className="max-h-64">
        <ListBox>
          {options.map(([key, text]) => (
            <ListBox.Item key={key} id={key} textValue={text}>
              {text}
              <ListBox.ItemIndicator />
            </ListBox.Item>
          ))}
        </ListBox>
      </Select.Popover>
      <Description className={caption}>{hint}</Description>
    </Select>
  )
}
function Toggle({
  label,
  hint,
  value,
  disabled,
  change,
}: {
  label: string
  hint: string
  value: boolean
  disabled: boolean
  change: (v: boolean) => void
}) {
  return (
    <Switch size="sm" isDisabled={disabled} isSelected={value} onChange={change}>
      <Switch.Content>
        <Switch.Control>
          <Switch.Thumb />
        </Switch.Control>
        <Label className="text-sm font-medium">{label}</Label>
      </Switch.Content>
      <Description className={caption}>{hint}</Description>
    </Switch>
  )
}
function Result({ r, simulated, charging }: { r: Reading; simulated: boolean; charging: boolean }) {
  const Icon = r.charging ? BatteryCharging : BatteryMedium
  return (
    <div
      role="status"
      className="flex flex-wrap items-center gap-2 rounded-xl bg-success-soft px-3 py-2.5 text-sm text-success-soft-foreground"
    >
      <Icon size={18} aria-hidden />
      {simulated ? t("模拟结果") : t("实机读数")}
      <strong className="text-base tabular-nums">{formatReading(r)}</strong>
      {r.batteries?.length ? (
        <PartReadings cells={r.batteries} />
      ) : (
        charging && (r.charging ? t("充电中") : t("未充电"))
      )}
    </div>
  )
}

type ProfileProps = {
  demo?: boolean
  importFirst?: boolean
  onBuild?: () => void
  initialProfile?: unknown
  initialPacket?: string
}
export function Profiles(props: ProfileProps = {}) {
  return <Wizard key={String(props.demo)} {...props} />
}
function Wizard({ demo = false, importFirst = false, initialProfile, initialPacket, onBuild }: ProfileProps) {
  // The lab supplies a typed fixture. Pasted and file imports go through Rust first.
  const input = initialProfile as Profile | undefined
  const presetKey = input && !hasQuery(input) && !input.source.reports?.length && templateOf(input.source)
  const seed =
    input && presetKey && input.name === templates[presetKey].profile.name
      ? { ...input, name: title(presetKey) }
      : input
  const desktop = isTauri(),
    locked = demo || !desktop
  const [saved, setSaved] = useState<RecordRow[]>([])
  const [binding, setBinding] = useState("")
  const current = saved.find((row) => row.id === binding)
  const [step, setStep] = useState(seed ? 1 : 0)
  const [draft, setDraft] = useState(() => fields(seed))
  const [candidates, setCandidates] = useState<Candidate[]>([])
  const [report, setReport] = useState<Report | undefined>(seed?.source)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState("")
  const [note, setNote] = useState("")
  const [samples, setSamples] = useState<Sample[]>([])
  const [reference, setReference] = useState("")
  const [protocol, setProtocol] = useState(!!seed)
  const [simulated, setSimulated] = useState(false)
  const [preview, setPreview] = useState<Reading>()
  const [packet, setPacket] = useState(initialPacket ?? "")
  const [problem, setProblem] = useState("")
  const [verified, setVerified] = useState<Reading>()
  const [confirm, setConfirm] = useState<Request>()
  const [review, setReview] = useState<{ op: "test" | "enable"; profile: Profile }>()
  const [importing, setImporting] = useState(importFirst)
  const [raw, setRaw] = useState("")
  const file = useRef<HTMLInputElement>(null)
  const wizard = useRef<HTMLElement>(null)
  useLayoutEffect(() => {
    wizard.current?.closest("main")?.scrollTo(0, 0)
  }, [step])
  const [dirty, setDirty] = useState(!!seed)
  const channels = devices(candidates)
  const active = report && !simulated ? channels.find((c) => modelId(c) === modelId(report)) : undefined
  const options = active ? active.options : report ? [report] : []
  const chosen = report && options.find((r) => keyOf(r) === keyOf(report))
  const [single, setSingle] = useState(false)
  const tooMany = !single && options.length > 12
  const requests = samples[0]?.readable ?? (single && chosen ? [chosen] : options)
  const multi = draft.batteries
  const sends = !!draft.plan.query || draft.plan.reports.some((r) => r.query)
  const channel = report && candidates.find((c) => ids(c) === ids(report))
  const sampleId = multi && report && !sends && !draft.plan.reports.length && templateOf(report)
  const larkReceiver = report && keyOf(report) === keyOf(lark.source)
  const availableReports = channels
    .filter((c) => !c.ambiguous)
    .flatMap((c) => c.options.map((r) => ({ label: c.name || t("未命名设备"), report: r })))
  const steps = [t("选择设备"), t("识别电量"), t("验证并启用")]
  const matches = samples.length === 2 ? common(samples[0], samples[1]) : []
  const allowed = multi ? multi.length > 0 : protocol || matches.length === 1
  const modes: [string, string][] = deviceKinds().map(([key, label]) => [key, label])
  const titles = {
    sample: t("确认只读比对？"),
    test: t("从设备读取一次电量？"),
    save: t("保存并暂停自动读取？"),
    remove: t("删除设备配置？"),
    enable: t("确认启用电量监测？"),
    pause: t("暂停电量监测？"),
  }
  const help = {
    sample: t("仅比对你提供的电量值，不显示原始报告，也不会启动定时读取。"),
    test: t("确认设备无误后，只测试一次。测试成功后仍需手动启用监测。"),
    save: t("修改后的配置将在实机验证通过后才能再次启用。"),
    remove: t("只删除本机的这份配置，此操作无法撤销。"),
    enable: t("请先核对实机读数。启用后将按设定间隔读取电量。"),
    pause: t("保留配置并停止定时读取。重新启用前需要再次测试。"),
  }
  const verbs = {
    sample: t("确认比对"),
    test: t("确认读取"),
    save: t("保存并暂停"),
    remove: t("确认删除"),
    enable: t("确认启用"),
    pause: t("确认暂停"),
  }
  useEffect(() => {
    if (locked) return
    let mounted = true
    setBusy(true)
    Promise.allSettled([api<RecordRow[]>("list"), api<Candidate[]>("candidates")])
      .then(([rows, c]) => {
        if (!mounted) return
        if (rows.status === "fulfilled") setSaved(rows.value)
        if (c.status === "fulfilled") setCandidates(c.value)
        if (rows.status === "rejected") setError(errorMessage(rows.reason))
        else if (c.status === "rejected") setError(errorMessage(c.reason))
      })
      .finally(() => {
        if (mounted) setBusy(false)
      })
    return () => {
      mounted = false
    }
  }, [locked])

  function reset() {
    setError("")
    setNote("")
    setVerified(undefined)
    setPreview(undefined)
    setProblem("")
  }
  function change(diff: Partial<Draft>) {
    reset()
    setDraft((d) => ({ ...d, ...diff }))
    setDirty(true)
  }
  function editBatteries(scale?: Scale) {
    // A single part also supports named states, bar counts and an independent
    // status byte. Keep the user's existing byte and charge flag when switching.
    const part = {
      name: local("电池", "電池", "Battery"),
      offset: draft.offset,
      mask: draft.mask,
      min: draft.min,
      max: draft.max,
      charge: draft.charging
        ? { offset: draft.flag, mask: draft.bit, inverted: draft.inverted }
        : undefined,
    }
    change({ batteries: scale || draft.offset ? [setScale(part, scale ?? "percent")] : [] })
    setProtocol(true)
    setSamples([])
    setSingle(true)
    setReference("")
  }
  function load(p?: Profile, id = "", sample = false) {
    reset()
    setSamples([])
    setReference("")
    setProtocol(!!p)
    setDirty(!id)
    setDraft(fields(p))
    setReport(p?.source)
    setBinding(id)
    const k = !hasQuery(p) && !p?.source.reports?.length && p?.source.batteries && templateOf(p.source)
    setSimulated(sample && !k)
    setPacket(
      k
        ? templates[k].packet
        : sample
          ? p?.source.type === "input"
            ? "02 88"
            : "01 AA 4B 01"
          : "",
    )
    setSingle(!!p)
    setStep(sample || (!id && (p?.source.batteries || hasQuery(p))) ? 1 : p ? 2 : 0)
  }
  function preset(k: Template) {
    load({ ...templates[k].profile, name: title(k) }, "", true)
  }

  function pick(c: Candidate & { options: Report[] }) {
    if (modelId(c) === modelId(lark.source)) {
      const receiver = candidates.find((item) => ids(item) === ids(lark.source))
      const bytes = larkSample.source.query.bytes
      if (!receiver || receiver.output !== bytes.length || !receiver.outputIds?.includes(bytes[0]) ||
          !c.options.some((r) => keyOf(r) === keyOf(lark.source))) {
        setError(local(
          "接收器的报告 ID 或长度与 LARK A2 协议不符，请检查 USB 接口。",
          "接收器的報告 ID 或長度與 LARK A2 協定不符，請檢查 USB 介面。",
          "The report ID or length does not match LARK A2. Check the USB interface.",
        ))
        return
      }
      load(lark)
      setPacket(templates.microphones.packet)
      setNote(local(
        "已载入 LARK A2 配置。当前使用示例回包试算，下一步可授权实机试读。",
        "已載入 LARK A2 設定。目前使用範例回覆試算，下一步可授權實機試讀。",
        "Loaded the LARK A2 profile with a sample reply. Review it before authorizing a live test in the next step.",
      ))
      return
    }
    load()
    setReport(c.options[0])
    const name = (c.name.trim() || t("未命名设备")).slice(0, 64)
    setDraft({ ...fields(), name, kind: kindHint(name) })
    setStep(1)
  }
  async function run(work: () => Promise<void>) {
    if (busy) return
    setBusy(true)
    setError("")
    setNote("")
    try {
      await work()
    } catch (e) {
      setError(errorMessage(e))
    } finally {
      setBusy(false)
    }
  }
  function ask(request: Request) {
    setError("")
    setNote("")
    if (sends && (request === "test" || request === "enable")) {
      // Review the canonical profile including defaults. Never authorize a later rule by ID alone.
      void run(async () => {
        const snapshot = !dirty && current
          ? current.profile
          : await api<Profile>("validate", { profile: profile() })
        if (!hasQuery(snapshot)) throw Error(t("设备或规则已变化，请重新测试"))
        setReview({ op: request, profile: snapshot })
      })
      return
    }
    setConfirm(request)
  }
  function profile(layoutOnly = false) {
    if (!report) throw Error(t("请先选择设备。"))
    if (!draft.name.trim()) throw Error(t("请填写设备名称"))
    // An unfinished interval in step 3 must not block navigation from step 2.
    const incomplete = !/^\d{1,4}$/.test(draft.interval) || Number(draft.interval) < 3 || Number(draft.interval) > 3600
    const p = build(report, layoutOnly && incomplete ? { ...draft, interval: "60" } : draft)
    if (p.source.batteries) checkParts(p.source)
    return p
  }
  useEffect(() => {
    if (step !== 1 || !protocol || !multi) return
    let stale = false
    const timer = window.setTimeout(async () => {
      try {
        const p = profile(true)
        if (!p.source.batteries || !packet.trim()) return
        const reading = desktop
          ? await api<Reading>("preview", { profile: p, packet: replyPackets(p.source, packet) })
          : browserPreview(p.source, packet)
        if (!stale) setPreview(reading)
      } catch (e) {
        if (!stale) setProblem(errorMessage(e))
      }
    }, 160)
    return () => {
      stale = true
      window.clearTimeout(timer)
    }
  }, [report, draft, protocol, step, packet, desktop])

  async function simulate() {
    const p = profile(true)
    setPreview(undefined)
    if (desktop) setPreview(await api<Reading>("preview", { profile: p, packet: replyPackets(p.source, packet) }))
    else {
      // Browser-only preview for the included examples. Desktop validation,
      // verification and persistence are always performed by Rust.
      const src = p.source
      if (src.batteries) return
      const text = packet.replace(/\s/g, "")
      const data = (text.match(/../g) ?? []).map((n) => parseInt(n, 16))
      if (
        !/^(?:[a-f\d]{2})+$/i.test(text) ||
        data.length !== src.length ||
        data[0] !== src.reportId ||
        src.prefix.some((v, i) => data[i + 1] !== v) ||
        src.offset < 1 ||
        src.offset >= data.length ||
        !src.mask ||
        src.max <= src.min
      )
        throw Error(t("报告长度、报告 ID 或固定前缀不匹配"))
      const bits = src.mask / (src.mask & -src.mask)
      const charge = src.charge
      if (src.prefix.length >= src.offset || bits & (bits + 1) || src.max > bits)
        throw Error(t("电量掩码需为连续位，且能表示整个量程"))
      if (
        charge &&
        (charge.offset >= data.length ||
          charge.offset <= src.prefix.length ||
          !charge.mask ||
          charge.mask & (charge.mask - 1) ||
          (charge.offset === src.offset && charge.mask & src.mask))
      )
        throw Error(t("充电位须在报告内，掩码仅含一位，不能与前缀或电量重叠"))
      const raw = (data[src.offset] & src.mask) / (src.mask & -src.mask)
      if (raw < src.min || raw > src.max) throw Error(t("原始电量超出量程，已丢弃读数"))
      setPreview({
        percent: Math.round(((raw - src.min) * 100) / (src.max - src.min)),
        charging: !!src.charge && Boolean(data[src.charge.offset] & src.charge.mask) !== src.charge.inverted,
      })
    }
  }
  async function apply(request: Request, reviewed?: Profile) {
    if (locked || simulated) return
    if (sends && (request === "test" || request === "enable") && !reviewed)
      throw Error(t("请先确认设备及读取协议"))
    const consent = reviewed ? { confirmQuery: true, profile: reviewed } : {}
    if (request === "sample" && report) {
      const percent = Number(reference)
      const response = await api<({ matches: Omit<Match, "report">[] } | null)[]>("sample", {
        reports: requests.map(({ type, vid, pid, usagePage, usage, reportId, length }) => ({
          type,
          vid,
          pid,
          usagePage,
          usage,
          reportId,
          length,
        })),
        percent,
        confirm: true,
      })
      const next = decodeRound(requests, response, percent)
      if (samples.length && next.readable.length !== requests.length)
        throw Error(t("部分报告暂时不可读，请唤醒设备并重试。"))
      const batch = [...samples, next]
      setSamples(batch)
      setReference("")
      if (batch.length === 2) {
        const hits = common(batch[0], next)
        if (hits.length === 1) {
          setReport(hits[0].report)
          change({
            batteries: undefined,
            offset: String(hits[0].offset),
            mask: hex(hits[0].mask),
            min: "0",
            max: "100",
            prefix: "",
            charging: false,
          })
          setStep(2)
          setNote(t("已找到匹配的电量数据。请保存并测试，核对实际电量。"))
        }
      }
      return
    }
    if (request === "save" || request === "test") {
      setVerified(undefined)
      let id = binding
      if (!id || dirty) {
        const rows = await api<RecordRow[]>("save", { id, profile: reviewed ?? profile() })
        const row = id ? rows.find((r) => r.id === id) : rows.at(-1)
        setSaved(rows)
        if (!row) throw Error(t("找不到该设备，请刷新列表"))
        id = row.id
        setBinding(id)
        setDirty(false)
      }
      if (request === "test") setVerified(await api<Reading>("read", { id, confirm: true, ...consent }))
      else setNote(t("已保存为停用状态。测试成功后即可启用。"))
      return
    }
    if (!current) return
    const rows = await api<RecordRow[]>(request === "remove" ? "delete" : "toggle", {
      id: current.id,
      confirm: true,
      enabled: request === "enable",
      ...consent,
    })
    setSaved(rows)
    const row = rows.find((r) => r.id === current.id)
    load(row?.profile, row?.id)
    setNote(
      request === "remove"
        ? t("已删除设备配置")
        : request === "enable"
          ? t("已启用电量监测。")
          : t("已暂停电量监测。"),
    )
  }

  function field(k: keyof Draft, label: string, hint: string, placeholder = "", maxLength = 4) {
    return (
      <TextField
        className="min-w-0"
        isDisabled={busy || (k === "interval" && !!larkReceiver)}
        value={String(draft[k])}
        onChange={(v) => change({ [k]: v })}
      >
        <Label>{label}</Label>
        <Input
          placeholder={placeholder}
          maxLength={maxLength}
          className="min-w-0 w-full border border-separator shadow-none"
        />
        <Description className={caption}>{hint}</Description>
      </TextField>
    )
  }
  const errorLine = error && (
    <p
      role="alert"
      className="rounded-xl bg-danger-soft px-3 py-2 text-sm break-words text-danger-soft-foreground"
    >
      {error}
    </p>
  )
  const deviceInfo = report && (
    <div className="flex flex-wrap items-center gap-x-3 gap-y-1 text-sm">
      <Usb size={16} className="shrink-0 text-accent" aria-hidden />
      <strong className="min-w-0 max-w-full truncate">{draft.name}</strong>
      {((step === 1 && (protocol || single)) || simulated) && (
        <span className="text-xs text-muted">{reportName(report)}</span>
      )}
      {(confirm === "test" || confirm === "enable") && (
        <span className="text-xs text-muted">{modelId(report)}</span>
      )}
      {confirm === "sample" && (
        <span className="text-xs text-muted">
          {modelId(report)} · {requests.length} {t("份只读报告")}
        </span>
      )}
    </div>
  )
  const canSample =
    /^\d{1,3}$/.test(reference) &&
    Number(reference) >= 1 &&
    Number(reference) <= 100 &&
    Number(reference) !== samples[0]?.percent &&
    !locked &&
    !busy &&
    !simulated &&
    !!chosen &&
    !active?.ambiguous &&
    !current?.enabled

  function next() {
    setNote("")
    setError("")
    if (!draft.name.trim()) {
      setError(t("请填写设备名称"))
      return
    }
    if (!step) setStep(1)
    else
      void run(async () => {
        const p = profile(true)
        if (desktop) await api<Profile>("validate", { profile: p })
        setStep(2)
      })
  }
  const presets = templateKeys.map((k) => {
    const Icon = k === "earbuds" ? Headphones : Mic
    return (
      <Button
        key={k}
        variant={sampleId === k && multi ? "primary" : "secondary"}
        aria-pressed={sampleId === k && !!multi}
        isDisabled={busy}
        size="sm"
        onPress={() => preset(k)}
      >
        <Icon size={15} />
        {title(k)}
      </Button>
    )
  })
  return (
    <section
      ref={wizard}
      aria-label={t("自定义设备")}
      className="@container flex min-w-0 flex-col gap-4 text-foreground"
    >
      <div className="flex flex-wrap items-center gap-2">
        <p className="min-w-48 flex-1 text-sm leading-6 text-muted">
          {locked ? t("演示模式可试算，无法保存配置或访问硬件。") : t("为尚未识别的 USB 外设添加电量监测。")}
        </p>
        <Button
          size="sm"
          variant="ghost"
          className="text-accent"
          onPress={() => void run(() => action("tutorial"))}
          isDisabled={busy}
        >
          <BookOpen size={15} aria-hidden />
          {t("GitHub 教程")}
        </Button>
        <Button
          size="sm"
          variant="outline"
          isDisabled={busy}
          onPress={() => {
            setRaw("")
            setError("")
            setImporting(true)
          }}
        >
          <FileJson size={15} aria-hidden />
          {t("导入配置")}
        </Button>
        {(binding || report) && (
          <Button size="sm" variant="secondary" isDisabled={busy} onPress={() => load()}>
            <Plus size={15} />
            {t("添加设备")}
          </Button>
        )}
      </div>
      {!!saved.length && (
        <div className="flex gap-2 overflow-x-auto pb-1" role="group" aria-label={t("已保存的设备")}>
          {saved.map((row) => (
            <Button
              key={row.id}
              isDisabled={busy}
              variant={binding === row.id ? "secondary" : "outline"}
              size="sm"
              className="max-w-64 shrink-0"
              onPress={() => load(row.profile, row.id)}
            >
              <span className="truncate">{row.profile.name}</span>
              <span className="text-xs text-muted">{row.enabled ? t("已启用") : t("已停用")}</span>
            </Button>
          ))}
        </div>
      )}
      <Card className={panel}>
        <ol className="flex items-center gap-2 border-b border-separator pb-4 @xl:gap-4">
          {steps.map((label, i) => (
            <li
              key={i}
              aria-current={step === i ? "step" : undefined}
              className={
                "flex min-w-0 flex-1 items-center gap-2 text-sm " +
                (i === step ? "font-semibold" : "text-muted")
              }
            >
              <span
                className={
                  "grid size-6 shrink-0 place-items-center rounded-full text-xs font-semibold " +
                  (i === step
                    ? "bg-accent text-accent-foreground"
                    : i < step
                      ? "bg-accent-soft text-accent-soft-foreground"
                      : "bg-default")
                }
              >
                {i < step ? <Check size={14} aria-hidden /> : i + 1}
              </span>
              <span className="min-w-0 leading-5">{label}</span>
              {i < 2 && <span className="hidden h-px flex-1 bg-separator @lg:block" />}
            </li>
          ))}
        </ol>
        {step === 0 && (
          <>
            <div className="flex flex-wrap items-center justify-between gap-3">
              <div className="min-w-48 flex-1">
                <Card.Title>{t("选择要添加的外设")}</Card.Title>
                <p className={"mt-1 " + caption}>
                  {t("已自动查找 USB 设备。插入接收器后，点「查找设备」刷新列表。")}
                </p>
              </div>
              <Button
                size="sm"
                variant={report ? "secondary" : "primary"}
                isDisabled={busy || locked}
                onPress={() =>
                  void run(async () => {
                    const results = await api<Candidate[]>("candidates")
                    setCandidates(results)
                  })
                }
              >
                <ScanLine size={15} aria-hidden />
                {t("查找设备")}
              </Button>
            </div>
            {channels.length > 0 ? (
              <div role="group" aria-label={t("可用接口")} className="max-h-56 space-y-1 overflow-y-auto">
                {channels.map((c, i) => {
                  const selected = !!report && modelId(report) === modelId(c)
                  return (
                    <Button
                      key={ids(c) + i}
                      variant="ghost"
                      aria-pressed={selected}
                      className={
                        "h-auto min-h-14 w-full justify-start gap-3 rounded-xl border px-3 py-2 text-left whitespace-normal " +
                        (selected ? "border-accent/50 bg-accent-soft" : "border-separator")
                      }
                      isDisabled={busy || c.ambiguous}
                      onPress={() => pick(c)}
                    >
                      <Usb size={17} className="shrink-0" aria-hidden />
                      <span className="min-w-0 flex-1">
                        <span className="block truncate font-medium">{c.name || t("未命名设备")}</span>
                        <span className="block text-xs leading-5 text-muted">
                          {c.ambiguous
                            ? t("接口重复，请断开相同设备再试。")
                            : channels.some((other) => other !== c && other.name === c.name) ||
                                !c.name ||
                                c.name === "USB HID"
                              ? modelId(c)
                              : t("自动识别电量")}
                        </span>
                      </span>
                      {selected ? (
                        <Check size={16} className="text-accent" />
                      ) : (
                        <ChevronRight size={15} className="text-muted" />
                      )}
                    </Button>
                  )
                })}
              </div>
            ) : (
              <div className="flex items-start gap-3 rounded-xl bg-surface-secondary px-4 py-3.5">
                {busy ? (
                  <Spinner size="sm" />
                ) : (
                  <Usb size={19} aria-hidden className="mt-0.5 shrink-0 text-muted" />
                )}
                <div>
                  <div className="text-sm font-medium">
                    {busy ? t("正在查找设备…") : locked ? t("从示例开始") : t("暂未找到可用接口")}
                  </div>
                  {!busy && (
                    <p className={"mt-1 " + caption}>
                      {locked
                        ? t("试试模拟报告，了解一个设备如何上报电量。")
                        : t("检查 USB 连接后重新查找。部分外设只支持蓝牙，或需要厂商专用软件。")}
                    </p>
                  )}
                </div>
              </div>
            )}
            {
              <>
                <div className="flex flex-wrap items-center gap-2">
                  <FlaskConical size={16} aria-hidden className="text-muted" />
                  <span className="mr-auto text-sm font-medium">{t("试用示例")}</span>
                  {onBuild && (
                    <Button size="sm" variant="secondary" isDisabled={busy} onPress={onBuild}>
                      <Plus size={15} />
                      {buildTitle()}
                    </Button>
                  )}
                  {presets}
                  <Button size="sm" variant="secondary" isDisabled={busy} onPress={() => {
                    load(lark, "", true)
                    setPacket(templates.microphones.packet)
                  }}>
                    {local("LARK A2 · 厂商查询", "LARK A2 · 廠商查詢", "LARK A2 · Vendor query")}
                  </Button>
                  <Button size="sm" variant="secondary" isDisabled={busy} onPress={() => {
                    load(combinedSample as Profile, "", true)
                    setPacket("02 A1 4B 21\n03 B1 03 02")
                  }}>
                    {local("键鼠 · 跨报告", "鍵鼠 · 跨報告", "Keyboard + mouse · Multiple reports")}
                  </Button>
                  {types.map((mode) => (
                    <Button
                      size="sm"
                      variant="secondary"
                      key={mode}
                      isDisabled={busy}
                      onPress={() => load(example(mode), "", true)}
                    >
                      {mode === "input" ? t("手柄 · Input") : t("接收器 · Feature")}
                    </Button>
                  ))}
                </div>
              </>
            }
          </>
        )}
        {step > 0 && report && deviceInfo}
        {step === 1 && (
          <>
            {simulated ? (
              <div className="flex flex-wrap items-center gap-3 rounded-xl bg-surface-secondary p-3 text-sm">
                <FlaskConical size={17} aria-hidden />
                <span className="min-w-40 flex-1">{t("示例仅用于模拟解析，不会访问 USB 或保存配置。")}</span>
                <Button variant="outline" size="sm" onPress={() => load()}>
                  {t("返回设备列表")}
                </Button>
              </div>
            ) : (
              <>
                {!multi && (
                  <div role="group" aria-label={t("识别方式")} className="flex flex-wrap gap-2">
                    <Button
                      size="sm"
                      isDisabled={busy || locked || !!current?.enabled || sends}
                      aria-pressed={!protocol}
                      variant={protocol ? "ghost" : "secondary"}
                      onPress={() => {
                        if (!protocol) return
                        setProtocol(false)
                        setSingle(false)
                        reset()
                        setSamples([])
                        setReference("")
                      }}
                    >
                      {t("比对读数")}
                    </Button>
                    <Button
                      size="sm"
                      isDisabled={busy}
                      aria-pressed={protocol}
                      variant={protocol ? "secondary" : "ghost"}
                      onPress={() => {
                        setProtocol(true)
                        reset()
                      }}
                    >
                      {t("高级设置")}
                    </Button>
                    <Button
                      size="sm"
                      variant="secondary"
                      isDisabled={busy}
                      onPress={() => editBatteries()}
                    >
                      <Plus size={15} />
                      {buildTitle()}
                    </Button>
                  </div>
                )}
                {multi && report ? (
                  <>
                    {sampleId && !locked && (
                      <div className="flex items-start gap-2 rounded-xl bg-surface-secondary p-3 text-sm">
                        <FlaskConical size={17} className="shrink-0 mt-0.5" />
                        <span>
                          {local(
                            "当前使用示例标识，可保存为停用配置。实机测试前，请切换到自己的接收器并核对各部件位置。",
                            "目前使用範例識別碼，可儲存為停用設定。實機測試前，請切換至自己的接收器並確認各部件位置。",
                            "These are sample IDs. You can save a paused profile. Before testing, select your receiver and check each part’s byte position.",
                          )}
                        </span>
                      </div>
                    )}
                    <details className="text-sm">
                      <summary className="cursor-pointer text-muted">
                        {local("接收器与报告", "接收器與報告", "Receiver and report")} · {modelId(report)}
                      </summary>
                      <div className="mt-3 flex flex-col gap-3">
                        <SelectField
                          label={t("电量报告")}
                          value={keyOf(report)}
                          options={[
                            ...(!availableReports.some((o) => keyOf(o.report) === keyOf(report))
                              ? [[keyOf(report), keyOf(report)] as [string, string]]
                              : []),
                            ...availableReports.map(
                              (o) => [keyOf(o.report), o.label + " · " + keyOf(o.report)] as [string, string],
                            ),
                          ]}
                          hint={
                            sends || draft.plan.reports.length
                              ? local(
                                  "此配置绑定到指定接口。请先移除查询和附加报告，再更换接收器。",
                                  "此設定已綁定指定介面。請先移除查詢和附加報告，再更換接收器。",
                                  "This profile is bound to one interface. Remove queries and extra reports before switching receivers.",
                                )
                              : sampleId ? local(
                                  "切换至较短的报告时只保留部件名称。请按实机协议填写位置和状态位。",
                                  "切換至較短的報告時只保留部件名稱。請依實機協定填寫位置及狀態位。",
                                  "For a shorter report, only the part names carry over. Check the byte positions and flags against the device protocol.",
                                )
                              : local(
                                  "更换报告会保留部件设置，请根据实际协议调整。",
                                  "變更報告會保留部件設定，請依實際協定調整。",
                                  "Switching reports keeps your fields. Adjust them to match your hardware.",
                                )
                          }
                          change={(key) => {
                            const entry = availableReports.find((o) => keyOf(o.report) === key)
                            if (!entry || key === keyOf(report)) return
                            setReport(entry.report)
                            const short = entry.report.length < report.length && !!sampleId
                            change({
                              ...(sampleId ? { name: entry.label.slice(0, 64) } : {}),
                              ...(key === keyOf(lark.source)
                                ? { interval: String(lark.intervalSec), connection: lark.source.connection }
                                : {}),
                              ...(short
                                ? {
                                    prefix: "",
                                    batteries: multi.map(({ name, role }, i) => ({
                                      name,
                                      role,
                                      offset: i + 1 < entry.report.length ? String(i + 1) : "",
                                      mask: "FF",
                                      min: "0",
                                      max: "100",
                                    })),
                                  }
                                : {}),
                            })
                            if (short)
                              setNote(
                                local(
                                  "所选报告较短，已按部件顺序重排示例位置并清除示例状态位，请根据实际协议核对。",
                                  "所選報告較短，已按部件順序重排範例位置並清除範例狀態位，請依實際協定核對。",
                                  "The shorter report uses sequential sample positions with flags cleared. Check the actual layout before testing.",
                                ),
                              )
                            setPacket("")
                          }}
                          disabled={busy || !availableReports.length || sends || !!draft.plan.reports.length}
                        />
                        <Button
                          className="self-start"
                          size="sm"
                          variant="outline"
                          isDisabled={busy || locked}
                          onPress={() =>
                            void run(async () => setCandidates(await api<Candidate[]>("candidates")))
                          }
                        >
                          <RefreshCw size={14} />
                          {t("查找设备")}
                        </Button>
                      </div>
                    </details>
                  </>
                ) : (
                  report && (
                    <details key={String(protocol)} open={protocol || single || tooMany} className="text-sm">
                      <summary className="cursor-pointer text-muted">{t("指定报告（可选）")}</summary>
                      <div className="mt-3 space-y-2">
                        <SelectField
                          label={t("电量报告")}
                          value={keyOf(report)}
                          options={options.map((r) => [keyOf(r), keyOf(r)])}
                          hint={t(
                            "Input 读取当前输入快照，Feature 读取功能报告。ID 区分报告，B 表示字节数。请按设备文档选择。",
                          )}
                          disabled={busy || sends || (options.length < 2 && !!chosen)}
                          change={(v) => {
                            const option = options.find((r) => keyOf(r) === v)
                            if (option && option !== chosen) {
                              reset()
                              setReport(option)
                              setReference("")
                              setSamples([])
                              setSingle(true)
                              setDirty(true)
                              setDraft({
                                ...fields(),
                                name: draft.name,
                                kind: draft.kind,
                                interval: draft.interval,
                              })
                              setPacket("")
                            }
                          }}
                        />
                        {!protocol && (
                          <Button
                            size="sm"
                            variant="outline"
                            isDisabled={busy}
                            onPress={() => {
                              setSamples([])
                              setSingle(!single)
                              reset()
                            }}
                          >
                            {single ? t("恢复自动比对") : t("只比对所选报告")}
                          </Button>
                        )}
                      </div>
                    </details>
                  )
                )}
              </>
            )}
            {protocol && report && (
              <ReportPlan
                report={report}
                plan={draft.plan}
                prefix={draft.prefix}
                change={(plan, prefix) => change({ plan, prefix })}
                parts={multi}
                available={options}
                channel={channel}
                busy={busy}
              />
            )}
            {!multi && (
              <div className="flex min-w-0 flex-wrap items-end gap-3">
                <div className="min-w-40 flex-1">
                  <ScaleSelect
                    disabled={busy}
                    change={(scale) => {
                      if (scale !== "percent") editBatteries(scale)
                    }}
                  />
                </div>
                <p className={"min-w-48 flex-[2] " + caption}>
                  {local(
                    "单块电池也可设置格数、状态码或估算值。要为在线、充电和休眠使用同一个状态字节，请打开电池设置。",
                    "單顆電池也可設定格數、狀態碼或估算值。若在線、充電和休眠共用同一個狀態位元組，請開啟電池設定。",
                    "A single battery can use bars, codes or an estimate. Open battery settings to configure a shared byte for online, charging and sleep.",
                  )}
                </p>
                <Button size="sm" variant="secondary" isDisabled={busy} onPress={() => editBatteries("percent")}>
                  {local("电池设置", "電池設定", "Battery settings")}
                </Button>
              </div>
            )}
            {tooMany && !protocol ? (
              <p className={caption}>{t("报告超过 12 份，请按设备说明指定一份报告，或导入配置。")}</p>
            ) : !protocol ? (
              <div className="space-y-4">
                <p className="text-sm leading-6">
                  {samples.length === 1 && samples[0].matches.length
                    ? t("等电量变化后，输入新的百分比，再比对一次。")
                    : t("输入设备屏幕或厂商软件显示的电量。需要比对两次，第二次请等电量变化后再操作。")}
                </p>
                {samples.length > 0 && (
                  <div className="flex flex-wrap items-center gap-3 text-sm">
                    {samples.map((sample) => (
                      <Chip
                        key={sample.percent}
                        size="sm"
                        color={sample.matches.length ? "accent" : "default"}
                      >
                        {sample.percent}% · {sample.matches.length} {t("处匹配")}
                      </Chip>
                    ))}
                    <Button
                      size="sm"
                      variant="ghost"
                      isDisabled={busy}
                      onPress={() => {
                        setSamples([])
                        setReference("")
                        reset()
                      }}
                    >
                      <RefreshCw size={14} />
                      {t("重新比对")}
                    </Button>
                  </div>
                )}
                {samples.length < 2 && samples[0]?.matches.length !== 0 && (
                  <p className={caption}>{referenceHint()}</p>
                )}
                {samples.length < 2 && samples[0]?.matches.length !== 0 && (
                  <div className="flex flex-wrap items-end gap-3">
                    <TextField
                      className="min-w-40 flex-1"
                      value={reference}
                      onChange={(v) => {
                        setReference(v)
                        setError("")
                      }}
                      isDisabled={busy}
                    >
                      <Label>{t("当前电量 (%)")}</Label>
                      <Input
                        className="border border-separator shadow-none"
                        inputMode="numeric"
                        maxLength={3}
                        placeholder="1 – 100"
                      />
                    </TextField>
                    <Button variant="primary" isDisabled={!canSample} onPress={() => ask("sample")}>
                      <ScanLine size={15} />
                      {t("读取并比对")}
                    </Button>
                  </div>
                )}
                {samples.length === 2 && matches.length === 1 ? (
                  <p className="rounded-xl bg-success-soft p-3 text-sm text-success-soft-foreground">
                    {t("已找到匹配的电量数据。请保存并测试，核对实际电量。")}
                  </p>
                ) : (
                  <p className={caption}>
                    {samples[0]?.matches.length === 0 || samples.length === 2
                      ? t("没有找到唯一结果。请核对电量再试，或导入同型号配置。")
                      : t("两次电量必须不同，均为 1 至 100 的整数。只适用于直接上报百分比的设备。")}
                  </p>
                )}
              </div>
            ) : multi && report ? (
              <MultiEditor
                key={keyOf(report)}
                parts={multi}
                kind={draft.kind}
                setKind={(kind) => change({ kind })}
                change={(batteries) => change({ batteries })}
                prefix={draft.prefix}
                setPrefix={(prefix) => change({ prefix })}
                length={report.length}
                reports={replyLabels(report, draft.plan)}
                hasQuery={!!draft.plan.query}
                packet={packet}
                setPacket={(value) => {
                  reset()
                  setPacket(value)
                }}
                reading={preview}
                problem={problem}
                busy={busy}
              />
            ) : (
              <>
                <div className="flex flex-wrap items-end gap-3">
                  <TextField
                    className="min-w-48 flex-1"
                    isDisabled={busy}
                    value={packet}
                    onChange={(v) => {
                      setPacket(v)
                      setPreview(undefined)
                      setError("")
                    }}
                  >
                    <Label>{t("模拟报告（可选）")}</Label>
                    <Input
                      className="w-full min-w-0 border border-separator font-mono shadow-none"
                      maxLength={1024}
                      placeholder="01 AA 4B 01"
                      spellCheck={false}
                    />
                  </TextField>
                  <Button
                    isDisabled={busy || !packet.trim()}
                    variant="secondary"
                    onPress={() => void run(simulate)}
                  >
                    <Play size={15} />
                    {t("模拟解析")}
                  </Button>
                </div>
                <p className={caption}>
                  {t("填入包含报告 ID 的十六进制字节，检查下方规则能否得到预期电量。此操作不会读取设备。")}
                </p>
                {preview && <Result r={preview} simulated charging={draft.charging} />}
                <div className="grid grid-cols-2 gap-4 border-t border-separator pt-4 @3xl:grid-cols-4">
                  {field("offset", t("电量位置"), t("从 1 开始数，第 0 字节是报告 ID。"), "1", 3)}
                  {field("mask", t("电量掩码"), t("十六进制。FF 读取整个字节。"), "FF")}
                  {field("min", t("最小值"), t("对应 0% 的原始数值。"), "0", 3)}
                  {field("max", t("最大值"), t("对应 100% 的原始数值。"), "100", 3)}
                </div>
                {!draft.plan.query && field(
                  "prefix",
                  t("固定前缀（可选）"),
                  t("报告 ID 后始终相同的十六进制字节，用于排除其他消息。"),
                  "AA 0F",
                  48,
                )}
                <Toggle
                  label={t("解析充电状态")}
                  hint={t("仅当报告中有单独的充电标志时开启。")}
                  value={draft.charging}
                  disabled={busy}
                  change={(charging) => change({ charging })}
                />
                {draft.charging && (
                  <>
                    <div className={columns}>
                      {field("flag", t("充电位置"), t("充电标志所在字节，从 1 开始数。"), "2", 3)}
                      {field("bit", t("充电掩码"), t("十六进制。01 取最低位，80 取最高位。"), "01")}
                    </div>
                    <Toggle
                      label={t("反转充电标志")}
                      hint={t("当 0 代表正在充电时开启。")}
                      value={draft.inverted}
                      disabled={busy}
                      change={(inverted) => change({ inverted })}
                    />
                  </>
                )}
              </>
            )}
          </>
        )}

        {step === 2 && report && (
          <>
            <div className={columns}>
              {field("name", t("设备名称"), t("显示在设备总览和托盘列表中。"), t("例如 会议耳机"), 64)}
              <SelectField
                value={draft.kind}
                label={t("设备类型")}
                hint={t("只影响分类和图标。")}
                options={modes}
                disabled={busy}
                change={(kind) => change({ kind })}
              />
            </div>
            <div className={columns}>
              {field(
                "interval",
                t("读取间隔（秒）"),
                larkReceiver
                  ? local("LARK A2 每 3 秒查询一次。", "LARK A2 每 3 秒查詢一次。", "LARK A2 polls every 3 seconds.")
                  : t("范围为 3 至 3600 秒。间隔越长，唤醒设备的次数越少。"),
                "60",
              )}
              <div className="rounded-xl bg-surface-secondary px-4 py-3">
                <h3 className="flex items-center gap-2 text-sm font-medium">
                  <ShieldCheck size={16} />
                  {sends ? queryTitle() : t("只读监测")}
                  {!!draft.plan.reports.length && " · " + (draft.plan.reports.length + 1) + " " + local("份报告", "份報告", "reports")}
                </h3>

                <p className={caption}>{sends ? queryHint() : t("测试读数与实际电量一致后，再启用自动读取。")}</p>
              </div>
            </div>
            <div className={columns}>
              <SelectField
                value={larkReceiver ? "2.4g" : draft.connection ?? "usb"}
                label={local("连接方式", "連線方式", "Connection")}
                options={[
                  ["usb", "USB HID"],
                  ["2.4g", t("2.4 GHz 接收器")],
                ]}
                disabled={busy || !!larkReceiver}
                hint={local(
                  "仅影响连接方式显示，读取始终通过所选 USB 接口。",
                  "僅影響連線方式顯示，讀取一律透過所選 USB 介面。",
                  "Changes the connection label. Readings still use the selected USB interface.",
                )}
                change={(key) => change({ connection: key === "2.4g" ? key : "usb" })}
              />
              {multi && (
                <div className="min-w-0 space-y-2 self-center">
                  <strong className="text-sm">
                    {multi.length === 1 ? scaleNames()[multi[0].scale ?? "percent"] : multiTitle() + " · " + multi.length}
                  </strong>
                  <div className="text-sm break-words">{multi.map((c) => partName(c.name)).join(" · ")}</div>
                  {sampleId && !locked && (
                    <p>
                      {local(
                        "示例标识，仅支持停用保存。",
                        "範例識別碼，僅支援停用儲存。",
                        "Sample IDs. This profile stays paused.",
                      )}
                    </p>
                  )}
                </div>
              )}
            </div>
            {!sampleId && !active && !locked && (
              <div className="flex flex-wrap items-center gap-2">
                <p className="mr-auto">
                  {local(
                    "未找到对应接收器。可以先保存，连接后重新查找。",
                    "找不到對應接收器。可先儲存，連接後重新尋找。",
                    "Receiver not found. Save now or connect it and rescan.",
                  )}
                </p>
                <Button
                  size="sm"
                  variant="outline"
                  isDisabled={busy}
                  onPress={() => void run(async () => setCandidates(await api<Candidate[]>("candidates")))}
                >
                  <RefreshCw size={14} />
                  {t("查找设备")}
                </Button>
              </div>
            )}
            {verified && <Result r={verified} simulated={false} charging={draft.charging} />}
            {current && (
              <div className="flex flex-wrap items-center gap-2">
                <Chip size="sm" color={current.enabled ? "success" : "default"}>
                  {current.enabled ? t("已启用") : t("已停用")}
                </Chip>
                {current.enabled && (
                  <Button variant="tertiary" isDisabled={busy} size="sm" onPress={() => ask("pause")}>
                    <Pause size={14} />
                    {t("暂停监测")}
                  </Button>
                )}
                <Button
                  className="ml-auto text-danger"
                  size="sm"
                  variant="ghost"
                  isDisabled={busy}
                  onPress={() => ask("remove")}
                >
                  <Trash2 size={14} />
                  {t("删除配置")}
                </Button>
              </div>
            )}
          </>
        )}
        {active && !chosen && (
          <p role="alert" className="text-sm text-danger">
            {t("此接口不支持该报告，请返回第一步重新选择。")}
          </p>
        )}
        {active?.ambiguous && (
          <p role="alert" className="text-sm text-danger">
            {t("接口重复，请断开相同设备再试。")}
          </p>
        )}
        {!importing && errorLine}
        {note && (
          <p role="status" className="flex items-center gap-2 text-sm text-muted">
            <Info size={15} />
            {note}
          </p>
        )}
        {report && !simulated && step > 0 && (
          <div className="flex flex-wrap items-center gap-2 border-t border-separator pt-4">
            {step > 0 && (
              <Button
                variant="ghost"
                isDisabled={busy}
                onPress={() => {
                  reset()
                  if (step === 1) load()
                  else setStep(1)
                }}
              >
                <ArrowLeft size={15} />
                {t("上一步")}
              </Button>
            )}
            <div className="ml-auto flex flex-wrap items-center gap-2">
              {busy && <Spinner size="sm" />}
              {step === 2 && desktop && (
                <Button
                  variant="ghost"
                  size="sm"
                  isDisabled={busy}
                  onPress={() =>
                    void run(async () => {
                      const checked = await api<Profile>("validate", { profile: profile() })
                      await copy(JSON.stringify(checked))
                      setNote(t("已复制设备配置，可在另一台电脑上导入。"))
                    })
                  }
                >
                  <Copy size={15} />
                  {t("复制配置")}
                </Button>
              )}
              {step === 1 && !allowed ? null : step < 2 ? (
                <Button
                  isDisabled={busy || !chosen || active?.ambiguous || (step === 1 && !allowed)}
                  onPress={next}
                >
                  {t("下一步")}
                  <ArrowRight size={15} />
                </Button>
              ) : (
                <>
                  {dirty && (
                    <Button
                      variant="outline"
                      isDisabled={busy || locked || active?.ambiguous}
                      onPress={() => (current?.enabled ? ask("save") : void run(() => apply("save")))}
                    >
                      {t("仅保存")}
                    </Button>
                  )}
                  {(!current?.enabled || dirty) && !sampleId && (
                    <Button
                      isDisabled={busy || locked || active?.ambiguous || !chosen || !active}
                      variant={verified ? "secondary" : "primary"}
                      onPress={() => ask("test")}
                    >
                      <ScanLine size={15} />
                      {sends ? local("核对查询并试读", "核對查詢並試讀", "Review and test") : dirty ? t("保存并测试") : t("读取一次")}
                    </Button>
                  )}
                  {verified && !dirty && !current?.enabled && (
                    <Button isDisabled={busy || locked} onPress={() => ask("enable")}>
                      <Check size={15} />
                      {t("启用监测")}
                    </Button>
                  )}
                </>
              )}
            </div>
          </div>
        )}
      </Card>
      <Modal.Backdrop
        isOpen={importing}
        onOpenChange={(v) => {
          if (!busy) {
            setImporting(v)
            setError("")
          }
        }}
      >
        <Modal.Container>
          <Modal.Dialog className="sm:max-w-[500px]">
            <Modal.Header>
              <Modal.Heading>{t("导入配置")}</Modal.Heading>
            </Modal.Header>
            <Modal.Body className="gap-3">
              <p className={caption}>
                {t("选择或粘贴可信的 JSON 配置。导入后先核对，保存前不会自动读取设备。")}
              </p>
              <input
                ref={file}
                type="file"
                accept=".json,application/json"
                hidden
                onChange={(e) => {
                  const f = e.target.files?.[0]
                  e.target.value = ""
                  if (f)
                    void run(async () => {
                      setRaw("")
                      if (f.size > 65536) throw Error(t("文件不能超过 64 KiB。"))
                      setRaw((await f.text()).trim())
                    })
                }}
              />
              <Button
                className="self-start"
                size="sm"
                variant="secondary"
                isDisabled={busy}
                onPress={() => file.current?.click()}
              >
                <Upload size={15} />
                {t("选择文件")}
              </Button>
              <TextField
                value={raw}
                isDisabled={busy}
                onChange={(v) => {
                  setError("")
                  setRaw(v)
                }}
              >
                <Label>{t("配置内容")}</Label>
                <TextArea
                  className="font-mono text-xs shadow-none"
                  rows={7}
                  maxLength={65536}
                  spellCheck={false}
                />
                <Description className={caption}>
                  {local(
                    "支持 HID Input 与 Feature 回包、厂商查询和多份报告，最大 64 KiB。",
                    "支援 HID Input 與 Feature 回覆、廠商查詢與多份報告，最大 64 KiB。",
                    "HID Input and Feature replies, vendor queries and multiple reports. Up to 64 KiB.",
                  )}
                </Description>
              </TextField>
              {importing && errorLine}
              {!desktop && <p className={caption}>{t("请在桌面应用中验证并导入。")}</p>}
            </Modal.Body>
            <Modal.Footer>
              <Button
                variant="tertiary"
                isDisabled={busy}
                onPress={() => {
                  setError("")
                  setImporting(false)
                }}
              >
                {t("取消")}
              </Button>
              <Button
                isDisabled={busy || !desktop || !raw.trim()}
                onPress={() =>
                  void run(async () => {
                    const next = await api<Profile>("validate", { json: raw })
                    if (!types.includes(next.source.type))
                      throw Error(t("回包需使用 HID Input 或 Feature，配置最大 64 KiB。"))
                    load(next)
                    setImporting(false)
                    setRaw("")
                    setNote(t("已导入，请核对设备型号并测试。"))
                  })
                }
              >
                {t("验证并导入")}
              </Button>
            </Modal.Footer>
          </Modal.Dialog>
        </Modal.Container>
      </Modal.Backdrop>
      {review && (
        <ConfirmTaskQuery
          profile={review.profile}
          enable={review.op === "enable"}
          busy={busy}
          cancel={() => setReview(undefined)}
          save={dirty}
          proceed={() => {
            setReview(undefined)
            void run(() => apply(review.op, review.profile))
          }}
        />
      )}
      <AlertDialog.Backdrop
        isOpen={!!confirm}
        onOpenChange={(v) => {
          if (!v) setConfirm(undefined)
        }}
      >
        <AlertDialog.Container>
          <AlertDialog.Dialog>
            <AlertDialog.Header>
              <AlertDialog.Icon status={confirm === "remove" ? "danger" : "accent"} />
              <AlertDialog.Heading>{confirm && titles[confirm]}</AlertDialog.Heading>
            </AlertDialog.Header>
            <AlertDialog.Body className="gap-3">
              {deviceInfo}
              <p>{confirm && help[confirm]}</p>
              {confirm === "sample" && (
                <strong>
                  {t("当前电量 (%)")} · {reference}%
                </strong>
              )}
              {confirm === "test" && current?.enabled && <p>{help.save}</p>}
              {confirm === "enable" && verified && (
                <Result r={verified} simulated={false} charging={draft.charging} />
              )}
            </AlertDialog.Body>
            <AlertDialog.Footer>
              <Button variant="tertiary" autoFocus onPress={() => setConfirm(undefined)}>
                {t("取消")}
              </Button>
              <Button
                variant={confirm === "remove" ? "danger" : "primary"}
                onPress={() => {
                  if (!confirm) return
                  const op = confirm
                  setConfirm(undefined)
                  void run(() => apply(op))
                }}
              >
                {confirm && verbs[confirm]}
              </Button>
            </AlertDialog.Footer>
          </AlertDialog.Dialog>
        </AlertDialog.Container>
      </AlertDialog.Backdrop>
    </section>
  )
}
