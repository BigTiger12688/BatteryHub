import earbuds from "../../docs/custom-device.earbuds.json"
import microphones from "../../docs/custom-device.dual-mic.json"
import { localeCode, t } from "./i18n"
import type { Device } from "./model"
import { earsTitle, micsTitle } from "./ProfileLab"
import { partName, type PartRole } from "./PartsPicker"
export { partName }

export type Reading = Pick<Device, "percent" | "charging" | "batteries"> & { level?: string }
export type Scale = "percent" | "bars" | "state" | "estimate"
// The numbers are only for comparison in the browser simulator. Always render
// the status label, never these relative values as a device percentage.
const stateRanks = {
  empty: 0,
  critical: 5,
  low: 15,
  normal: 50,
  medium: 50,
  high: 80,
  full: 100,
  unknown: -1,
  offline: -1,
}
export type Status = keyof typeof stateRanks
export const statusKeys = Object.keys(stateRanks) as Status[]
export const statusLimit = 32
export const statusName = (key: Status | DeviceStatus) => key[0].toUpperCase() + key.slice(1)
export const deviceStatuses = ["normal", "offline", "sleeping", "charging", "full", "unknown", "error"] as const
export type DeviceStatus = (typeof deviceStatuses)[number]
export type Mode = "feature" | "input"
export type Endpoint = { vid: number; pid: number; usagePage: number; usage: number }
export type Report = Endpoint & { libraryRule?: string; type: Mode; reportId: number; length: number }
export type Sequence = { offset: number; echo: number; checksum?: {type: "sum8" | "negSum8" | "xor8"; start: number; offset: number} }
export type Query = { type: "output" | "feature"; bytes: number[]; timeoutMs?: number; sequence?: Sequence
  sessionPolls?: number
  branch?: { report: number; offset: number; mask: number; equals: number; otherwise: number[] }
  stream?: { index?: number; length: number; payload: number; minLength: number; base?: number; count?: number; last?: number; lastMask?: number }
  initialize?: boolean; join?: boolean; checksum?: Sequence["checksum"]
  parameters?: { report: number; from: number; offset: number; echo?: number }[]
}
export type Reply = Pick<Report, "type" | "reportId" | "length"> & { prefix: number[]; prefixMask?: number[]; query?: Query }
type Flag<T> = { report?: number; offset: T; mask: T; inverted?: boolean }
type Encoding = "u8" | "u16le" | "u16be"
import type {Calibration,Telemetry,Signal} from "./Calibration"
type Level<T> = Telemetry & { offset: T; mask: T; min: T; max: T; charge?: Flag<T> }
type Part<T> = Level<T> & {
  report?: number
  name: string
  role?: PartRole
  encoding?: Encoding
  inverted?: boolean
  scale?: Scale
  states?: { raw: T; label: Status }[]
  status?: { report?: number; offset: T; mask: T; states: { raw: T; label: DeviceStatus }[] }
  online?: Flag<T>
  full?: Flag<T>
  mute?: Flag<T>
}
export type PartDraft = Part<string> & { suspendedStatus?: Part<string>["status"] }
type Source = Report & Reply & { reports?: Reply[]; connection?: "usb" | "2.4g" }
export type MultiLayout = Source & { batteries: Part<number>[] }
export type Layout = Source & Level<number> & { full?:Signal; batteries?: undefined }
export type Interaction = "normal" | "gentle" | "passive"
export type PowerPolicy = {
  mode: "adaptive" | "fixed" | "normal"
  idleIntervalSec: number
  interaction?: Interaction
  maxDeferralMs?: number
  backoffSec?: number
}
export type Profile = { powerPolicy?: PowerPolicy; calibration?:Calibration; name: string; kind: string; icon?: string; intervalSec: number; source: Layout | MultiLayout }

