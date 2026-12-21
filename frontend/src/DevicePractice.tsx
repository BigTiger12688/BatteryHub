import { Button, Card } from "@heroui/react"
import { Check, CircleCheck, CircleX, Keyboard, Mouse } from "lucide-react"
import { t } from "./i18n"
import type { Cell } from "./model"
import { local, type Profile } from "./multiProfile"
import { formatCellStatus, formatReading } from "./reading"

type CaseId = "both" | "mouseOffline" | "keyboardOffline" | "zero" | "keyboardCharge" | "offline"
export type Capture = { action: string; hex: [string, string] }
type Result = { percent?: number; level?: string; charging: boolean; batteries: Cell[] }
export type Exercise = {
  passed: boolean
  cases: { id: CaseId; matched: boolean; expected: Result; actual: Result | null }[]
}

export const practiceTitle = () => local("未知设备挑战", "未知裝置挑戰", "Unknown device challenge")
const caseLabel = (id: CaseId) => ({
  both: local("同时在线", "同時在線", "Both online"),
  mouseOffline: local("鼠标离线", "滑鼠離線", "Mouse offline"),
  keyboardOffline: local("键盘离线", "鍵盤離線", "Keyboard offline"),
  zero: local("键盘 0% 充电", "鍵盤 0% 充電", "Keyboard charging at 0%"),
  keyboardCharge: local("键盘充电", "鍵盤充電", "Keyboard charging"),
  offline: local("全部离线", "全部離線", "Both offline"),
})[id]

function Reading({ value, showLowest }: { value: Result | null; showLowest: boolean }) {
  if (!value) return <strong>{local("未能解析", "無法解析", "Could not decode")}</strong>
  const cells = value.batteries ?? []
  const summary = formatReading({ ...value, percent: value.percent ?? -1 })
  return (
    <div className="min-w-0 tabular-nums">
      {cells.length ? cells.map((cell) => {
        const name = cell.name === "Keyboard" ? t("键盘") : cell.name === "Mouse" ? t("鼠标") : cell.name
        const status = formatCellStatus(cell)
        const readable = cell.online && (!cell.status || ["normal", "charging", "full"].includes(cell.status))
        const level = readable ? formatReading({ ...cell, percent: cell.percent ?? -1 }) : ""
        return (
          <div key={cell.name}>
            <span className="text-muted">{name} </span>
            {level}{(!readable || cell.charging || cell.full) && level !== status && " " + status}
            {cell.muted && " · " + t("已静音")}
          </div>
        )
      }) : null}
      {(!cells.length || showLowest) && <div>
        <span className="text-muted">{local("最低读数", "最低讀數", "Lowest")} </span>
        {summary}{value.charging && " · " + t("充电中")}
      </div>}
    </div>
  )
}

function Cases({ result }: { result: Exercise }) {
  const total = result.cases.length
  const correct = result.cases.filter((item) => item.matched).length
  const expected = local("预期", "預期", "Expected")
  const actual = local("实际", "實際", "Actual")
  return (
    <div className="@container text-[13px] leading-5">
      <div className="mb-1 grid gap-2 @lg:grid-cols-3">
        <strong role="status">
          {result.passed ? local("全部通过", "全部通過", "All passed") : local("需要调整", "需要調整", "Needs changes")}
          {" · "}{correct} / {total}
        </strong>
        <span className="hidden text-muted @lg:block">{expected}</span>
        <span className="hidden text-muted @lg:block">{actual}</span>
      </div>
      <ul>
        {result.cases.map(({ id, matched, expected: target, actual: reading }) => {
          const Icon = matched ? CircleCheck : CircleX
          const showLowest = !!reading && (target.percent !== reading.percent || target.charging !== reading.charging || !!reading.level)
          return (
            <li key={id} className="grid items-center gap-2 border-t border-separator py-2.5 @lg:grid-cols-3">
              <span className="flex min-w-0 items-center gap-2">
                <Icon size={16} className="shrink-0" aria-hidden />
                <span>
                  {caseLabel(id)}
                  {matched ? <span className="sr-only">{local("通过", "通過", "Passed")}</span> :
                    <strong className="block">{local("不符", "不符", "Mismatch")}</strong>}
                </span>
              </span>
              <div className="flex gap-3">
                <span className="shrink-0 text-muted @lg:hidden">{expected}</span>
                <Reading value={target} showLowest={showLowest} />
              </div>
              <div className={"flex gap-3 " + (matched ? "" : "font-semibold")}>
                <span className="shrink-0 text-muted @lg:hidden">{actual}</span>
                <Reading value={reading} showLowest={showLowest} />
              </div>
            </li>
          )
        })}
      </ul>
    </div>
  )
}

