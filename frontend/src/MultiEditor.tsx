import { useState } from "react"
import { Button, Disclosure, Input, Label, ListBox, Select, Switch, TextArea, TextField } from "@heroui/react"
import { Plus, SlidersHorizontal, Trash2 } from "lucide-react"
import { t } from "./i18n"
import type { Cell } from "./model"
import { cellSummary, formatReading, stateLabel } from "./reading"
import {
  addPart,
  deviceStatuses,
  flagKeys,
  flagLabel,
  partName, prefixHelp,
  rawLabel,
  scaleNames,
  setScale,
  statusByte,
  statusKeys,
  statusLimit,
  statusName,
  type DeviceStatus,
  type PartDraft,
  type Reading,
  type Scale,
  type Status,
} from "./multiProfile"
import { PartsPicker, OrderButtons, movePart, roleOf, type PartOrder } from "./PartsPicker"
import { ReportIndex } from "./ReportPlan"
import "./multi-editor.css"

const positions = () => t("字节位置")
const flagMask = () => t("掩码（十六进制）")
const advanced = () => t("编码、掩码与状态位")
const flagHint = () =>
  t("有独立状态位才需要开启。掩码只取一位，例如 01、02、04。若值为 0 表示该状态生效，请开启反转。")

export function PartReadings({ cells, kind, parts }: { cells: Cell[]; kind: string; parts?: PartDraft[] }) {
  return (
    <div className="multi-readings">
      {cells.map((c, i) => (
        <span key={c.name}>
          {partName(c.name, kind)} <b>{cellSummary(c, parts?.[i], true)}</b>
        </span>
      ))}
    </div>
  )
}

function Field({
  label,
  value,
  change,
  limit = 3,
  disabled,
  placeholder,
}: {
  label: string
  value: string
  change: (v: string) => void
  limit?: number
  disabled: boolean
  placeholder?: string
}) {
  return (
    <TextField className="min-w-0" value={value} onChange={change} isDisabled={disabled}>
      <Label>{label}</Label>
      <Input
        className="w-full min-w-0"
        maxLength={limit}
        autoComplete="off"
        spellCheck={false}
        placeholder={placeholder}
      />
    </TextField>
  )
}

function Toggle({
  label,
  checked,
  change,
  disabled,
}: {
  label: string
  checked: boolean
  change: (v: boolean) => void
  disabled: boolean
}) {
  return (
    <Switch size="sm" className="min-w-0" isSelected={checked} onChange={change} isDisabled={disabled}>
      <Switch.Content>
        <Switch.Control>
          <Switch.Thumb />
        </Switch.Control>
        <Label>{label}</Label>
      </Switch.Content>
    </Switch>
  )
}

export function ScaleSelect({
  scale = "percent",
  change,
  disabled,
}: {
  scale?: Scale
  change: (scale: Scale) => void
  disabled: boolean
}) {
  const names = scaleNames()
  return (
    <Select
      className="min-w-0"
      isDisabled={disabled}
      value={scale}
      onChange={(v) => {
        if (typeof v === "string" && Object.hasOwn(names, v)) change(v as Scale)
      }}
    >
      <Label>{t("读数类型")}</Label>
      <Select.Trigger className="min-w-0 shadow-none">
        <Select.Value className="min-w-0 truncate" />
        <Select.Indicator />
      </Select.Trigger>
      <Select.Popover>
        <ListBox>
          {Object.entries(names).map(([id, label]) => (
            <ListBox.Item key={id} id={id} textValue={label}>
              {label}
              <ListBox.ItemIndicator />
            </ListBox.Item>
          ))}
        </ListBox>
      </Select.Popover>
    </Select>
  )
}

function scaleHint(scale: Scale = "percent") {
  switch (scale) {
    case "bars":
      return t("按设备实际格数填写空电和满电时的数值。例如 0 到 4，读到 2 时显示 2/4 格。")
    case "estimate":
      return t("按量程等比例估算，结果带 ~。例如原始值为 5，量程为 0 到 12，显示 ~42%。")
    case "state":
      return t("填写掩码提取并右移后的十进制值，按协议选择对应状态。未列出的值显示为暂无读数。")
    default:
      return t("直接上报百分比时用 0 到 100。设备只报告格数或状态时，请切换读数类型。")
  }
}

