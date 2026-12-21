import { useState } from "react"
import { Button, Input, NumberField } from "@heroui/react"
import {
  ArrowLeft,
  ArrowRight,
  Check,
  Mic,
  Plus,
  X,
  Keyboard,
  Mouse,
  Headphones,
  Gamepad2,
  Speaker,
  Smartphone,
  Shapes,
  BatteryPlus,
} from "lucide-react"
import { localeCode, t } from "./i18n"
import "./parts-picker.css"

export const say = (zh: string, en: string, tw: string) =>
  localeCode() === "zh-CN" ? zh : localeCode() === "zh-TW" ? tw : en
export const partName = (name: string, kind?: string) =>
  kind !== "headset" ? name : name === "Left" ? t("左耳") : name === "Right" ? t("右耳") : name === "Case" ? t("充电盒") : name
export const buildTitle = () => say("自由组合", "Build your own", "自由組合")
export const micName = (name: string) => /^TX[1-8]$/i.test(name.trim())
export const deviceKinds = () =>
  [
    ["mouse", t("鼠标"), Mouse],
    ["keyboard", t("键盘"), Keyboard],
    ["gamepad", t("手柄"), Gamepad2],
    ["headset", t("耳机"), Headphones],
    ["microphone", t("麦克风"), Mic],
    ["speaker", t("音箱"), Speaker],
    ["phone", t("手机"), Smartphone],
    ["other", t("其他"), Shapes],
  ] as const
export function kindHint(name: string) {
  if (/head(set|phone)|ear(bud|phone)|耳机|耳麦|耳機|耳麥/i.test(name)) return "headset"
  if (/mic(rophone)?\b|麦克风|话筒|麥克風|話筒/i.test(name)) return "microphone"
  if (/keyboard|键盘|鍵盤/i.test(name)) return "keyboard"
  if (/mouse|鼠标|滑鼠/i.test(name)) return "mouse"
  if (/gamepad|controller|手柄/i.test(name)) return "gamepad"
  if (/speaker|音箱|扬声器|喇叭/i.test(name)) return "speaker"
  if (/phone|手机|手機/i.test(name)) return "phone"
  return "other"
}

export const partLimit = 8
const earParts = ["Left", "Right", "Case"] as const
export type PartRole = (typeof earParts)[number] | "microphone"
const key = (s: string) => s.trim().toLowerCase()

const earRole = (name: string) =>
  earParts.find((ear) => key(ear) === key(name) || key(partName(ear, "headset")) === key(name))
export const roleOf = (name: string, kind: string): PartRole | undefined =>
  kind === "microphone" && micName(name) ? "microphone" : kind === "headset" ? earRole(name) : undefined

// A number keeps the whole original part, including all fields and status bits.
// Strings only represent newly requested parts, never a new position in a report.
export type PartOrder = (number | string)[]
export const resolveNames = (names: string[], order: PartOrder) =>
  order.map((i) => (typeof i === "number" ? names[i] : i))
export function movePart(count: number, from: number, to: number) {
  const order = Array.from({ length: count }, (_, i) => i)
  order.splice(to, 0, ...order.splice(from, 1))
  return order
}

type Props = {
  names: string[]
  kind: string
  onKindChange: (kind: string) => void
  roles?: (PartRole | undefined)[]
  disabled?: boolean
  onChange: (order: PartOrder, focus: number) => void
  showOrder?: boolean
}

