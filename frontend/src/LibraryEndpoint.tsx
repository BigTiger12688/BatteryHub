import { Input, Label, TextField } from "@heroui/react"
import { useState } from "react"
import { t } from "./i18n"
import { RuleChoice } from "./RuleChoice"
import type { Report } from "./multiProfile"
const hex = (v: number, n = 4) => v.toString(16).toUpperCase().padStart(n, "0")
export function LibraryEndpoint({
  report,
  available,
  disabled,
  change,
}: {
  report: Report
  available: Report[]
  disabled: boolean
  change: (r: Report) => void
}) {
  const [draft, edit] = useState<Record<string, string>>({})
  const field = (key: "usagePage" | "usage" | "reportId" | "length", title: string, width: number) => {
    const dec = key === "length"
    return (
      <TextField
        className="min-w-0"
        isDisabled={disabled}
        value={draft[key] ?? (dec ? (report.length ? String(report.length) : "") : hex(report[key], width))}
        onChange={(value) => {
          if (value.length > width || !(dec ? /^\d*$/ : /^[0-9a-f]*$/i).test(value)) return
          edit({ ...draft, [key]: value.toUpperCase() })
          change({ ...report, [key]: value ? parseInt(value, dec ? 10 : 16) : -1 })
        }}
      >
        <Label>{title}</Label>
        <Input dir="ltr" className="w-full min-w-0 tabular-nums" spellCheck={false} />
      </TextField>
    )
  }
  const key = (r: Report) =>
    [hex(r.usagePage) + ":" + hex(r.usage), r.type, "ID " + hex(r.reportId, 2), r.length + " B"].join(" · ")
  const current = key(report)
  const choices = Array.from(new Set([current, ...available.map(key)]))
  return (
    <div className="grid gap-3 rounded-xl bg-surface-secondary p-4 min-w-0">
      <strong className="text-sm">
        {t("高级设置")} · {report.libraryRule}
      </strong>
      <p className="text-xs leading-5 text-muted">{t("请核对接口、查询和回包位置，必要时补充握手和校验。")}</p>
      {choices.length > 1 && (
        <RuleChoice
          label={t("电量报告")}
          disabled={disabled}
          value={current}
          options={choices.map((x) => [x, x])}
          change={(v) => {
            const r = available.find((r) => key(r) === v)
            if (r) {
              edit({})
              change({ ...r, libraryRule: report.libraryRule })
            }
          }}
        />
      )}
      <div className="grid grid-cols-2 @xl:grid-cols-4 gap-3 items-end">
        {field("usagePage", "Usage Page · HEX", 4)}
        {field("usage", "Usage · HEX", 4)}
        {field("reportId", "Report ID · HEX", 2)}
        {field("length", t("电量报告") + " (B)", 3)}
      </div>
      <RuleChoice
        label={t("电量报告")}
        disabled={disabled}
        value={report.type}
        options={[
          ["input", "HID Input"],
          ["feature", "HID Feature"],
        ]}
        change={(type) => change({ ...report, type: type as Report["type"] })}
      />
    </div>
  )
}