function StateMap<T extends Status | DeviceStatus>({
  rows,
  min,
  max,
  options,
  change,
  disabled,
}: {
  rows: { raw: string; label: T }[]
  min: number
  max: number
  options: { id: T; text: string }[]
  change: (rows: { raw: string; label: T }[]) => void
  disabled: boolean
}) {
  const remove = t("删除状态码")
  const status = t("显示状态")
  const used = new Set(rows.map((r) => Number(r.raw)).filter(Number.isSafeInteger))
  let next = min
  while (Number.isSafeInteger(next) && used.has(next)) next++
  const defaultLabel = options.find((o) => o.id === "unknown")?.id ?? options[0].id
  return (
    <div className="multi-states">
      {rows.map((row, i) => (
        <div key={i} className="multi-state" role="group" aria-label={scaleNames().state + " " + (i + 1)}>
          <Field
            label={rawLabel()}
            value={row.raw}
            limit={5}
            disabled={disabled}
            change={(raw) => change(rows.map((r, j) => (j === i ? { ...r, raw } : r)))}
          />
          <Select
            className="min-w-0"
            isDisabled={disabled}
            value={row.label}
            onChange={(v) => {
              const value = options.find((item) => item.id === v)
              if (value) change(rows.map((r, j) => (j === i ? { ...r, label: value.id } : r)))
            }}
          >
            <Label>{status}</Label>
            <Select.Trigger>
              <Select.Value className="min-w-0 truncate" />
              <Select.Indicator />
            </Select.Trigger>
            <Select.Popover>
              <ListBox>
                {options.map(({ id, text }) => (
                  <ListBox.Item key={id} id={id} textValue={text}>
                    {text}
                    <ListBox.ItemIndicator />
                  </ListBox.Item>
                ))}
              </ListBox>
            </Select.Popover>
          </Select>
          <Button
            isIconOnly
            variant="ghost"
            isDisabled={disabled || rows.length <= 1}
            aria-label={remove + " " + row.raw}
            onPress={() => change(rows.filter((_, j) => j !== i))}
          >
            <Trash2 size={16} />
          </Button>
        </div>
      ))}
      <div className="multi-line">
        <Button
          size="sm"
          variant="secondary"
          isDisabled={disabled || rows.length >= statusLimit || !Number.isSafeInteger(next) || !(next <= max)}
          onPress={() => change([...rows, { raw: String(next), label: defaultLabel }])}
        >
          <Plus size={15} />
          {t("添加状态码")}
        </Button>
        <span className="text-xs text-muted">{rows.length} / {statusLimit}</span>
      </div>
    </div>
  )
}

function statusOptions() {
  const labels: Record<DeviceStatus, string> = {
    normal: t("正常"),
    offline: t("离线"),
    sleeping: t("休眠"),
    charging: t("充电中"),
    full: t("已充满"),
    unknown: t("未知"),
    error: t("设备异常"),
  }
  return deviceStatuses.map((id) => ({ id, text: labels[id] }))
}

function statusExample(offset: string): NonNullable<PartDraft["status"]> {
  return {
    offset,
    mask: "FF",
    states: [
      { raw: "0", label: "offline" },
      { raw: "1", label: "normal" },
      { raw: "2", label: "charging" },
      { raw: "3", label: "full" },
      { raw: "4", label: "sleeping" },
    ],
  }
}

interface Props {
  kind: string
  setKind: (kind: string) => void
  parts: PartDraft[]
  change: (parts: PartDraft[]) => void
  packet: string
  length: number
  setPacket: (packet: string) => void
  reading?: Reading
  problem: string
  prefix: string
  setPrefix: (s: string) => void
  reports: string[]
  hasQuery: boolean
  busy: boolean
}

