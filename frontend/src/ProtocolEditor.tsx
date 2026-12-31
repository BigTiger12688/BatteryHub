import { Button, Input } from "@heroui/react"
import { LockKeyhole, Copy, Trash2, ChevronDown, ChevronUp } from "lucide-react"
import { useState } from "react"
import { t } from "./i18n"
import { Conditions } from "./ReportConditions"

// These keys are also the names used by the exported configuration. Keep
// technical names visible, including in locales with translated captions.
const titles: Record<string, string> = {
  endpoints: "匹配条件",
  directory: "匹配条件",
  request: "发送数据",
  name: "设备名称",
  graceSec: "缓存时长",
  waits: "响应超时",
  timeouts: "响应超时",
  retryTimeout: "响应超时",
  periodMs: "读取间隔",
  readMs: "响应超时",
  pingMs: "响应超时",
  callMs: "响应超时",
  read: "读取间隔",
  invertLast: "解析充电状态",
  requireName: "设备名称",
  stream: "采样间隔",
  slots: "电量报告",
  link: "已连接",
  probe: "匹配条件",
  charging: "充电中",
  online: "已连接",
  kind: "设备类型",
  mask: "掩码",
  percent: "电量位置",
  timeout: "响应超时",
  frame: "电量报告",
  parts: "部件名称",
  when: "匹配条件",
  accept: "匹配条件",
  matches: "匹配条件",
  voltage: "电压",
  reads: "电量报告",
  notification: "电量报告",
  wireless: "电量报告",
  radio: "电量参数",
  system: "电量报告",
  max: "最大值",
  offset: "字节位置",
}
const caption = (k: string) => {
  const unit = /Ms$|^(waits|timeouts|timeout|retryTimeout|delays|enterDelay|repeatDelay)$/.test(k)
    ? " (ms)"
    : k === "graceSec"
      ? " (s)"
      : ""
  return (titles[k] ? t(titles[k]) + " · " : "") + k + unit
}
const empty = (v: unknown) => v == null || (Array.isArray(v) && !v.length)
type Props = { name: string; value: unknown; change: (v: unknown) => void; path?: string; streamLink?: boolean }
const byteKeys = new Set([
  "request",
  "ping",
  "command",
  "lookup",
  "nonce",
  "prefix",
  "suffix",
  "result",
  "status",
  "headerBytes",
  "drain",
  "readyBytes",
])
const lists = new Set([
  "channels",
  "parts",
  "waits",
  "timeouts",
  "delays",
  "reads",
  "fallback",
  "branches",
  "packets",
  "matches",
  "when",
  "charging",
  "accept",
  "reject",
  "prefer",
  "transactions",
])
const fixed = new Set([
  "collection",
  "collectionPath",
  "interface",
  "layout",
  "usages",
  "sizes",
  "brand",
  "usbOnly",
  "role",
  "featureLength",
  "template",
  "minPage",
  "sibling",
  "featureSend",
  "group",
  "key",
  "vendor",
  "scope",
  "excludedProducts",
  "excludedVendors",
  "transport",
  "product",
  "trigger",
  "lengths",
  "require",
  "flow",
  "modelHigh",
  "instance",
  "codec",
  "rank",
  "pad",
])
function immutable(name: string, path: string, value: unknown) {
  if (fixed.has(name) || (name === "layouts" && path.startsWith("wireless"))) return true
  if (name === "mode" && typeof value === "string") return true
  if (path.startsWith("radio.endpoints") && ["report", "length"].includes(name)) return true
  if (
    path.startsWith("radio.") &&
    ["directory", "level", "charge", "report"].includes(name) &&
    typeof value === "string"
  )
    return true
  if (name === "report" && typeof value === "string") return true
  if (name === "frame" && typeof value === "number") return true
  return name === "size" && path.includes("stream")
}
function dataBytes(value: unknown): value is number[] {
  return (
    Array.isArray(value) && value.length > 0 && value.every((v) => Number.isInteger(v) && v >= 0 && v <= 255)
  )
}
function Bytes({ name, value, change }: { name: string; value: number[]; change: (v: number[]) => void }) {
  const [draft, set] = useState<string>()
  const display = value.map((v) => v.toString(16).toUpperCase().padStart(2, "0")).join(" ")
  const valid = (s: string) =>
    s.trim().split(/\s+/).length === value.length && /^([\da-f]{2}\s+)*[\da-f]{2}$/i.test(s.trim())
  return (
    <label className="grid gap-1 text-xs text-muted col-span-full">
      {caption(name)} · HEX · {value.length} B
      <textarea
        dir="ltr"
        className="w-full rounded-lg p-2 font-mono text-foreground bg-field resize-y invalid:outline invalid:outline-1"
        required
        spellCheck={false}
        rows={Math.min(5, Math.max(2, Math.ceil(value.length / 14)))}
        value={draft ?? display}
        onBlur={() => {
          if (draft != null && valid(draft)) set(undefined)
        }}
        onChange={(e) => {
          const s = e.currentTarget.value
          set(s)
          e.currentTarget.setCustomValidity(valid(s) ? "" : "HEX · " + value.length + " B")
          if (valid(s))
            change(
              s
                .trim()
                .split(/\s+/)
                .map((v) => parseInt(v, 16)),
            )
        }}
      />
    </label>
  )
}
function Node({ name, value, change, path = "", streamLink = false }: Props) {
  const [open, setOpen] = useState(false)
  if (empty(value)) return null
  if (immutable(name, path, value))
    return (
      <div className="flex flex-wrap items-center justify-between gap-x-2 col-span-full text-xs text-muted">
        <span>{caption(name)}</span>
        <bdi className="wrap-anywhere">
          {typeof value === "object" ? (
            Array.isArray(value) && value.every((v) => typeof v === "number") ? (
              value.join(" · ")
            ) : (
              <LockKeyhole size={13} />
            )
          ) : (
            String(value)
          )}
        </bdi>
      </div>
    )
  if (typeof value === "boolean")
    return (
      <label className="flex gap-2 items-center text-xs wrap-anywhere">
        <input
          type="checkbox"
          checked={value}
          className="accent-foreground"
          onChange={(e) => change(e.currentTarget.checked)}
        />
        {caption(name)}
      </label>
    )
  if (typeof value === "number" || typeof value === "string") {
    const numeric = typeof value === "number"
    return (
      <label
        className={
          "flex flex-col justify-end gap-1 text-xs text-muted min-w-0 wrap-anywhere " +
          (numeric ? "" : "col-span-full")
        }
      >
        {caption(name)}
        <Input
          dir="ltr"
          type={numeric ? "number" : "text"}
          required={numeric}
          step={numeric ? 1 : undefined}
          className="tabular-nums text-foreground min-w-0 w-full"
          value={numeric && !Number.isFinite(value) ? "" : value}
          onChange={(e) => change(numeric ? e.currentTarget.valueAsNumber : e.currentTarget.value)}
        />
      </label>
    )
  }
  if (byteKeys.has(name) && dataBytes(value)) return <Bytes name={name} value={value} change={change} />
  const list = Array.isArray(value)
  // Optional charge conditions are meaningful only on a receiver stream
  // that requires a link check. Keep the editor reachable for an empty list.
  const stream = path === "wireless.routes" ? (value as {stream?: {requireLink?: boolean}}).stream : undefined
  const frame = streamLink && name === "frame"
    ? value as { length: number; percent: number; mask: number; charging: number[][]; invertLast?: boolean;
        trailingSum?: boolean; sum?: number | null } : undefined
  const entries = Object.entries(value as Record<string, unknown>).filter(([k, v]) =>
    !empty(v) && !(frame && k === "charging"))
  if (!entries.length) return null
  const controls = list && lists.has(name) && (name !== "reads" || value.every((v) => typeof v === "object"))
  const here = (path ? path + "." : "") + name
  return (
    <details
      className="min-w-0 col-span-full rounded-xl border border-separator px-2.5 py-2"
      onToggle={(e) => {
        if (e.currentTarget.open) setOpen(true)
      }}
    >
      <summary className="cursor-pointer text-xs font-medium wrap-anywhere">
        {caption(name)}
        {list ? " · " + entries.length : ""}
      </summary>
      {open && (
        <div className="mt-3 grid grid-cols-2 gap-2">
          {entries.map(([k, v]) => {
            const i = Number(k)
            const node = (
              <Node
                key={k}
                name={list ? "#" + i : k}
                path={here}
                streamLink={k === "link" ? !!stream && stream.requireLink !== false : streamLink && k === "frame"}
                value={v}
                change={(next) =>
                  change(list ? value.map((a, j) => (j === i ? next : a)) : { ...(value as object), [k]: next })
                }
              />
            )
            if (!controls) return node
            const move = (to: number) => {
              const copy = value.slice()
              copy.splice(to, 0, ...copy.splice(i, 1))
              change(copy)
            }
            return (
              <div className="grid gap-1 col-span-full min-w-0" key={k}>
                {node}
                <div className="flex gap-1 justify-end">
                  {value.length > 1 && (
                    <>
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        isIconOnly
                        aria-label={"#" + i + " ↑"}
                        isDisabled={!i}
                        onPress={() => move(i - 1)}
                      >
                        <ChevronUp size={14} />
                      </Button>
                      <Button
                        type="button"
                        variant="ghost"
                        size="sm"
                        isIconOnly
                        aria-label={"#" + i + " ↓"}
                        isDisabled={i === value.length - 1}
                        onPress={() => move(i + 1)}
                      >
                        <ChevronDown size={14} />
                      </Button>
                    </>
                  )}
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    isIconOnly
                    aria-label={t("复制")}
                    onPress={() => change([...value, structuredClone(v)])}
                  >
                    <Copy size={14} />
                  </Button>
                  <Button
                    type="button"
                    variant="ghost"
                    size="sm"
                    isIconOnly
                    aria-label={t("删除")}
                    isDisabled={value.length === 1}
                    onPress={() => change(value.filter((_, j) => i !== j))}
                  >
                    <Trash2 size={14} />
                  </Button>
                </div>
              </div>
            )
          })}
          {frame && <Conditions link={frame} name={t("充电中")} tests={frame.charging ?? []}
            length={frame.length - (frame.trailingSum || frame.sum != null ? 1 : 0)} invert={frame.invertLast}
            change={charging => change({...frame, charging})} />}
        </div>
      )}
    </details>
  )
}

export function ProtocolEditor<T extends object>({
  data,
  keys,
  change,
}: {
  data: T
  keys: string[]
  change: (next: T) => void
}) {
  const visible = keys.filter((k) => !empty(data[k as keyof T]))
  if (!visible.length) return null
  return (
    <div className="grid grid-cols-2 gap-2 min-w-0" dir="ltr">
      {visible.map((k) => (
        <Node key={k} name={k} value={data[k as keyof T]} change={(v) => change({ ...data, [k]: v })} />
      ))}
    </div>
  )
}
