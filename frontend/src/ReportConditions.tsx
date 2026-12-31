import { Button, Input } from "@heroui/react"
import { motion } from "motion/react"
import { t } from "./i18n"
import { effect } from "./interfaceMotion"
import { usePlotEntry } from "./useMotion"

type Test = number[]

export function Numeric({
  label,
  value,
  change,
  min = 0,
  max = 255,
  optional = false,
  feedback = false,
  constraint,
}: {
  label: string
  value: number | null
  change: (v: number) => void
  min?: number
  max?: number
  optional?: boolean
  feedback?: boolean
  constraint?: string
}) {
  return (
    <label className="flex min-w-0 flex-col justify-end gap-1 text-xs text-muted wrap-anywhere">
      {label}
      <Input
        dir="ltr"
        className="text-foreground tabular-nums w-full min-w-0"
        type="number"
        ref={constraint == null ? undefined : el => { el?.setCustomValidity(constraint) }}
        value={value == null || Number.isNaN(value) ? "" : value}
        min={min}
        max={max}
        step={1}
        required={!optional}
        placeholder={optional ? "—" : undefined}
        onChange={(e) => {
          if (feedback) effect(e.currentTarget, {opacity: [.7, 1]}, .15)
          change(e.target.value === "" ? Number.NaN : Number(e.target.value))
        }}
      />
    </label>
  )
}
export function Conditions({
  name,
  tests,
  length,
  change,
  invert,
  link,
}: {
  name: string
  tests: Test[]
  length: number
  change: (v: Test[]) => void
  invert?: boolean
  link?: { percent: number; mask: number }
}) {
  const entry = usePlotEntry()
  const fields = (
    <>
      {tests.map((test, i) => {
        const values = [test[0], test[1], test[2] ?? test[1], test[3] ?? 255]
        // The charge bit can share the online byte, but not its bits. Recheck
        // on changes to either field, including edits to the enclosing frame.
        const maskError = link && values[0] === link.percent && (values[3] & link.mask) !== 0
          ? t("掩码") + " & " + link.mask + " = 0" : ""
        return (
          <motion.div key={i} {...(link && entry)} className="flex items-end gap-1 mt-2">
            <div className="grid grid-cols-2 sm:grid-cols-4 gap-2 flex-1 min-w-0">
              {values.map((v, j) => (
                <Numeric
                  key={j}
                  label={
                    [t("字节位置"), t("最小值"), t("最大值"), t("掩码")][j] +
                    (invert && i === tests.length - 1 && j === 1 ? " ≠" : "")
                  }
                  value={v}
                  constraint={link && j === 3 ? maskError : undefined}
                  feedback={link && !!entry}
                  max={j ? 255 : length - 1}
                  min={j === 3 ? 1 : link && j === 2 && Number.isFinite(values[1]) ? values[1] : 0}
                  change={(n) => {
                    values[j] = n
                    change(tests.map((t, k) => (k === i ? values : t)))
                  }}
                />
              ))}
            </div>
            <Button
              type="button"
              isIconOnly
              size="sm"
              variant="ghost"
              aria-label={t("删除")}
              // Removing the inverted last test would invert its predecessor.
              isDisabled={link
                ? invert && tests.length > 1 && i === tests.length - 1
                : invert || (name === t("匹配条件") && tests.length === 1)}
              onPress={() => change(tests.filter((_, k) => k !== i))}
            >
              −
            </Button>
          </motion.div>
        )
      })}
      {(!invert || (link && !tests.length)) && (
        <Button
          type="button"
          className="mt-2"
          size="sm"
          variant="secondary"
          isDisabled={tests.length >= 32}
          onPress={() => change([...tests, [link ? Number.NaN : 0, 1]])}
        >
          + {name}
        </Button>
      )}
    </>
  )
  if (link) return (
    <motion.div {...entry} className="col-span-full min-w-0" data-link-charge>
      <p className="text-xs font-medium">{t("解析充电状态")} · charging</p>
      {fields}
    </motion.div>
  )
  return (
    <details className="rounded-xl bg-surface p-3">
      <summary className="cursor-pointer text-sm font-medium">
        {name} · {tests.length}
      </summary>
      {fields}
    </details>
  )
}
