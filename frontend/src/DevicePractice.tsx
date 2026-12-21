import { Button, Card } from "@heroui/react"
import { Check, CircleCheck, CircleX, Keyboard, Mouse } from "lucide-react"
import { t } from "./i18n"
import type { Cell } from "./model"
import { local, type Profile } from "./multiProfile"
import { formatCellStatus, formatReading } from "./reading"

type CaseId = "both" | "mouseOffline" | "zero" | "offline"
type Result = { percent?: number; level?: string; charging: boolean; batteries: Cell[] }
export type Exercise = {
  passed: boolean
  cases: { id: CaseId; matched: boolean; expected: Result; actual: Result | null }[]
}

export const practiceTitle = () => local("无硬件练习", "無硬體練習", "Practice without hardware")
const caseLabel = (id: CaseId) => ({
  both: local("同时在线", "同時在線", "Both online"),
  mouseOffline: local("鼠标离线", "滑鼠離線", "Mouse offline"),
  zero: local("零电量充电", "零電量充電", "Charging at 0%"),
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

export function DevicePractice({ profile, protocol, exercise, busy, send }: {
  profile: Profile | null
  protocol?: string
  exercise?: Exercise | null
  busy: boolean
  send: (name: string) => void
}) {
  return (
    <Card className="bh-panel">
      <div className="bh-bar">
        <Keyboard size={19} aria-hidden />
        <Mouse size={18} aria-hidden />
        <h2 className="mr-auto">{local("模拟键鼠接收器", "模擬鍵鼠接收器", "Simulated keyboard and mouse receiver")}</h2>
        {(!profile || exercise?.passed === false) && (
          <Button size="sm" variant={profile ? "secondary" : "primary"} isDisabled={busy} onPress={() => send("solution")}>
            {local("载入参考规则", "載入參考規則", "Load reference rule")}
          </Button>
        )}
        {profile && (
          <Button size="sm" isDisabled={busy} onPress={() => send("check")}>
            <Check size={15} />{local("验证配置", "驗證設定", "Check profile")}
          </Button>
        )}
      </div>
      {!profile ? (
        <p>{local(
          "电量和状态分在两份报告里。先载入参考规则，或让下方的 AI 编写配置，再用四组样本验证。参考规则无需 API Key。",
          "電量和狀態分在兩份報告裡。先載入參考規則，或讓下方的 AI 編寫設定，再用四組樣本驗證。參考規則無需 API Key。",
          "Battery levels and status come from two reports. Load the reference rule or ask AI below to create one, then check four samples. The reference rule needs no API key.",
        )}</p>
      ) : !exercise && (
        <p role="status">{local(
          "配置已就绪。点击「验证配置」，核对在线、离线和零电量时的读数。",
          "設定已就緒。點選「驗證設定」，核對在線、離線與零電量時的讀數。",
          "Profile ready. Select Check profile to verify online, offline and zero-battery readings.",
        )}</p>
      )}
      {protocol && <details>
        <summary>{local("查看协议与样本", "查看協定與樣本", "View protocol and samples")}</summary>
        <pre className="mt-2 max-h-56 select-text overflow-auto whitespace-pre-wrap rounded-lg bg-surface-secondary p-3 text-xs leading-5">{protocol}</pre>
      </details>}
      {profile && <details>
        <summary>{local("查看配置", "查看設定", "View profile")}</summary>
        <pre className="mt-2 max-h-56 select-text overflow-auto whitespace-pre-wrap rounded-lg bg-surface-secondary p-3 text-xs leading-5">{JSON.stringify(profile, null, 2)}</pre>
      </details>}
      {profile && exercise && <Cases result={exercise} />}
    </Card>
  )
}