// Only bundled fixtures enter here. All external files use the Rust import validator.
export function exampleProfile(data: unknown): Profile {
  return JSON.parse(JSON.stringify(data), (key, value) => {
    if (typeof value !== "string") return value
    if (["vid", "pid", "usagePage", "usage", "reportId", "mask", "lastMask", "equals"].includes(key))
      return parseInt(value, 16)
    if (["prefix", "prefixMask", "bytes", "otherwise"].includes(key))
      return value ? value.split(" ").map(b => parseInt(b, 16)) : []
    return value
  })
}

export const templates = {
  earbuds: {
    profile: exampleProfile(earbuds),
    packet: "01 AA 54 26 47 07 02 00",
  },
  microphones: {
    profile: exampleProfile(microphones),
    packet: "55 BB DD 10 80 00 10 01 00 60 00 00 00 02 01 00 01 00 00 00 00 04 00" + " 00".repeat(41),
  },
}
export type Template = keyof typeof templates
export const templateKeys: Template[] = ["earbuds", "microphones"]
export const flagKeys = ["online", "charge", "full", "mute"] as const
export function templateOf(r: Report) {
  return templateKeys.find((k) => {
    const s = templates[k].profile.source
    return r.vid === s.vid && r.pid === s.pid && r.usagePage === s.usagePage && r.usage === s.usage &&
      r.type === s.type && r.reportId === s.reportId && r.length === s.length
  })
}

export function local(cn: string, tw: string, en: string) {
  const lang = document.documentElement.lang || localeCode()
  return lang === "zh-CN" ? cn : lang === "zh-TW" ? tw : en
}
export function title(k: Template) {
  return k === "earbuds" ? earsTitle() : micsTitle()
}
export const multiTitle = () => local("多部件", "多部件", "Multiple batteries")
export const rawLabel = () => local("原始值", "原始值", "Raw value")
export const statusByte = () => local("状态字节", "狀態位元組", "Status byte")
export const scaleNames = (): Record<Scale, string> => ({
  percent: local("百分比", "百分比", "Percentage"),
  bars: local("电量格数", "電量格數", "Battery bars"),
  state: local("状态码", "狀態碼", "Status codes"),
  estimate: local("估算百分比", "估算百分比", "Estimated percentage"),
})

export function setScale(part: PartDraft, scale: Scale): PartDraft {
  if (scale === (part.scale ?? "percent")) return part
  const next = { ...part, scale }
  if (scale === "bars" && part.min === "0" && part.max === "100") next.max = "4"
  if (scale === "state") {
    next.inverted = false
    // A single status bit can only contain 0 and 1. Prefer a pair inside
    // the existing range so switching formats keeps imported limits intact.
    const min = /^\d{1,5}$/.test(part.min) ? Number(part.min) : 0
    const start = min === 0 && Number(part.max) > 1 ? 1 : min
    next.states ??= [
      { raw: String(start), label: "low" },
      { raw: String(start + 1), label: "normal" },
    ]
  }
  return next
}

const hex = (n: number) => n.toString(16).toUpperCase().padStart(2, "0")
export function editParts(parts: Part<number>[]): PartDraft[] {
  return parts.map((p) => {
    const next: PartDraft = {
      voltage:p.voltage, low:p.low,
      name: p.name,
      role: p.role,
      report: p.report,
      offset: String(p.offset),
      mask: hex(p.mask),
      min: String(p.min),
      max: String(p.max),
      encoding: p.encoding,
      inverted: p.inverted,
      scale: p.scale,
      states: p.states?.map(({ raw, label }) => ({ raw: String(raw), label })),
      status: p.status && {
        report: p.status.report,
        offset: String(p.status.offset),
        mask: hex(p.status.mask),
        states: p.status.states.map(({ raw, label }) => ({ raw: String(raw), label })),
      },
    }
    for (const key of flagKeys) {
      const flag = p[key]
      if (flag) next[key] = { report: flag.report, offset: String(flag.offset), mask: hex(flag.mask), inverted: flag.inverted }
    }
    return next
  })
}

