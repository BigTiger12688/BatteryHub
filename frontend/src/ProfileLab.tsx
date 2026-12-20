import { Button, Card } from "@heroui/react"
import {
  ArrowLeft,
  Check,
  ChevronRight,
  Copy,
  Headphones,
  Mic,
  MicOff,
  PlugZap,
  SlidersHorizontal,
} from "lucide-react"
import { useEffect, useState } from "react"
import { call, type Cell, type Device } from "./model"
import { copy } from "./clipboard"
import { localizeMessage, localeCode, t } from "./i18n"
import "./profile-lab.css"

export const say = (zh: string, en: string, tw: string) =>
  localeCode() === "zh-CN" ? zh : localeCode() === "zh-TW" ? tw : en
export const partName = (name: string) =>
  name === "Left" ? t("左耳") : name === "Right" ? t("右耳") : name === "Case" ? t("充电盒") : name
export const earParts = ["Left", "Right", "Case"]
export const micParts = ["TX1", "TX2"]
export const labTitle = () => say("试用示例设备", "Try sample devices", "試用範例裝置")
export const earsTitle = () => say("左右耳与充电盒", "Earbuds and case", "左右耳與充電盒")
export const micsTitle = () => say("双麦克风", "Dual microphones", "雙麥克風")
export type Example = "earbuds" | "dual-mic"
type Result = { profile: unknown; packets: string[]; readings: Device[]; levels: number[]; enabled: boolean }
export function PartLevels({ cells }: { cells: Cell[] }) {
  return (
    <div className="part-levels">
      {cells.map((cell) => (
        <div key={cell.name}>
          <div>
            <strong>{partName(cell.name)}</strong>
            <b>{!cell.online ? t("离线") : cell.percent >= 0 ? cell.percent + "%" : t("在线")}</b>
          </div>
          <span>
            {cell.online && cell.muted && (
              <>
                <MicOff size={14} />
                {t("已静音")}
              </>
            )}
            {cell.online &&
              (cell.full ? (
                t("已充满")
              ) : cell.charging ? (
                <>
                  <PlugZap size={14} />
                  {t("充电中")}
                </>
              ) : !cell.muted ? (
                t("在线")
              ) : null)}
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
  edit: (profile: unknown, packet: string, example: Example, index: number) => void
  initial?: { example: Example; index: number }
}) {
  const [example, select] = useState<Example>(initial?.example ?? "earbuds")
  const [result, setResult] = useState<Result>()
  const [index, setIndex] = useState(initial?.index ?? 0)
  const [error, tell] = useState("")
  const [copied, mark] = useState(false)
  useEffect(() => {
    let current = true
    call<Result>("profiles", { action: "lab", data: { example } })
      .then((r) => {
        if (current) setResult(r)
      })
      .catch((e) => {
        if (current) tell(localizeMessage(e))
      })
    return () => {
      current = false
    }
  }, [example])
  const reading = result?.readings[index]
  const labels =
    example === "earbuds"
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
          <h2>{labTitle()}</h2>
          <p>
            {say(
              "无需连接设备。用示例报告测试添加流程，切换场景查看每个部件的变化。",
              "No device needed. Test setup with sample reports and switch scenarios to see each battery change.",
              "無需連接裝置。用範例報告測試新增流程，切換情境查看每個部件的變化。",
            )}
          </p>
        </div>
        <div className="lab-types">
          {(["earbuds", "dual-mic"] as const).map((key) => {
            const Icon = key === "earbuds" ? Headphones : Mic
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
                {key === "earbuds" ? earsTitle() : micsTitle()}
              </Button>
            )
          })}
        </div>
        {error && (
          <div role="alert" className="bh-message">
            {error}
          </div>
        )}
        {result && reading && (
          <>
            <div className="bh-bar lab-steps">
              {labels.map((s, i) => (
                <Button
                  key={s}
                  size="sm"
                  variant={index === i ? "primary" : "ghost"}
                  aria-pressed={index === i}
                  onPress={() => {
                    setIndex(i)
                    mark(false)
                  }}
                >
                  {s}
                </Button>
              ))}
            </div>
            <div aria-live="polite">
              <PartLevels cells={reading.batteries ?? []} />
              <div className="lab-lowest">
                {reading.connected && result.levels[index] >= 0 ? (
                  <>
                    {say("托盘电量", "Tray level", "系統匣電量")}
                    <strong>{result.levels[index]}%</strong>
                    {partName(
                      reading.batteries?.find((c) => c.online && c.percent === reading.percent)?.name ?? "",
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
              <pre>{result.packets[index]}</pre>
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
            <Button size="sm" onPress={() => edit(result.profile, result.packets[index], example, index)}>
              <SlidersHorizontal size={15} />
              {say("用此模板编辑", "Edit this template", "用此範本編輯")}
              <ChevronRight size={14} />
            </Button>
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