export function MultiEditor({
  kind,
  setKind,
  parts,
  change,
  packet,
  length,
  setPacket,
  reading,
  problem,
  prefix,
  setPrefix,
  reports,
  hasQuery,
  busy,
}: Props) {
  const [selected, select] = useState(0)
  const index = Math.max(0, Math.min(selected, parts.length - 1))
  const part = parts[index]
  function patch(diff: Partial<PartDraft>) {
    change(parts.map((p, i) => (index === i ? { ...p, ...diff } : p)))
  }
  function arrange(order: PartOrder, focus: number) {
    const occupied = order.flatMap((i) => (typeof i === "number" ? [parts[i]] : []))
    const next = order.map((item) => {
      if (typeof item === "number") return parts[item]
      const added = { ...addPart(occupied, prefix, length), name: item }
      occupied.push(added)
      return added
    })
    select(focus)
    change(next)
  }
  const picker = (
    <PartsPicker
      kind={kind}
      onKindChange={setKind}
      names={parts.map((p) => p.name)}
      roles={parts.map((p) => p.role)}
      onChange={arrange}
      disabled={busy}
      showOrder={false}
    />
  )
  if (!part) return picker
  const status = part.status
  const mask = status ? parseInt(status.mask, 16) : 0
  const encodings = [
    ["u8", t("1 字节")],
    ["u16le", t("2 字节 · 小端")],
    ["u16be", t("2 字节 · 大端")],
  ]
  return (
    <div className="multi-editor">
      {picker}
      <div
        className="multi-tabs"
        role="group"
        aria-label={t("选择要编辑的部件")}
      >
        {parts.map((p, i) => {
          const c = reading?.batteries?.[i]
          return (
            <Button
              key={i}
              variant={index === i ? "primary" : "secondary"}
              aria-pressed={index === i}
              onPress={() => select(i)}
            >
              <strong>{partName(p.name.trim(), kind) || "#" + (i + 1)}</strong>
              <span>{c ? cellSummary(c, p, true) : positions() + " " + (p.offset || "?")}</span>
            </Button>
          )
        })}
      </div>
      <ReportIndex
        label={t("电量报告")}
        labels={reports}
        value={part.report}
        change={(report) => patch({ report })}
        busy={busy}
      />
      <div className="multi-main">
        <Field
          label={t("部件名称")}
          limit={24}
          value={part.name}
          change={(name) => patch({ name, role: part.role ?? roleOf(part.name, kind) })}
          disabled={busy}
        />
        <Field
          label={t("电量位置")}
          value={part.offset}
          change={(offset) => patch({ offset })}
          disabled={busy}
        />
        <div className="multi-actions">
          {parts.length > 1 && (
            <OrderButtons
              name={partName(part.name, kind)}
              index={index}
              length={parts.length}
              disabled={busy}
              onMove={(to) => arrange(movePart(parts.length, index, to), to)}
            />
          )}
          <Button
            variant="ghost"
            size="sm"
            isDisabled={busy}
            onPress={() => {
              select(Math.max(0, index - 1))
              change(parts.filter((_, i) => i !== index))
            }}
          >
            <Trash2 size={15} />
            {t("移除部件")}
          </Button>
        </div>
      </div>
      <p>
        {t("第 0 字节是报告 ID。移动只改变显示顺序，每个部件的电量位置可单独修改。")}
      </p>
      <div className="multi-scale">
        <ScaleSelect scale={part.scale} change={(scale) => patch(setScale(part, scale))} disabled={busy} />
        <Field
          label={t("最小值")}
          value={part.min}
          change={(min) => patch({ min })}
          disabled={busy}
          limit={5}
        />
        <Field
          label={t("最大值")}
          value={part.max}
          change={(max) => patch({ max })}
          disabled={busy}
          limit={5}
        />
      </div>
      <p>{scaleHint(part.scale)}</p>
      {part.scale === "state" ? (
        <StateMap
          rows={part.states ?? []}
          min={Number(part.min)}
          max={Number(part.max)}
          options={statusKeys.map((id) => ({
            id,
            text: id === "offline" ? t("离线") : stateLabel(statusName(id)) ?? t("未知"),
          }))}
          change={(states) => patch({ states })}
          disabled={busy}
        />
      ) : (
        <Toggle
          label={t("反转量程，最小值代表满电")}
          checked={!!part.inverted}
          change={(inverted) => patch({ inverted })}
          disabled={busy}
        />
      )}
      <Disclosure>
        <Disclosure.Heading>
          <Disclosure.Trigger className="flex w-full items-center gap-2 text-sm">
            <SlidersHorizontal size={15} />
            {advanced()}
            <Disclosure.Indicator className="ml-auto" />
          </Disclosure.Trigger>
        </Disclosure.Heading>
        <Disclosure.Content>
          <Disclosure.Body className="multi-details">
            <div className="multi-numbers">
              <Select
                value={part.encoding ?? "u8"}
                isDisabled={busy}
                className="min-w-0"
                onChange={(v) => {
                  if (v === "u8" || v === "u16be" || v === "u16le") {
                    const mask = part.mask.toUpperCase()
                    patch({
                      encoding: v,
                      mask:
                        v === "u8" && mask === "FFFF"
                          ? "FF"
                          : v !== "u8" && mask === "FF" && (!part.encoding || part.encoding === "u8")
                            ? "FFFF"
                            : part.mask,
                    })
                  }
                }}
              >
                <Label>{t("编码")}</Label>
                <Select.Trigger>
                  <Select.Value className="min-w-0 truncate" />
                  <Select.Indicator />
                </Select.Trigger>
                <Select.Popover>
                  <ListBox>
                    {encodings.map(([id, label]) => (
                      <ListBox.Item key={id} id={id} textValue={label}>
                        {label}
                        <ListBox.ItemIndicator />
                      </ListBox.Item>
                    ))}
                  </ListBox>
                </Select.Popover>
              </Select>
              <Field
                label={flagMask()}
                value={part.mask}
                change={(mask) => patch({ mask })}
                disabled={busy}
                limit={4}
              />
            </div>
            <Toggle
              label={t("共用一个状态字节")}
              checked={!!status}
              disabled={busy}
              change={(on) => {
                if (!on) return patch({ status: undefined, suspendedStatus: status })
                const offset = part.online?.offset || part.charge?.offset || part.full?.offset ||
                  addPart(parts, prefix, length).offset
                patch({ status: part.suspendedStatus ?? statusExample(offset), suspendedStatus: undefined })
              }}
            />
            {status ? (
              <>
                <p>
                  {t("用一个字节表示在线、充电、充满等状态，替代三个独立标志。默认 0 到 4 仅为示例，请按实机修改。未列出的值视为未知。")}
                </p>
                <ReportIndex
                  label={t("状态报告")}
                  labels={reports}
                  value={status.report}
                  parent={part.report ?? 0}
                  change={(report) => patch({ status: { ...status, report } })}
                  busy={busy}
                />
                <div className="multi-numbers">
                  <Field
                    label={statusByte()}
                    value={status.offset}
                    disabled={busy}
                    change={(offset) => patch({ status: { ...status, offset } })}
                  />
                  <Field
                    label={flagMask()}
                    value={status.mask}
                    disabled={busy}
                    limit={2}
                    change={(mask) => patch({ status: { ...status, mask } })}
                  />
                </div>
                <StateMap
                  rows={status.states}
                  min={0}
                  max={mask / (mask & -mask)}
                  options={statusOptions()}
                  disabled={busy}
                  change={(states) => patch({ status: { ...status, states } })}
                />
              </>
            ) : (
              <p>{flagHint()}</p>
            )}
            {flagKeys.filter((key) => !status || key === "mute").map((key) => {
              const f = part[key]
              const label = flagLabel(key)
              return (
                <div className="multi-flag" role="group" aria-label={label} key={key}>
                  <Toggle
                    label={label}
                    checked={!!f}
                    disabled={busy}
                    change={(on) => patch({ [key]: on ? { offset: "", mask: "01" } : undefined })}
                  />
                  {f && (
                    <>
                      <ReportIndex
                        labels={reports}
                        label={label + " · " + t("报告")}
                        value={f.report}
                        parent={part.report ?? 0}
                        change={(report) => patch({ [key]: { ...f, report } })}
                        busy={busy}
                      />
                      <Field
                        label={positions()}
                        value={f.offset}
                        disabled={busy}
                        change={(offset) => patch({ [key]: { ...f, offset } })}
                      />
                      <Field
                        label={flagMask()}
                        value={f.mask}
                        disabled={busy}
                        limit={2}
                        change={(mask) => patch({ [key]: { ...f, mask } })}
                      />
                      <Toggle
                        label={t("反转")}
                        checked={!!f.inverted}
                        disabled={busy}
                        change={(inverted) => patch({ [key]: { ...f, inverted } })}
                      />
                    </>
                  )}
                </div>
              )
            })}
            {!hasQuery && (
              <>
                <Field
                  label={(reports.length > 1 ? "#0 · " : "") + t("固定前缀（可选）")}
                  value={prefix}
                  limit={48}
                  disabled={busy}
                  change={setPrefix}
                  placeholder="AA 0F"
                />
                <p>{prefixHelp()}</p>
              </>
            )}
          </Disclosure.Body>
        </Disclosure.Content>
      </Disclosure>
      <TextField className="min-w-0" value={packet} isDisabled={busy} onChange={setPacket}>
        <Label>
          {t("离线试算")} · {reports.length === 1 ? length + " B" : t("从 #0 开始，每行一份回包，含报告 ID")}
        </Label>
        <TextArea
          className="w-full min-w-0 font-mono text-xs"
          spellCheck={false}
          maxLength={1024 * reports.length + reports.length - 1}
          placeholder={t("粘贴包含报告 ID 的十六进制数据")}
          rows={Math.max(reports.length, packet.length > 100 ? 4 : 2)}
        />
      </TextField>
      <div className="multi-preview" role="status">
        {problem ||
          (reading ? (
            <>
              <strong>
                {t("模拟结果")} · {formatReading(reading)}
                {reading.charging && " · " + t("充电中")}
              </strong>
              <span>
                {t("仅使用输入的数据，不读取设备。")}
              </span>
              {reading.batteries?.some((c, i) => c.status || parts[i]?.charge) &&
                <PartReadings kind={kind} cells={reading.batteries} parts={parts} />}
            </>
          ) : (
            t("可选。修改内容后自动试算，不读取设备。")
          ))}
      </div>
    </div>
  )
}