export function addPart(parts: PartDraft[], prefix: string, length: number): PartDraft {
  const used = new Set<number>()
  for (const p of parts) {
    if (!p.report) {
      used.add(Number(p.offset))
      if (p.encoding && p.encoding !== "u8") used.add(Number(p.offset) + 1)
    }
    if (p.status && !(p.status.report ?? p.report)) used.add(Number(p.status.offset))
    for (const key of flagKeys) {
      const flag = p[key]
      if (flag && !(flag.report ?? p.report) && (!p.status || key === "mute")) used.add(Number(flag.offset))
    }
  }
  let index = 1
  const label = local("部件", "部件", "Part") + " "
  while (parts.some((p) => p.name.trim().toLowerCase() === (label + index).toLowerCase())) index++
  let offset = 1 + Math.floor(prefix.replace(/\s/g, "").length / 2)
  while (used.has(offset)) offset++
  return {
    name: label + index,
    offset: offset < length ? String(offset) : "",
    mask: "FF",
    min: "0",
    max: "100",
  }
}

export function buildParts(parts: PartDraft[]): Part<number>[] {
  return parts.map((p, i) => {
    const label = partName(p.name.trim()) || "#" + (i + 1)
    function read(value: string, field: string, radix = 10) {
      if (!(radix === 16 ? /^(?:0x)?[a-f\d]{1,4}$/i : /^\d{1,5}$/).test(value.trim())) {
        throw Error([label, field, radix === 16 ? t("需要十六进制数") : t("需要十进制整数")].join(" · "))
      }
      return parseInt(value, radix)
    }
    const next: Part<number> = {
      voltage:p.voltage, low:p.low,
      name: p.name.trim(),
      role: p.role,
      report: p.report,
      offset: read(p.offset, t("电量位置")),
      mask: read(p.mask, t("电量掩码"), 16),
      min: read(p.min, t("最小值")),
      max: read(p.max, t("最大值")),
      encoding: p.encoding,
      inverted: p.inverted,
      ...(p.scale && p.scale !== "percent" ? { scale: p.scale } : {}),
      ...(p.scale === "state"
        ? { states: p.states?.map(({ raw, label }) => ({ raw: read(raw, rawLabel()), label })) }
        : {}),
      ...(p.status
        ? {
            status: {
              report: p.status.report,
              offset: read(p.status.offset, statusByte()),
              mask: read(p.status.mask, statusByte(), 16),
              states: p.status.states.map(({ raw, label }) => ({ raw: read(raw, rawLabel()), label })),
            },
          }
        : {}),
    }
    for (const key of flagKeys) {
      if (p.status && key !== "mute") continue
      const flag = p[key]
      if (flag)
        next[key] = {
          report: flag.report,
          offset: read(flag.offset, flagLabel(key)),
          mask: read(flag.mask, flagLabel(key), 16),
          inverted: flag.inverted,
        }
    }
    return next
  })
}

export function flagLabel(key: (typeof flagKeys)[number]) {
  return {
    online: local("在线", "在線", "Online"),
    charge: t("充电中"),
    full: t("已充满"),
    mute: t("已静音"),
  }[key]
}

// Fragment indices stay physical for parameters. Only the field reader
// addresses the concatenated payload in the first fragment.
function fragmentMap(reports: Reply[]) {
  return reports.map((r, i) => {
    if (!r.query?.join) return i
    return reports.findIndex(x => x.query?.type === r.query?.type &&
      x.query?.bytes.join(",") === r.query?.bytes.join(","))
  })
}

