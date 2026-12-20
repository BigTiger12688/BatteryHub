import earbuds from "../../docs/custom-device.earbuds.json"
import microphones from "../../docs/custom-device.dual-mic.json"
import { localeCode, t } from "./i18n"
import type { Device } from "./model"
import { earsTitle, micsTitle } from "./ProfileLab"
import { partName, type PartRole } from "./PartsPicker"
export { partName }

export type Reading = Pick<Device, "percent" | "charging" | "batteries">
export type Mode = "feature" | "input"
export type Endpoint = { vid: number; pid: number; usagePage: number; usage: number }
export type Report = Endpoint & { type: Mode; reportId: number; length: number }
type Flag<T> = { offset: T; mask: T; inverted?: boolean }
type Encoding = "u8" | "u16le" | "u16be"
type Level<T> = { offset: T; mask: T; min: T; max: T; charge?: Flag<T> }
type Part<T> = Level<T> & {
  name: string
  role?: PartRole
  encoding?: Encoding
  inverted?: boolean
  online?: Flag<T>
  full?: Flag<T>
  mute?: Flag<T>
}
export type PartDraft = Part<string>
type Source = Report & { prefix: number[]; connection?: "usb" | "2.4g" }
export type MultiLayout = Source & { batteries: Part<number>[] }
export type Layout = Source & Level<number> & { batteries?: undefined }
export type Profile = { name: string; kind: string; intervalSec: number; source: Layout | MultiLayout }

export const templates = {
  earbuds: {
    profile: earbuds as Profile,
    packet: "01 AA 54 26 47 07 02 00",
  },
  microphones: {
    profile: microphones as Profile,
    packet: "55 BB DD 10 80 00 10 01 00 60 00 00 00 02 01 00 01 00 00 00 00 04 00" + " 00".repeat(41),
  },
}
export type Template = keyof typeof templates
export const templateKeys: Template[] = ["earbuds", "microphones"]
export const flagKeys = ["online", "charge", "full", "mute"] as const
export function templateOf(r: Report) {
  return templateKeys.find((k) => {
    const s = templates[k].profile.source
    return r.vid === s.vid && r.pid === s.pid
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

const hex = (n: number) => n.toString(16).toUpperCase().padStart(2, "0")
export function editParts(parts: Part<number>[]): PartDraft[] {
  return parts.map((p) => {
    const next: PartDraft = {
      name: p.name,
      role: p.role,
      offset: String(p.offset),
      mask: hex(p.mask),
      min: String(p.min),
      max: String(p.max),
      encoding: p.encoding,
      inverted: p.inverted,
    }
    for (const key of flagKeys) {
      const flag = p[key]
      if (flag) next[key] = { offset: String(flag.offset), mask: hex(flag.mask), inverted: flag.inverted }
    }
    return next
  })
}

export function addPart(parts: PartDraft[], prefix: string, length: number): PartDraft {
  const used = new Set<number>()
  for (const p of parts) {
    used.add(Number(p.offset))
    if (p.encoding && p.encoding !== "u8") used.add(Number(p.offset) + 1)
    for (const key of flagKeys) if (p[key]) used.add(Number(p[key]?.offset))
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
      name: p.name.trim(),
      role: p.role,
      offset: read(p.offset, t("电量位置")),
      mask: read(p.mask, t("电量掩码"), 16),
      min: read(p.min, t("最小值")),
      max: read(p.max, t("最大值")),
      encoding: p.encoding,
      inverted: p.inverted,
    }
    for (const key of flagKeys) {
      const flag = p[key]
      if (flag)
        next[key] = {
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

// Name the conflicting part in the editor. Rust independently validates the
// complete profile at every import, simulation, real read and save boundary.
export function checkParts(source: MultiLayout) {
  if (!source.batteries.length || source.batteries.length > 8) throw Error(t("部件数量应为 1 至 8 个"))
  if (source.prefix.length + 1 >= source.length) throw Error(t("固定前缀最多 16 字节，不能覆盖电量字节"))
  const used = Array.from({ length: source.length }, () => [] as { mask: number; field: string }[])
  const names = new Set<string>()
  for (const p of source.batteries) {
    const name = p.name.trim().toLowerCase()
    const label = partName(p.name)
    if (!name || [...name].length > 24 || names.has(name))
      throw Error(t("部件名称需为 1 至 24 个字符，不能含控制字符或重复"))
    names.add(name)
    function claim(index: number, mask: number, type: string) {
      const field = label + " · " + type
      if (index >= source.length || index <= source.prefix.length)
        throw Error(
          field +
            " · " +
            local("可用位置", "可用位置", "Allowed positions") +
            " " +
            (source.prefix.length + 1) +
            "–" +
            (source.length - 1),
        )
      const conflict = used[index].find((previous) => previous.mask & mask)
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
      used[index].push({ mask, field })
    }
    const wide = p.encoding && p.encoding !== "u8"
    const be = p.encoding === "u16be"
    const bits = p.mask / (p.mask & -p.mask)
    if (!p.mask || p.min >= p.max) throw Error(label + " · " + t("掩码不能为零，最小值须小于最大值"))
    if (p.mask > (wide ? 65535 : 255) || p.max > bits || bits & (bits + 1))
      throw Error(label + " · " + t("电量掩码需为连续位，且能表示整个量程"))
    claim(p.offset, be ? p.mask >>> 8 : p.mask & 255, t("电量位置"))
    if (wide) claim(p.offset + 1, be ? p.mask & 255 : p.mask >>> 8, t("电量位置"))
    for (const key of flagKeys) {
      const flag = p[key]
      if (!flag) continue
      if (!flag.mask || flag.mask > 255 || flag.mask & (flag.mask - 1))
        throw Error(label + " · " + flagLabel(key) + " · " + t("状态掩码只能包含一位"))
      claim(flag.offset, flag.mask, flagLabel(key))
    }
  }
}

// Only used in the web preview without Tauri. Production previews and any
// operation that can change a stored profile always go through the Rust parser.
export function browserPreview(source: MultiLayout, packet: string): Reading {
  const text = packet.replace(/\s/g, "")
  const data = (text.match(/../g) ?? []).map((n) => parseInt(n, 16))
  if (
    !/^(?:[a-f\d]{2})+$/i.test(text) ||
    data.length !== source.length ||
    data[0] !== source.reportId ||
    source.prefix.some((v, i) => data[i + 1] !== v)
  )
    throw Error(t("报告长度、报告 ID 或固定前缀不匹配"))
  const batteries = source.batteries.map((p) => {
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
      return Boolean(data[flag.offset] & flag.mask) !== !!flag.inverted
    }
    const online = read(p.online, true)
    const charging = read(p.charge),
      full = read(p.full),
      muted = read(p.mute)
    const percent =
      !online || raw < p.min || raw > p.max
        ? -1
        : Math.round(((p.inverted ? p.max - raw : raw - p.min) * 100) / (p.max - p.min))
    return {
      name: p.name,
      role: p.role,
      percent,
      online,
      charging: online && charging,
      full: online && (p.full ? full : percent === 100),
      muted: online && muted,
    }
  })
  const lowest = batteries
    .filter((c) => c.online && c.percent >= 0)
    .sort((a, b) => a.percent - b.percent || Number(a.charging) - Number(b.charging))[0]
  return { batteries, percent: lowest?.percent ?? -1, charging: lowest?.charging ?? false }
}