export function PartsPicker({
  names,
  kind,
  onKindChange,
  roles = [],
  disabled = false,
  onChange,
  showOrder = true,
}: Props) {
  const [custom, enter] = useState("")
  const indices = names.map((_, i) => i)
  const resolved = names.map((name, i) => roles[i] ?? roleOf(name, kind))
  const count = resolved.filter((role) => role === "microphone").length
  const maxCount = partLimit - names.length + count
  const atLimit = names.length >= partLimit
  const full = disabled || atLimit
  const micLabel = say("麦克风数量", "Microphone count", "麥克風數量")
  const find = (name: string) => names.findIndex((n) => key(n) === key(name))
  const raw = kind === "headset" ? earRole(custom) ?? custom.trim() : custom.trim()
  const duplicate =
    raw &&
    ((kind === "headset" && !!earRole(raw) && resolved.includes(earRole(raw))) ||
      names.some((n) => key(n) === key(raw) || key(partName(n, kind)) === key(raw)))
  const invalid = /[\p{Cc}\u202a-\u202e\u2066-\u2069]/u.test(raw)
  function addBattery() {
    if (full) return
    const label = say("电池", "Battery", "電池")
    let n = 1
    while (find(label + " " + n) >= 0) n++
    onChange([...indices, label + " " + n], names.length)
  }
  function addCustom() {
    if (!raw || duplicate || invalid || full) return
    onChange([...indices, raw], names.length)
    enter("")
  }
  function remove(i: number) {
    onChange(
      indices.filter((j) => i !== j),
      Math.max(0, i - 1),
    )
  }
  function resize(n: number) {
    if (disabled || !Number.isInteger(n) || n < 0 || n > maxCount || n === count) return
    // Drop from the end of the displayed microphones. Other parts stay in place.
    if (n < count) {
      let seen = 0
      const order = indices.filter((i) => resolved[i] !== "microphone" || ++seen <= n)
      onChange(order, Math.max(0, order.length - 1))
      return
    }
    const order: PartOrder = [...indices]
    const free = Array.from({ length: partLimit }, (_, i) => "TX" + (i + 1)).filter((name) => find(name) < 0)
    order.push(...free.slice(0, n - count))
    onChange(order, order.length - 1)
  }
  return (
    <div className="parts-picker">
      <strong>{t("设备类型")}</strong>
      <div className="parts-kinds" role="group" aria-label={t("设备类型")}>
        {deviceKinds().map(([id, label, Icon]) => (
          <Button
            key={id}
            size="sm"
            variant={kind === id ? "primary" : "secondary"}
            isDisabled={disabled}
            aria-pressed={kind === id}
            onPress={() => {
              if (kind !== id) onKindChange(id)
            }}
          >
            <Icon size={17} aria-hidden />
            {label}
          </Button>
        ))}
      </div>
      <div className="parts-top">
        <strong>
          {say("电池部件", "Battery parts", "電池部件")}{" "}
          <span>
            {names.length} / {partLimit}
          </span>
        </strong>
        {atLimit && (
          <small role="status">
            {say("已达上限，移除后可继续添加", "Remove a part to add another", "已達上限，移除後可繼續新增")}
          </small>
        )}
      </div>
      <div className="parts-controls">
        {kind === "microphone" && (
          <div className="parts-mics">
            <Mic size={16} aria-hidden />
            <span>{micLabel}</span>
            <NumberField
              aria-label={micLabel}
              minValue={0}
              maxValue={maxCount}
              value={count}
              onChange={resize}
              isDisabled={disabled || maxCount === 0}
              isWheelDisabled
              className="parts-count"
            >
              <NumberField.Group>
                <NumberField.DecrementButton
                  aria-label={say("减少麦克风", "Remove a microphone", "減少麥克風")}
                />
                <NumberField.Input className="min-w-0 text-center tabular-nums" />
                <NumberField.IncrementButton
                  aria-label={say("增加麦克风", "Add a microphone", "增加麥克風")}
                />
              </NumberField.Group>
            </NumberField>
          </div>
        )}
        {kind === "headset" && (
          <div className="parts-presets">
            {earParts.map((role) => {
              const index = resolved.indexOf(role)
              const active = index >= 0
              return (
                <Button
                  size="sm"
                  variant={active ? "primary" : "secondary"}
                  key={role}
                  aria-pressed={active}
                  isDisabled={disabled || (!active && atLimit)}
                  onPress={() => (active ? remove(index) : onChange([...indices, role], names.length))}
                >
                  {active ? <Check size={14} /> : <Plus size={14} />}
                  {partName(role, kind)}
                </Button>
              )
            })}
          </div>
        )}
        <Button size="sm" variant="secondary" isDisabled={full} onPress={addBattery}>
          <BatteryPlus size={16} />
          {say("添加电池", "Add battery", "新增電池")}
        </Button>
        <div className="parts-custom">
          <Input
            value={custom}
            onChange={(e) => enter(e.target.value)}
            maxLength={24}
            disabled={full}
            autoComplete="off"
            onKeyDown={(e) => {
              if (e.key === "Enter" && !e.nativeEvent.isComposing) {
                e.preventDefault()
                addCustom()
              }
            }}
            aria-label={say("自定义部件名称", "Custom part name", "自訂部件名稱")}
            placeholder={say(
              "部件名称，如鼠标、接收器",
              "Part name, e.g. mouse or receiver",
              "部件名稱，如滑鼠、接收器",
            )}
          />
          <Button
            size="sm"
            variant="secondary"
            isDisabled={full || !raw || !!duplicate || invalid}
            onPress={addCustom}
          >
            <Plus size={14} />
            {say("添加部件", "Add part", "新增部件")}
          </Button>
        </div>
      </div>
      {(duplicate || invalid) && <p role="alert">{t("部件名称需为 1 至 24 个字符，不能含控制字符或重复")}</p>}
      {showOrder && names.length > 0 && (
        <div className="parts-order" role="group" aria-label={say("部件顺序", "Part order", "部件順序")}>
          {names.map((name, i) => {
            const label = partName(name, kind)
            return (
              <div key={i} className="parts-chip">
                <span>{label}</span>
                {names.length > 1 && (
                  <OrderButtons
                    name={label}
                    index={i}
                    length={names.length}
                    disabled={disabled}
                    onMove={(to) => onChange(movePart(names.length, i, to), to)}
                  />
                )}
                <Button
                  variant="ghost"
                  size="sm"
                  isIconOnly
                  aria-label={say("移除", "Remove", "移除") + " " + label}
                  isDisabled={disabled}
                  onPress={() => remove(i)}
                >
                  <X size={13} />
                </Button>
              </div>
            )
          })}
        </div>
      )}
      {!names.length && (
        <p>
          {kind === "microphone"
            ? say(
                "设置麦克风数量，还可以单独添加接收器等部件。",
                "Choose the number of microphones. You can add a receiver separately.",
                "設定麥克風數量，還可單獨新增接收器等部件。",
              )
            : kind === "headset"
              ? say(
                  "只点选需要的部件。左右耳和充电盒均可单独添加。",
                  "Choose only the parts you need. Each earbud and the case can be added separately.",
                  "只點選需要的部件。左右耳和充電盒均可單獨新增。",
                )
              : say(
                  "单电池设备点「添加电池」。多个部件共用一份报告时，可以分别输入名称添加。",
                  "Choose Add battery for a single battery. If one report covers multiple parts, add them by name.",
                  "單電池裝置點「新增電池」。多個部件共用一份報告時，可以分別輸入名稱新增。",
                )}
        </p>
      )}
    </div>
  )
}

export function OrderButtons({
  name,
  index,
  length,
  disabled,
  onMove,
}: {
  name: string
  index: number
  length: number
  disabled: boolean
  onMove: (to: number) => void
}) {
  return (
    <>
      <Button
        variant="ghost"
        size="sm"
        isIconOnly
        aria-label={say("前移", "Move earlier", "前移") + " " + name}
        isDisabled={disabled || index === 0}
        onPress={() => onMove(index - 1)}
      >
        <ArrowLeft size={14} />
      </Button>
      <Button
        variant="ghost"
        size="sm"
        isIconOnly
        aria-label={say("后移", "Move later", "後移") + " " + name}
        isDisabled={disabled || index === length - 1}
        onPress={() => onMove(index + 1)}
      >
        <ArrowRight size={14} />
      </Button>
    </>
  )
}