// Name the conflicting part in the editor. Rust independently validates the
// complete profile at every import, simulation, real read and save boundary.
export function checkParts(source: MultiLayout) {
  if (!source.batteries.length || source.batteries.length > 8) throw Error(t("部件数量应为 1 至 8 个"))
  const reports: Reply[] = [source, ...(source.reports ?? [])]
  if (reports.some((r) => r.prefix.length + (r.query?.initialize ? 0 : 1) >= r.length))
    throw Error(t("固定前缀最多 16 字节，不能覆盖电量字节"))
  const referenced = new Set<number>()
  const lengths = reports.map(r => r.query?.sessionPolls ? 0 : r.query?.stream?.minLength ?? r.length)
  fragmentMap(reports).forEach((dest, i) => {
    const q = reports[i].query
    if (q?.initialize) referenced.add(i)
    if (q?.branch) referenced.add(q.branch.report)
    q?.parameters?.forEach(p => referenced.add(p.report))
    if (dest !== i) {
      lengths[dest] += reports[i].length - reports[i].prefix.length - 1
      lengths[i] = 0
      referenced.add(i)
    }
  })
  const used = lengths.map((length) => Array.from({ length }, () => [] as { mask: number; field: string }[]))
  const names = new Set<string>()
  for (const p of source.batteries) {
    const name = p.name.trim().toLowerCase()
    const label = partName(p.name)
    if (!name || [...name].length > 24 || names.has(name))
      throw Error(t("部件名称需为 1 至 24 个字符，不能含控制字符或重复"))
    names.add(name)
    function claim(index: number, mask: number, type: string, report = p.report ?? 0) {
      const r = reports[report]
      if (!r) throw Error(label + " · " + local("请选择有效的报告", "請選擇有效的報告", "Select an available report"))
      referenced.add(report)
      const field = label + " · " + type + (reports.length > 1 ? " · #" + report : "")
      if (index >= lengths[report] || index < (r.query?.stream?.payload ?? r.prefix.length + 1))
        throw Error(
          field +
            " · " +
            local("可用位置", "可用位置", "Allowed positions") +
            " " +
            (r.prefix.length + 1) +
            "–" +
            (lengths[report] - 1),
        )
      const conflict = used[report][index].find((previous) => previous.mask & mask)
      if (conflict)
        throw Error(
          field +
            " · " +
            local("与此字段重叠", "與此欄位重疊", "Overlaps") +
            " " +
            conflict.field +
            " (" +
            index +
            ")",
        )
      used[report][index].push({ mask, field })
    }
    const wide = p.encoding && p.encoding !== "u8"
    const be = p.encoding === "u16be"
    const bits = p.mask / (p.mask & -p.mask)
    if (!p.mask || p.min >= p.max) throw Error(label + " · " + t("掩码不能为零，最小值须小于最大值"))
    if (p.mask > (wide ? 65535 : 255) || p.max > bits || bits & (bits + 1))
      throw Error(label + " · " + t("电量掩码需为连续位，且能表示整个量程"))
    if (p.scale === "bars" && p.max - p.min > 100)
      throw Error(label + " · " + local("格数须为 1 到 100。", "格數須為 1 到 100。", "Use 1 to 100 bars."))
    if (p.scale === "state") {
      if (!p.states?.length || p.states.length > statusLimit || p.inverted)
        throw Error(label + " · " + local(
          "状态码需要 1 到 32 条映射，不能反转量程。",
          "狀態碼需要 1 到 32 筆對應設定，不可反轉量程。",
          "Define 1 to 32 codes and turn off range inversion.",
        ))
      const seen = new Set<number>()
      for (const state of p.states) {
        if (state.raw < p.min || state.raw > p.max || seen.has(state.raw) || !statusKeys.includes(state.label))
          throw Error(label + " · " + local(
            "每个状态码都要在量程内，原始值不能重复。",
            "每個狀態碼都要在量程內，原始值不可重複。",
            "Use distinct raw codes within the specified range.",
          ))
        seen.add(state.raw)
      }
    }
    if(p.voltage){
      claim(p.voltage.offset,255,"mV",p.voltage.report)
      claim(p.voltage.offset+1,255,"mV",p.voltage.report)
    }
    if(p.low) claim(p.low.offset,p.low.mask,t("硬件低电信号"),p.low.report)
    if(!p.voltage || p.voltage.offset!==p.offset || (p.voltage.report??p.report??0)!==(p.report??0)) claim(p.offset, be ? p.mask >>> 8 : p.mask & 255, t("电量位置"))
    if (wide) claim(p.offset + 1, be ? p.mask & 255 : p.mask >>> 8, t("电量位置"))
    if (p.status) {
      const { offset, mask, states } = p.status
      const top = mask / (mask & -mask)
      if (p.online || p.charge || p.full)
        throw Error(label + " · " + local(
          "状态字节不能与独立的在线、充电或充满标志共用。",
          "狀態位元組不可與獨立的在線、充電或充滿旗標共用。",
          "A status byte replaces separate online, charging and full flags.",
        ))
      if (!mask || mask > 255 || top & (top + 1))
        throw Error(label + " · " + local(
          "状态字节掩码只能使用一个字节内的连续位。",
          "狀態位元組遮罩只能使用一個位元組內的連續位元。",
          "The status mask must select consecutive bits in one byte.",
        ))
      const seen = new Set(states.map((r) => r.raw))
      if (!states.length || states.length > statusLimit || seen.size !== states.length ||
          states.some((r) => r.raw < 0 || r.raw > top || !deviceStatuses.includes(r.label)))
        throw Error(label + " · " + local(
          "状态字节的原始值不能重复，且须在掩码允许的范围内。",
          "狀態位元組的原始值不可重複，且須在遮罩允許的範圍內。",
          "Use distinct status codes within the mask range.",
        ))
      claim(offset, mask, statusByte(), p.status.report)
    }
    for (const key of flagKeys) {
      const flag = p[key]
      if (!flag) continue
      if (!flag.mask || flag.mask > 255 || flag.mask & (flag.mask - 1))
        throw Error(label + " · " + flagLabel(key) + " · " + t("状态掩码只能包含一位"))
      claim(flag.offset, flag.mask, flagLabel(key), flag.report)
    }
  }
  const unused = reports.findIndex((_, i) => !referenced.has(i))
  if (unused !== -1) throw Error("#" + unused + " · " + local(
    "请把此报告分配给电量或状态字段，或移除它。",
    "請將此報告指定給電量或狀態欄位，或移除它。",
    "Assign this report to a level or status field, or remove it.",
  ))
}

