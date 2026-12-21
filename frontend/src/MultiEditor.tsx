import { useState } from "react"
import { Button, Disclosure, Input, Label, ListBox, Select, Switch, TextArea, TextField } from "@heroui/react"
import { Plus, SlidersHorizontal, Trash2 } from "lucide-react"
import { t } from "./i18n"
import type { Cell } from "./model"
import { formatCellStatus, formatReading, stateLabel } from "./reading"
import {
  addPart,
  deviceStatuses,
  flagKeys,
  flagLabel,
  local,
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

const positions = () => local("字节位置", "位元組位置", "Byte position")
const flagMask = () => local("掩码（十六进制）", "遮罩（十六進位）", "Mask (hex)")
const advanced = () => local("编码、掩码与状态位", "編碼、遮罩與狀態位", "Encoding, mask and status flags")
const flagHint = () =>
  local(
    "有独立状态位才需要开启。掩码只取一位，例如 01、02、04。若值为 0 表示该状态生效，请开启反转。",
    "有獨立狀態位才需要開啟。遮罩只取一位，例如 01、02、04。若值為 0 表示該狀態生效，請開啟反轉。",
    "Only enable flags your device reports. Use one bit per flag, such as 01, 02 or 04. Invert a flag if zero means active.",
  )

function valueText(c: Cell) {
  if (!c.online) return formatCellStatus(c)
  const state = formatCellStatus(c)
  const reading = formatReading(c)
  return [
    c.status === "sleeping" || c.status === "unknown" || c.status === "error" ? "" : reading,
    (c.full || c.charging || (c.status && c.status !== "normal")) && state !== reading && state,
    c.muted && t("已静音"),
  ]
    .filter(Boolean)
    .join(" · ")
}
export function PartReadings({ cells, kind }: { cells: Cell[]; kind: string }) {
  return (
    <div className="multi-readings">
      {cells.map((c) => (
        <span key={c.name}>
          {partName(c.name, kind)} <b>{valueText(c)}</b>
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
      <Label>{local("读数类型", "讀數類型", "Reading type")}</Label>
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
      return local(
        "按设备实际格数填写空电和满电时的数值。例如 0 到 4，读到 2 时显示 2/4 格。",
        "依裝置實際格數填寫沒電和滿電時的數值。例如 0 到 4，讀到 2 時顯示 2/4 格。",
        "Set the range from empty to full. With a range of 0 to 4, a reading of 2 shows 2/4 bars.",
      )
    case "estimate":
      return local(
        "按量程等比例估算，结果带 ~。例如原始值为 5，量程为 0 到 12，显示 ~42%。",
        "依量程等比例估算，結果帶 ~。例如原始值為 5，量程為 0 到 12，顯示 ~42%。",
        "The ~ marks a linear estimate. A raw value of 5 on a scale from 0 to 12 displays as ~42%.",
      )
    case "state":
      return local(
        "填写掩码提取并右移后的十进制值，按协议选择对应状态。未列出的值显示为暂无读数。",
        "填寫遮罩擷取並右移後的十進位值，依協定選擇對應狀態。未列出的值顯示為暫無讀數。",
        "Map the decimal value after masking and shifting to the device’s status. Unlisted codes give no reading.",
      )
    default:
      return local(
        "直接上报百分比时用 0 到 100。设备只报告格数或状态时，请切换读数类型。",
        "直接回報百分比時用 0 到 100。裝置只回報格數或狀態時，請切換讀數類型。",
        "Use 0 to 100 for percentages. If the device only reports bars or status codes, choose that reading type.",
      )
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
  const remove = local("删除状态码", "刪除狀態碼", "Remove code")
  const status = local("显示状态", "顯示狀態", "Display as")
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
          {local("添加状态码", "新增狀態碼", "Add code")}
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
    ["u8", local("1 字节", "1 位元組", "1 byte")],
    ["u16le", local("2 字节 · 小端", "2 位元組 · 小端", "2 bytes · little-endian")],
    ["u16be", local("2 字节 · 大端", "2 位元組 · 大端", "2 bytes · big-endian")],
  ]
  return (
    <div className="multi-editor">
      {picker}
      <div
        className="multi-tabs"
        role="group"
        aria-label={local("选择要编辑的部件", "選擇要編輯的部件", "Choose a part to edit")}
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
              <span>{c ? valueText(c) : positions() + " " + (p.offset || "?")}</span>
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
          label={local("部件名称", "部件名稱", "Part name")}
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
            {local("移除部件", "移除部件", "Remove part")}
          </Button>
        </div>
      </div>
      <p>
        {local(
          "第 0 字节是报告 ID。移动只改变显示顺序，每个部件的电量位置可单独修改。",
          "第 0 位元組是報告 ID。移動只改變顯示順序，每個部件的電量位置可單獨修改。",
          "Byte 0 is the report ID. Reordering parts leaves their byte positions unchanged. Edit each position separately.",
        )}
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
          label={local(
            "反转量程，最小值代表满电",
            "反轉量程，最小值代表滿電",
            "Invert scale so the minimum means fully charged",
          )}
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
                <Label>{local("编码", "編碼", "Encoding")}</Label>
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
              label={local("共用一个状态字节", "共用一個狀態位元組", "Use a shared status byte")}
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
                  {local(
                    "用一个字节表示在线、充电、充满等状态，替代三个独立标志。默认 0 到 4 仅为示例，请按实机修改。未列出的值视为未知。",
                    "用一個位元組表示在線、充電、充滿等狀態，取代三個獨立旗標。預設 0 到 4 僅為範例，請依實機修改。未列出的值視為未知。",
                    "This replaces the online, charging and full flags. Codes 0 to 4 are examples only. Use the actual device codes. Unlisted values mean unknown.",
                  )}
                </p>
                <ReportIndex
                  label={local("状态报告", "狀態報告", "Status report")}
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
                        label={label + " · " + local("报告", "報告", "Report")}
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
                        label={local("反转", "反轉", "Invert")}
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
          {local("离线试算", "離線試算", "Test report")} · {reports.length === 1 ? length + " B" : local(
            "从 #0 开始，每行一份回包，含报告 ID",
            "從 #0 開始，每行一份回覆，含報告 ID",
            "One reply per line from #0, including each report ID",
          )}
        </Label>
        <TextArea
          className="w-full min-w-0 font-mono text-xs"
          spellCheck={false}
          maxLength={1024 * reports.length + reports.length - 1}
          placeholder={local(
            "粘贴包含报告 ID 的十六进制数据",
            "貼上包含報告 ID 的十六進位資料",
            "Paste hex bytes including the report ID",
          )}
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
                {local(
                  "仅使用输入的数据，不读取设备。",
                  "只使用輸入的資料，不讀取裝置。",
                  "Uses these bytes only. No device access.",
                )}
              </span>
              {reading.batteries?.some((c) => c.status) && <PartReadings kind={kind} cells={reading.batteries} />}
            </>
          ) : (
            local(
              "可选。修改内容后自动试算，不读取设备。",
              "選填。修改後自動試算，不讀取裝置。",
              "Optional. Changes update the result without reading the device.",
            )
          ))}
      </div>
    </div>
  )
}
