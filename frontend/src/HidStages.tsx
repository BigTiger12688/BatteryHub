import { Table } from "@heroui/react"
import { motion } from "motion/react"
import { dateLocale, t } from "./i18n"
import type { HidStage, Transport } from "./model"
import { usePlotEntry } from "./useMotion"

const stages = ["directory", "measurement", "other"] as const

// Use the same bounded, allowlisted projection for the UI and support report.
// Keep a missing measurement distinct from a response in less than 1 ms.
export function stageSamples(link: Transport): HidStage[] | undefined {
  if (link.bluetooth || !link.stages?.length) return
  const samples: HidStage[] = []
  for (const stage of stages) {
    const s = link.stages.find(sample => sample.stage === stage)
    if (s) samples.push({
      stage, firstAttempts: s.firstAttempts, firstTimeouts: s.firstTimeouts, firstResponses: s.firstResponses,
      lastFirstResponseMs: s.lastFirstResponseMs, firstReplyExtraMs: s.firstReplyExtraMs, lastDurationMs: s.lastDurationMs,
      lateReplies: s.lateReplies, retries: s.retries, suppressedRetries: s.suppressedRetries,
      gapMs: s.gapMs, trial: s.trial, rollbacks: s.rollbacks,
      activeAttempts: s.activeAttempts, activeTimeouts: s.activeTimeouts,
      idleAttempts: s.idleAttempts, idleTimeouts: s.idleTimeouts,
    })
  }
  return samples.length ? samples : undefined
}

export function HidStages({ samples }: { samples?: HidStage[] }) {
  const entry = usePlotEntry()
  if (!samples?.length) return null
  const names = { directory: t("设备目录"), measurement: t("电量测量"), other: t("其他") }
  const number = new Intl.NumberFormat(dateLocale()).format
  const ratio = (timeouts: number, attempts: number) => attempts ? number(timeouts) + " / " + number(attempts) : "—"
  const ms = (n?: number) => n == null ? "—" : number(n) + " ms"
  const metrics: [string, (s: HidStage) => string][] = [
    [t("首发超时 / 首发次数"), s => ratio(s.firstTimeouts, s.firstAttempts)],
    [t("活动时超时 / 首发次数"), s => ratio(s.activeTimeouts, s.activeAttempts)],
    [t("空闲时超时 / 首发次数"), s => ratio(s.idleTimeouts, s.idleAttempts)],
    [t("首发回复次数"), s => number(s.firstResponses)],
    [t("上次首发回复用时"), s => ms(s.lastFirstResponseMs)],
    [t("首次回复额外等待"), s => ms(s.firstReplyExtraMs)],
    [t("重发前收到的迟到回复"), s => number(s.lateReplies)],
    [t("重试次数"), s => number(s.retries)],
    [t("省去的重试"), s => number(s.suppressedRetries)],
    [t("上次耗时"), s => ms(s.lastDurationMs)],
    [t("命令间隔"), s => ms(s.gapMs)],
    [t("上次试用新时序"), s => s.trial ? t("是") : t("否")],
    [t("自动回退次数"), s => number(s.rollbacks)],
  ]
  const title = t("查询阶段")
  return <motion.div {...entry} data-hid-stages>
    <Table variant="secondary">
      <Table.Content aria-label={title} className="table-fixed">
        <Table.Header>
          <Table.Column className="w-2/5 px-2 py-1.5" isRowHeader>{title}</Table.Column>
          {samples.map(({ stage }) => (
            <Table.Column key={stage} id={stage} className="text-end px-1 py-1.5">{names[stage]}</Table.Column>
          ))}
        </Table.Header>
        <Table.Body>
          {metrics.map(([label, value]) => (
            <Table.Row key={label}>
              <Table.Cell className="px-2 py-1 text-xs text-muted">{label}</Table.Cell>
              {samples.map(s => (
                <Table.Cell key={s.stage} className="px-1 py-1 text-xs text-end font-medium">
                  <bdi dir="ltr">{value(s)}</bdi>
                </Table.Cell>
              ))}
            </Table.Row>
          ))}
        </Table.Body>
      </Table.Content>
    </Table>
  </motion.div>
}