export function replyPackets(source: Profile["source"], packet: string): string | string[] {
  if (!source.reports?.length) return packet
  const packets = packet.trim().split(/\r?\n/).map((s) => s.trim())
  if (packets.length !== source.reports.length + 1 || packets.some((s) => !s))
    throw Error(local("每行填写一份报告，按编号从 0 开始。", "每行填寫一份報告，依編號從 0 開始。", "Enter one report per line, starting at #0."))
  return packets
}

// Only used in the web preview without Tauri. Production previews and any
// operation that can change a stored profile always go through the Rust parser.
export function browserPreview(source: MultiLayout, packet: string): Reading {
  const packets = replyPackets(source, packet)
  const reports = [source, ...(source.reports ?? [])]
  const frames = (typeof packets === "string" ? [packets] : packets).map((value, index) => {
    const text = value.replace(/\s/g, "")
    const data = (text.match(/../g) ?? []).map((n) => parseInt(n, 16))
    const r = reports[index]
    if (
      !/^(?:[a-f\d]{2})+$/i.test(text) ||
      (r.query?.stream ? data.length < r.query.stream.minLength || data.length > 256 : data.length !== r.length) ||
      data[0] !== r.reportId ||
      !matchesPrefix(r, data)
    )
      throw Error("#" + index + " · " + t("报告长度、报告 ID 或固定前缀不匹配"))
    return data
  })
  for (const [i, r] of reports.entries()) {
    if (r.query?.parameters?.some(p => p.echo !== undefined && frames[p.report]?.[p.from] !== frames[i][p.echo]))
      throw Error("#" + i + " · " + t("报告长度、报告 ID 或固定前缀不匹配"))
  }
  fragmentMap(reports).forEach((dest, i) => {
    if (dest !== i) frames[dest].push(...frames[i].slice(1 + reports[i].prefix.length))
  })
  const batteries = source.batteries.map((p) => {
    const data = frames[p.report ?? 0]
    const wide = p.encoding && p.encoding !== "u8"
    const be = p.encoding === "u16be"
    const unit = p.mask & -p.mask
    const value = !wide
      ? data[p.offset]
      : be
        ? data[p.offset] * 256 + data[p.offset + 1]
        : data[p.offset + 1] * 256 + data[p.offset]
    const raw = (value & p.mask) / unit
    function read(flag: Flag<number> | undefined, fallback = false) {
      if (!flag) return fallback
      return Boolean((frames[flag.report ?? p.report ?? 0])[flag.offset] & flag.mask) !== !!flag.inverted
    }
    let status: DeviceStatus | undefined
    if (p.status) {
      const { offset, mask, states } = p.status
      const code = (frames[p.status.report ?? p.report ?? 0][offset] & mask) / (mask & -mask)
      status = states.find((s) => s.raw === code)?.label ?? "unknown"
    }
    const available = !status || status === "normal" || status === "charging" || status === "full"
    const label = available && p.scale === "state" ? p.states?.find((s) => s.raw === raw)?.label : undefined
    const online = status ? status !== "offline" && label !== "offline" : read(p.online, true) && label !== "offline"
    if (status && !online) status = "offline"
    let percent = -1
    let level: string | undefined
    if (online && available && raw >= p.min && raw <= p.max) {
      if (p.scale === "state") {
        if (label && stateRanks[label] >= 0) {
          percent = stateRanks[label]
          level = statusName(label)
        }
      } else {
        const amount = p.inverted ? p.max - raw : raw - p.min
        const range = p.max - p.min
        percent = Math.round((amount * 100) / range)
        if (p.scale === "bars") level = amount + "/" + range
        if (p.scale === "estimate") level = "~" + percent + "%"
      }
    }
    const charging = online && (status ? status === "charging" : read(p.charge))
    const full = status
      ? status === "full"
      : read(p.full, label === "full" && !charging)
    return {
      name: p.name,
      role: p.role,
      percent,
      level,
      status,
      online,
      charging,
      full: online && full,
      muted: online && read(p.mute),
    }
  })
  const lowest = batteries
    .filter((c) => c.online && c.percent >= 0)
    .sort((a, b) => a.percent - b.percent || Number(a.charging) - Number(b.charging))[0]
  return { batteries, percent: lowest?.percent ?? -1, level: lowest?.level, charging: lowest?.charging ?? false }
}

