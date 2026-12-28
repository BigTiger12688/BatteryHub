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
import { PartsPicker, say, buildTitle, deviceKinds, partName, partLimit, resolveNames } from "./PartsPicker"
import { localizeMessage, t } from "./i18n"
import "./profile-lab.css"

export const labTitle = () => say("试用示例设备", "Try sample devices", "試用範例裝置")
export const earsTitle = () => say("左右耳与充电盒", "Earbuds and case", "左右耳與充電盒")
export const micsTitle = () => say("双麦克风", "Dual microphones", "雙麥克風")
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
    ? [say("全部在线", "All online", "全部在線"), last + " " + t("离线"), t("已充满")]
    : example === "gamepads"
      ? [say("P2 充电", "P2 charging", "P2 充電"), say("P2 休眠", "P2 sleeping", "P2 休眠"), say("P1 零格", "P1 empty", "P1 零格")]
    : example === "earbuds"
      ? [
          say("右耳充电", "Right charging", "右耳充電"),
          say("左耳离线", "Left offline", "左耳離線"),
          t("已充满"),
        ]
      : [
          say("仅 TX1 在线", "TX1 only", "僅 TX1 在線"),
          say("双麦在线", "Both online", "雙麥在線"),
          say("TX2 电量为零", "TX2 at 0%", "TX2 電量為零"),
        ]
  labels.push(say("全部离线", "All offline", "全部離線"))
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
              ? say(
                  "选择设备类型，按需添加电池。先用模拟数据试算，再到编辑器选择实际接收器。",
                  "Choose a device type and add its batteries. Try sample readings, then select your receiver in the editor.",
                  "選擇裝置類型，按需新增電池。先用模擬資料試算，再到編輯器選擇實際接收器。",
                )
              : say(
                  "无需连接设备。用示例报告测试添加流程，切换场景查看每个部件的变化。",
                  "No device needed. Test setup with sample reports and switch scenarios to see each battery change.",
                  "無需連接裝置。用範例報告測試新增流程，切換情境查看每個部件的變化。",
                )}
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
                  {key === "custom" ? buildTitle() : key === "gamepads" ? say("双手柄", "Paired gamepads", "雙手把") : key === "earbuds" ? earsTitle() : micsTitle()}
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
                    {say("托盘电量", "Tray level", "系統匣電量")}
                    <strong>{formatReading(reading)}</strong>
                    {partName(
                      reading.batteries?.find((c) => c.online && c.percent === reading.percent &&
                        c.charging === reading.charging && (c.level ?? "") === (reading.level ?? ""))?.name ?? "", reading.kind,
                    )}
                  </>
                ) : (
                  say(
                    "没有在线读数，托盘不会显示为 0%。",
                    "No live reading. The tray won’t show a false 0%.",
                    "沒有在線讀數，系統匣不會顯示為 0%。",
                  )
                )}
              </div>
            </div>
            <details>
              <summary>
                {say("查看输入报告和解析规则", "Inspect report and profile", "查看輸入報告和解析規則")}
              </summary>
              <p>
                {example === "dual-mic" && index === 0
                  ? say(
                      "LARK A2 实测回包，使用示例设备编号。",
                      "Captured LARK A2 response with example device IDs.",
                      "LARK A2 實測回包，使用範例裝置編號。",
                    )
                  : say(
                      "模拟报告，包含第 0 字节的报告 ID。",
                      "Synthetic report including the report ID at byte zero.",
                      "模擬報告，包含第 0 位元組的報告 ID。",
                    )}
              </p>
              {example === "gamepads" && <p>{say(
                "两个手柄共用 ID 09。A1 后的计数器会变化，01 和 02 区分手柄。最后一个字节同时记录格数和状态。",
                "Both pads use ID 09. A counter follows A1, then 01 or 02 selects the pad. The last byte carries both bars and status.",
                "兩支手把共用 ID 09。A1 後的計數器會變化，01 和 02 區分手把。最後一個位元組同時記錄格數和狀態。",
              )}</p>}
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
              ? say("已通过模拟添加测试", "Simulated setup passed", "已通過模擬新增測試")
              : say("未通过模拟添加测试", "Simulated setup failed", "未通過模擬新增測試")}
          </h2>
          <p>
            {say(
              "已在内存中保存配置、重新加载、试读并验证启用。示例不会加入真实监测。要用于自己的设备，请先在编辑器中选择实际接收器，核对字段并实机试读。",
              "Saved, reloaded and tested in memory. Samples stay out of live monitoring. To use a template, select your receiver in the editor, check the fields and test a live reading.",
              "已在記憶體中儲存設定、重新載入、試讀並驗證啟用。範例不會加入實際監測。要用於自己的裝置，請先在編輯器選擇實際接收器，核對欄位並實機試讀。",
            )}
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
              {say("用此模板编辑", "Edit this template", "用此範本編輯")}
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
              {copied ? say("已复制", "Copied", "已複製") : t("复制配置")}
            </Button>
          </div>
        </Card>
      )}
    </div>
  )
}
