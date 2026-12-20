import { useState } from "react"
import { Button, Disclosure, Input, Label, ListBox, Select, Switch, TextArea, TextField } from "@heroui/react"
import { SlidersHorizontal, Trash2 } from "lucide-react"
import { t } from "./i18n"
import type { Cell } from "./model"
import { addPart, flagKeys, flagLabel, local, partName, type PartDraft, type Reading } from "./multiProfile"
import { PartsPicker, OrderButtons, movePart, roleOf, type PartOrder } from "./PartsPicker"
import "./multi-editor.css"

const positions = () => local("字节位置", "位元組位置", "Byte position")
const flagMask = () => local("掩码（十六进制）", "遮罩（十六進位）", "Mask (hex)")
const advanced = () => local("编码、量程与状态位", "編碼、量程與狀態位", "Encoding, range and status flags")
const flagHint = () =>
  local(
    "有独立状态位才需要开启。掩码只取一位，例如 01、02、04。若值为 0 表示该状态生效，请开启反转。",
    "有獨立狀態位才需要開啟。遮罩只取一位，例如 01、02、04。若值為 0 表示該狀態生效，請開啟反轉。",
    "Only enable flags your device reports. Use one bit per flag, such as 01, 02 or 04. Invert a flag if zero means active.",
  )

function valueText(c: Cell) {
  if (!c.online) return t("离线")
  return [
    c.percent < 0 ? t("暂无读数") : c.percent + "%",
    c.full && t("已充满"),
    c.charging && t("充电中"),
    c.muted && t("已静音"),
  ]
    .filter(Boolean)
    .join(" · ")
}
export function PartReadings({ cells }: { cells: Cell[] }) {
  return (
    <div className="multi-readings">
      {cells.map((c) => (
        <span key={c.name}>
          {partName(c.name)} <b>{valueText(c)}</b>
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
              <strong>{partName(p.name.trim()) || "#" + (i + 1)}</strong>
              <span>{c ? valueText(c) : positions() + " " + (p.offset || "?")}</span>
            </Button>
          )
        })}
      </div>
      <div className="multi-main">
        <Field
          label={local("部件名称", "部件名稱", "Part name")}
          limit={24}
          value={part.name}
          change={(name) => patch({ name, role: part.role ?? roleOf(part.name) })}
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
              name={partName(part.name)}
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
            <p>
              {local(
                "直接上报百分比时，使用 1 字节、FF 和 0–100。若上报 5 档电量 0–4，将上限改为 4。",
                "直接回報百分比時，使用 1 位元組、FF 和 0–100。若回報 5 檔電量 0–4，將上限改為 4。",
                "Use 1 byte, FF and 0–100 for a percentage. For five levels numbered 0 to 4, set the maximum to 4.",
              )}
            </p>
            <p>{flagHint()}</p>
            {flagKeys.map((key) => {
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
            <Field
              label={t("固定前缀（可选）")}
              value={prefix}
              limit={48}
              disabled={busy}
              change={setPrefix}
              placeholder="AA 0F"
            />
            <p>{t("报告 ID 后始终相同的十六进制字节，用于排除其他消息。")}</p>
          </Disclosure.Body>
        </Disclosure.Content>
      </Disclosure>
      <TextField className="min-w-0" value={packet} isDisabled={busy} onChange={setPacket}>
        <Label>
          {local("离线试算", "離線試算", "Test report")} · {length} B
        </Label>
        <TextArea
          className="w-full min-w-0 font-mono text-xs"
          spellCheck={false}
          maxLength={1024}
          placeholder={local(
            "粘贴包含报告 ID 的十六进制数据",
            "貼上包含報告 ID 的十六進位資料",
            "Paste hex bytes including the report ID",
          )}
          rows={packet.length > 100 ? 4 : 2}
        />
      </TextField>
      <div className="multi-preview" role="status">
        {problem ||
          (reading ? (
            <>
              <strong>
                {t("模拟结果")} · {reading.percent >= 0 ? reading.percent + "%" : t("暂无读数")}
              </strong>
              <span>
                {local(
                  "仅使用输入的数据，不读取设备。",
                  "只使用輸入的資料，不讀取裝置。",
                  "Uses these bytes only. No device access.",
                )}
              </span>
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