export const prefixHelp = () => local(
  "从报告 ID 后开始。用 ?? 跳过计数器，例如 A1 ?? 02。至少保留一个完整字节。",
  "從報告 ID 後開始。用 ?? 跳過計數器，例如 A1 ?? 02。至少保留一個完整位元組。",
  "Start after the report ID. Skip a counter with ?? as in A1 ?? 02. Keep one full byte.",
)

export function parsePrefix(text: string) {
  const digits = text.replace(/\s/g, "").toUpperCase()
  if (!/^(?:[0-9A-F?]{2}){0,16}$/.test(digits)) throw Error(prefixHelp())
  const pairs = digits.match(/../g) ?? []
  const prefix = pairs.map(s => parseInt(s.replaceAll("?", "0"), 16))
  if (!digits.includes("?")) return { prefix }
  const prefixMask = pairs.map(s => parseInt(s.replace(/[0-9A-F]/g, "F").replaceAll("?", "0"), 16))
  if (!prefixMask.includes(255)) throw Error(prefixHelp())
  return { prefix, prefixMask }
}

export function showPrefix(r: Pick<Reply, "prefix" | "prefixMask">) {
  return (r.prefix ?? []).map((b,i) => {
    const mask = r.prefixMask?.[i] ?? 255
    const digits = b.toString(16).toUpperCase().padStart(2,"0")
    return (mask & 240 ? digits[0] : "?") + (mask & 15 ? digits[1] : "?")
  }).join(" ")
}

export function matchesPrefix(r: Reply, data: number[]) {
  return data.length > r.prefix.length && r.prefix.every((v,i) => (data[i+1] & (r.prefixMask?.[i] ?? 255)) === v)
}
