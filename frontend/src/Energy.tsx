import { Disclosure, Label, NumberField } from "@heroui/react"
import { RadioTower } from "lucide-react"
import { dateLocale, localeCode, t } from "./i18n"
import type { Device, Energy } from "./model"
import type { PowerPolicy } from "./multiProfile"
import { RuleChoice } from "./RuleChoice"

function direction() {
  return ["ar", "fa", "he"].includes(localeCode()) ? "rtl" : "ltr"
}

export function PowerEditor({ value, change, disabled }: {
  value?: PowerPolicy
  change: (next: PowerPolicy) => void
  disabled: boolean
}) {
  const policy = value ?? { mode: "adaptive", idleIntervalSec: 30 }
  const mode = policy.mode
  const label = t("空闲时的主动查询")
  return (
    <section className="rounded-xl bg-surface-secondary p-4 min-w-0 space-y-2 wrap-anywhere" dir={direction()}>
      <div className="flex flex-wrap gap-3 items-end">
        <div className="min-w-0 flex-1 basis-56 space-y-1">
          <h3 className="text-sm font-medium">{label}</h3>
          <RuleChoice label={label} disabled={disabled} value={mode}
            options={[["adaptive", t("自适应")], ["fixed", t("固定间隔")], ["normal", t("保持常规间隔")]]}
            change={v => {
              if (v === "adaptive" || v === "normal" || v === "fixed") change({ ...policy, mode: v })
            }} />
        </div>
        {mode !== "normal" && (
          <NumberField minValue={3} maxValue={120} step={1} isDisabled={disabled}
            className="min-w-0 basis-40 grow gap-1" value={policy.idleIntervalSec}
            onChange={n => change({ ...policy, idleIntervalSec: Number.isFinite(n) ? n : policy.idleIntervalSec })}>
            <Label className="text-sm font-medium">
              {mode === "adaptive" ? t("最短间隔") : t("固定间隔")} <bdi className="whitespace-nowrap">(<bdi dir="ltr">3–120</bdi> {t("秒")})</bdi>
            </Label>
            <NumberField.Group className="w-full min-w-0">
              <NumberField.DecrementButton />
              <NumberField.Input className="min-w-0 flex-1 tabular-nums" />
              <NumberField.IncrementButton />
            </NumberField.Group>
          </NumberField>
        )}
      </div>
      {mode !== "normal" && <p className="text-xs leading-5 text-muted">
        {mode === "adaptive" && <>{t("读数稳定时，间隔可延长至 120 秒。")} </>}
        {t("仅影响可调度的主动查询。保留更长的原间隔，充电或低电量时恢复常规轮询。")}
      </p>}
    </section>
  )
}

function Comparison({ stats }: { stats: Energy["comparison"] }) {
  const locale = dateLocale()
  const hours = new Intl.NumberFormat(locale, { maximumFractionDigits: 1 })
  const rate = new Intl.NumberFormat(locale, { maximumSignificantDigits: 3 })
  const rows = [
    [t("常规轮询"), stats.normalHours, stats.normalRate],
    [t("减少轮询"), stats.idleHours, stats.idleRate],
  ] as const
  return (
    <section className="pt-3 border-t border-separator space-y-2">
      <div className="flex justify-between gap-1 flex-wrap">
        <strong>{t("原始放电速度")}</strong>
        <span className="text-muted">{t("30 天")}</span>
      </div>
      {rows.map(([title, h, r]) => (
        <div key={title} className="flex flex-wrap gap-x-3 gap-y-1 justify-between">
          <span>{title} · <bdi>{hours.format(h)} {t("小时")}</bdi></span>
          {r == null ? <span className="text-muted">{t("样本不足")}</span>
            : <strong><bdi>{rate.format(r)} {t("百分点/小时")}</bdi></strong>}
        </div>
      ))}
      <p className="text-muted">{t("使用强度也会影响放电速度，差值不能代表节省的电量。")}</p>
    </section>
  )
}

function Activity({ data }: { data: Energy }) {
  const locale = dateLocale()
  const query = data.lastQuery == null ? null : new Date(data.lastQuery * 1000)
  const counts = [
    ["active", t("主动查询")], ["passive", t("设备上报")], ["cached", t("读取缓存")],
    ["failed", t("查询失败")], ["skipped", t("跳过查询")], ["wakeRisk", t("可能唤醒")],
  ] as const
  return (
    <div className="text-xs leading-5 space-y-3 tabular-nums">
      <div className="flex flex-wrap gap-x-3 justify-between text-muted">
        <div className="min-w-0">
          {data.intervalSec != null && <p>
            {data.conserving ? t("减少轮询") : t("常规轮询")} · <bdi>{data.intervalSec.toLocaleString(locale)} {t("秒")}</bdi>
          </p>}
          {data.supplementalMs != null && <p>
            {t("额外查询")} · {data.supplementalPaused ? t("已暂停") : <>
              {t("间隔至少")} <bdi>{(data.supplementalMs / 1000).toLocaleString(locale)} {t("秒")}</bdi>
            </>}
          </p>}
        </div>
        <span className="ms-auto">{t("24 小时")}</span>
      </div>
      <dl className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,110px),1fr))] gap-2">
        {counts.map(([key, label]) => (
          <div key={key} className="rounded-lg bg-surface px-3 py-2 flex flex-col justify-between">
            <dt className="text-muted">{label}</dt>
            <dd className="text-lg font-semibold">{data[key].toLocaleString(locale)}</dd>
          </div>
        ))}
      </dl>
      {query && <div className="flex flex-wrap gap-x-2 justify-between">
        <span>{t("上次查询")}</span>
        <time dateTime={query.toISOString()}>{query.toLocaleString(locale, { dateStyle: "short", timeStyle: "medium" })}</time>
      </div>}
      {data.wakeRisk > 0 && <p className="text-muted">{t("休眠设备在查询后回复，无法确认是否由查询唤醒。")}</p>}
      <Comparison stats={data.comparison} />
    </div>
  )
}

export function EnergyDetails({ energy }: Pick<Device, "energy">) {
  return (
    <Disclosure className="bg-surface-secondary rounded-xl min-w-0 wrap-anywhere" dir={direction()}>
      <Disclosure.Heading>
        <Disclosure.Trigger className="flex w-full items-center gap-2 px-4 py-3 text-start text-sm font-medium">
          <RadioTower size={16} className="shrink-0" aria-hidden />
          {t("通信与节能")}
          <Disclosure.Indicator className="ms-auto shrink-0" />
        </Disclosure.Trigger>
      </Disclosure.Heading>
      <Disclosure.Content>
        <Disclosure.Body className="px-2 pb-2">
          {energy ? <Activity data={energy} /> : <p className="text-xs text-muted">{t("样本不足")}</p>}
        </Disclosure.Body>
      </Disclosure.Content>
    </Disclosure>
  )
}