function Samples({ captures, actions }: { captures: Capture[]; actions: string[] }) {
  const labels: Record<string, string> = {
    observe: local("观察初始状态", "觀察初始狀態", "Observe baseline"),
    keyboardDrain: local("键盘耗电", "鍵盤耗電", "Drain keyboard"),
    mouseDrain: local("鼠标耗电", "滑鼠耗電", "Drain mouse"),
    keyboardOffline: local("断开键盘", "斷開鍵盤", "Disconnect keyboard"),
    mouseOffline: local("断开鼠标", "斷開滑鼠", "Disconnect mouse"),
    keyboardCharge: local("键盘充电", "鍵盤充電", "Charge keyboard"),
    mouseCharge: local("鼠标充电", "滑鼠充電", "Charge mouse"),
  }
  const observed = new Set(captures.map(({ action }) => action))
  const report = local("报告", "報告", "Report")
  const action = local("操作", "操作", "Action")
  const count = local("采样次数", "取樣次數", "Captures")
  return (
    <details className="@container">
      <summary>
        <span className="font-medium text-foreground">{local("查看采样记录", "查看取樣紀錄", "View captures")}</span>
        <span className="ml-3 tabular-nums" role="status">
          {count} {captures.length} · {action} {observed.size} / {actions.length}
        </span>
      </summary>
      <p>{local(
        "每次都从同一初始状态开始，最多改变一个条件。报告首字节为 ID。",
        "每次都從同一初始狀態開始，最多改變一個條件。報告首位元組為 ID。",
        "Each capture changes at most one condition from the same baseline. The first byte is the report ID.",
      )}</p>
      <div className="mt-2 max-h-96 select-text overflow-y-auto text-xs leading-5">
        <div className="hidden gap-2 pb-1 @2xl:grid @2xl:grid-cols-[0.56fr_1fr_1fr]">
          <span>{action}</span><span>{report} 1</span><span>{report} 2</span>
        </div>
        <ol>
          {captures.map((capture, i) => (
            <li className="grid gap-1 border-t border-separator py-2 text-foreground @2xl:grid-cols-[0.56fr_1fr_1fr] @2xl:gap-2" key={i}>
              <span><span className="mr-2 text-muted tabular-nums">{i + 1}</span>{labels[capture.action] ?? capture.action}</span>
              {capture.hex.map((frame, j) => (
                <div className="min-w-0" key={j}>
                  <span className="mr-2 text-muted @2xl:hidden">{report} {j + 1}</span>
                  <code dir="ltr">{frame}</code>
                </div>
              ))}
            </li>
          ))}
        </ol>
      </div>
    </details>
  )
}

export function DevicePractice({ profile, captures = [], actions = [], exercise, busy, send }: {
  profile: Profile | null
  captures?: Capture[]
  actions?: string[]
  exercise?: Exercise | null
  busy: boolean
  send: (name: string) => void
}) {
  return (
    <Card className="bh-panel">
      <div className="bh-bar">
        <Keyboard size={19} aria-hidden />
        <Mouse size={18} aria-hidden />
        <h2 className="mr-auto">{local("未知键鼠接收器", "未知鍵鼠接收器", "Unknown keyboard and mouse receiver")}</h2>
        {profile && (
          <Button size="sm" isDisabled={busy} onPress={() => send("check")}>
            <Check size={15} />{local("验证配置", "驗證設定", "Check profile")}
          </Button>
        )}
      </div>
      {!profile && !captures.length ? (
        <p>{local(
          "选择一个 AI，让它自己抓包、比对变化，找出键盘和鼠标的电量与状态。提交配置后，用 6 个新场景检验结果。",
          "選擇一個 AI，讓它自行擷取封包、比對變化，找出鍵盤與滑鼠的電量和狀態。提交設定後，用 6 個新情境檢驗結果。",
          "Choose an AI to capture reports and infer battery levels and status for the keyboard and mouse. Six unseen scenarios will test its profile.",
        )}</p>
      ) : !profile ? (
        <p role="status">{local(
          "已收到模拟报告，等待 AI 提交配置。",
          "已收到模擬報告，等待 AI 提交設定。",
          "Simulated reports received. Waiting for the AI to submit a profile.",
        )}</p>
      ) : !exercise ? (
        <p role="status">{local(
          "AI 已提交配置。点击「验证配置」即可检查 6 个新场景。",
          "AI 已提交設定。點選「驗證設定」即可檢查 6 個新情境。",
          "The AI submitted a profile. Select Check profile to test six unseen scenarios.",
        )}</p>
      ) : !exercise.passed && (
        <p>{local(
          "请让 AI 对照未通过的场景和采样记录，修正配置后重新提交。",
          "請讓 AI 比對未通過的情境和取樣紀錄，修正設定後重新提交。",
          "Ask the AI to review the failed scenarios and captures, then correct and resubmit the profile.",
        )}</p>
      )}
      {!!captures.length && <Samples captures={captures} actions={actions} />}
      {profile && <details>
        <summary>{local("查看配置", "查看設定", "View profile")}</summary>
        <pre className="mt-2 max-h-56 select-text overflow-auto whitespace-pre-wrap rounded-lg bg-surface-secondary p-3 text-xs leading-5">{JSON.stringify(profile, null, 2)}</pre>
      </details>}
      {profile && exercise && <Cases result={exercise} />}
    </Card>
  )
}
