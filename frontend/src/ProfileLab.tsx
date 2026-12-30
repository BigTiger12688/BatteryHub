import { ExportProfile } from "./ExportProfile"
import { Feedback } from "./Feedback"
import { Button, Card } from "@heroui/react"
import {
  ArrowLeft,
  Check,
  ChevronRight,
  Copy,
  Gamepad2,
  Headphones,
  Mic,
  MicOff,
  LayoutGrid,
  PlugZap,
  SlidersHorizontal,
} from "lucide-react"
import { useEffect, useState } from "react"
import { call, type Cell, type Device } from "./model"
import type { Profile } from "./multiProfile"
import { cellReading, cellUnavailable, formatCellStatus, formatReading, trialChargeLabel } from "./reading"
import { copy } from "./clipboard"
import { PartsPicker, buildTitle, deviceKinds, partName, partLimit, resolveNames } from "./PartsPicker"
import { localizeMessage, t } from "./i18n"
import "./profile-lab.css"

export const labTitle = () => t("试用示例设备")
export const earsTitle = () => t("左右耳与充电盒")
export const micsTitle = () => t("双麦克风")
export type Example = "gamepads" | "earbuds" | "dual-mic" | "custom"
export type LabSelection = {
  example: Example
  index: number
  components: string[]
  slots?: number[]
  kind?: string
}
type Result = { profile: Profile; packets: (string | string[])[]; readings: Device[]; levels: (number | string)[]; enabled: boolean }
export function PartLevels({ cells, kind, parts }: { cells: Cell[]; kind: string; parts?: Profile["source"]["batteries"] }) {
  return (
    <div className="part-levels">
      {cells.map((cell, i) => (
        <div key={cell.name}>
          <div>
            <strong>{partName(cell.name, kind)}</strong>
            <b>{cellReading(cell)}</b>
          </div>
          <span>
            {!cellUnavailable(cell) && cell.muted && (
              <>
                <MicOff size={14} />
                {t("已静音")}
              </>
            )}
            {!cellUnavailable(cell) && cell.charging && !cell.full && <PlugZap size={14} />}
            {cellReading(cell) !== formatCellStatus(cell) && (trialChargeLabel(cell, parts?.[i]) ?? formatCellStatus(cell))}
          </span>
        </div>
      ))}
    </div>
  )
}
export function ProfileLab({
  back,
  edit,
  initial,
}: {
  back: () => void
  edit: (profile: unknown, packet: string, selection: LabSelection) => void
  initial?: LabSelection
}) {
  const [example, select] = useState<Example>(initial?.example ?? "earbuds")
  const [components, setComponents] = useState<string[]>(initial?.components ?? [])
  const [slots, setSlots] = useState<number[]>(initial?.slots ?? [])
  const [kind, setKind] = useState(initial?.kind ?? "other")
  const custom = example === "custom"
  const [result, setResult] = useState<Result>()
  const [index, setIndex] = useState(initial?.index ?? 0)
  const [error, tell] = useState("")
  const [copied, mark] = useState(false)
  useEffect(() => {
    let current = true
    if (custom && !components.length) return
    const data = custom ? { example, kind, components, slots } : { example }
    call<Result>("profiles", { action: "lab", data })
      .then((r) => {
        if (current) setResult(r)
      })
      .catch((e) => {
        if (current) tell(localizeMessage(e))
      })
    return () => {
      current = false
    }
  }, [example, components, custom, slots, kind])
  const reading = result?.readings[index]
  const frames = result?.packets[index]
  const packet = Array.isArray(frames) ? frames.join("\n") : frames ?? ""
  const last = partName(components.at(-1) ?? "", kind)
  const labels = custom
    ? [t("全部在线"), last + " " + t("离线"), t("已充满")]
    : example === "gamepads"
      ? [t("P2 充电"), t("P2 休眠"), t("P1 零格")]
    : example === "earbuds"
      ? [
          t("右耳充电"),
          t("左耳离线"),
          t("已充满"),
        ]
      : [
          t("仅 TX1 在线"),
          t("双麦在线"),
          t("TX2 电量为零"),
        ]
  labels.push(t("全部离线"))
  return (
    <div className="bh-stack lab">
      <div className="bh-bar">
        <Button variant="ghost" size="sm" onPress={back}>
          <ArrowLeft size={16} />
          {t("返回自动识别")}
        </Button>
      </div>
      <Card className="bh-panel">
        <div>
          <h2>{custom ? buildTitle() : labTitle()}</h2>
          <p>
            {custom
              ? t("选择设备类型，按需添加电池。先用模拟数据试算，再到编辑器选择实际接收器。")
              : t("无需连接设备。用示例报告测试添加流程，切换场景查看每个部件的变化。")}
          </p>
        </div>
        {!custom && (
          <div className="lab-types">
            {(["custom", "gamepads", "earbuds", "dual-mic"] as const).map((key) => {
              const Icon = key === "custom" ? LayoutGrid : key === "gamepads" ? Gamepad2 : key === "earbuds" ? Headphones : Mic
              return (
                <Button
                  key={key}
                  variant="secondary"
                  aria-pressed={example === key}
                  onPress={() => {
                    if (example !== key) {
                      setIndex(0)
                      tell("")
                      setResult(undefined)
                      mark(false)
                      select(key)
                    }
                  }}
                >
                  <Icon size={19} />
                  {key === "custom" ? buildTitle() : key === "gamepads" ? t("双手柄") : key === "earbuds" ? earsTitle() : micsTitle()}
                </Button>
              )
            })}
          </div>
        )}
        {custom && (
          <PartsPicker
            names={components}
            kind={kind}
            onKindChange={(value) => {
              setKind(value)
              setIndex(0)
              tell("")
              setResult(undefined)
              mark(false)
            }}
            onChange={(order) => {
              const used = new Set(order.flatMap((i) => (typeof i === "number" ? [slots[i]] : [])))
              const free = Array.from({ length: partLimit }, (_, i) => i).filter((i) => !used.has(i))
              setSlots(order.map((i) => (typeof i === "number" ? slots[i] : free.shift()!)))
              setComponents(resolveNames(components, order))
              setIndex(0)
              tell("")
              setResult(undefined)
              mark(false)
            }}
          />
        )}
        <Feedback message={error} />
        {result && reading && (
          <>
            <div className="bh-bar lab-steps">
              {labels.map((s, i) =>
                custom && components.length === 1 && i === 1 ? null : (
                  <Button
                    key={i}
                    size="sm"
                    className="max-w-full [overflow-wrap:anywhere]"
                    variant={index === i ? "primary" : "ghost"}
                    aria-pressed={index === i}
                    onPress={() => {
                      setIndex(i)
                      mark(false)
                    }}
                  >
                    {s}
                  </Button>
                ),
              )}
            </div>
            <div aria-live="polite">
              <PartLevels kind={reading.kind} cells={reading.batteries ?? []} parts={result.profile.source.batteries} />
              <div className="lab-lowest">
                {reading.connected && reading.percent >= 0 ? (
                  <>
                    {t("托盘电量")}
                    <strong>{formatReading(reading)}</strong>
                    {partName(
                      reading.batteries?.find((c) => c.online && c.percent === reading.percent &&
                        c.charging === reading.charging && (c.level ?? "") === (reading.level ?? ""))?.name ?? "", reading.kind,
                    )}
                  </>
                ) : (
                  t("没有在线读数，托盘不会显示为 0%。")
                )}
              </div>
            </div>
            <details>
              <summary>
                {t("查看输入报告和解析规则")}
              </summary>
              <p>
                {example === "dual-mic" && index === 0
                  ? t("LARK A2 实测回包，使用示例设备编号。")
                  : t("模拟报告，包含第 0 字节的报告 ID。")}
              </p>
              {example === "gamepads" && <p>{t("两个手柄共用 ID 09。A1 后的计数器会变化，01 和 02 区分手柄。最后一个字节同时记录格数和状态。")}</p>}
              <pre>{packet}</pre>
              <pre>{JSON.stringify(result.profile, null, 2)}</pre>
            </details>
          </>
        )}
      </Card>
      {result && (
        <Card className="bh-panel">
          <h2 className="bh-bar">
            {result.enabled && <Check size={18} />}
            {result.enabled
              ? t("已通过模拟添加测试")
              : t("未通过模拟添加测试")}
          </h2>
          <p>
            {t("已在内存中保存配置、重新加载、试读并验证启用。示例不会加入真实监测。要用于自己的设备，请先在编辑器中选择实际接收器，核对字段并实机试读。")}
          </p>
          <div className="bh-bar">
            <Button
              size="sm"
              onPress={() => {
                const name =
                  kind === "other" ? t("自定义设备") : deviceKinds().find(([id]) => id === kind)?.[1]
                const profile = custom ? { ...result.profile, name } : result.profile
                edit(profile, packet, { example, index, components, kind, slots })
              }}
            >
              <SlidersHorizontal size={15} />
              {t("用此模板编辑")}
              <ChevronRight size={14} />
            </Button>
            <ExportProfile source={() => ({ profile: result.profile })} />
            <Button
              size="sm"
              variant="secondary"
              onPress={() =>
                void copy(JSON.stringify(result.profile, null, 2))
                  .then(() => mark(true))
                  .catch((e) => tell(localizeMessage(e)))
              }
            >
              {copied ? <Check size={15} /> : <Copy size={15} />}
              {copied ? t("已复制") : t("复制配置")}
            </Button>
          </div>
        </Card>
      )}
    </div>
  )
}
