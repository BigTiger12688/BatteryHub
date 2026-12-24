import { Radio } from "lucide-react"
import { dateLocale, localeCode, t } from "./i18n"
import type { Reception } from "./model"
import { cellName } from "./reading"

const states: Record<Reception["state"], string> = {
  missing: "未检测到 AAP 驱动",
  busy: "通道被占用",
  unavailable: "通道不可用",
  waiting: "等待读数",
  listening: "正在监听",
  received: "已收到读数",
  disconnected: "未连接",
}

function Source({ source, at }: { source: string; at: number }) {
  const date = new Date(at * 1000)
  return <span className="inline-flex flex-wrap gap-x-2 tabular-nums">
    <bdi dir="ltr">{source}</bdi>
    <time className="text-muted" dateTime={date.toISOString()} title={date.toLocaleString(dateLocale())}>
      {date.toLocaleString(dateLocale(), { month: "short", day: "numeric",
        hour: "2-digit", minute: "2-digit", second: "2-digit", hour12: false })}
    </time>
  </span>
}

export function ReceptionInfo({ data, kind, part }: { data: Reception; kind: string; part?: string }) {
  const samples = data.samples.filter((s) => part == null || s.name === part)
  const warning = ["missing", "busy", "unavailable"].includes(data.state)
  return <section className="rounded-xl bg-surface-secondary px-4 py-3 text-xs wrap-anywhere"
    dir={["ar", "fa", "he"].includes(localeCode()) ? "rtl" : "ltr"}>
    <div className="flex flex-wrap justify-between items-center gap-x-3 gap-y-1">
      <strong className="inline-flex items-center gap-2 text-sm"><Radio size={15} aria-hidden />{t("读数来源")}</strong>
      <span className={warning ? "text-warning-soft-foreground" : "text-muted"}>
        {data.bridge && <><bdi dir="ltr">{data.bridge}</bdi> · </>}
        {t(states[data.state] ?? "未知")}
      </span>
    </div>
    {samples.map((s) => (
      <div className="mt-2 border-t border-separator pt-2 space-y-1" key={s.name}>
        <div className="flex flex-wrap justify-between gap-x-3 gap-y-1">
          <strong>{s.name ? cellName(s.name, kind) : t("电池")}</strong>
          <Source source={s.source} at={s.at} />
        </div>
        <div className="flex flex-wrap justify-between gap-x-3 text-muted">
          <span>{t("电量步长")}</span>
          <bdi>{s.step == null ? t("未知") : s.step.toLocaleString(dateLocale()) + "%"}</bdi>
        </div>
        {((s.statusAt != null && s.statusAt !== s.at) || (s.statusSource && s.statusSource !== s.source)) &&
          <div className="flex flex-wrap justify-between gap-x-3 gap-y-1">
            <span>{t("充电状态")}</span>
            <Source source={s.statusSource ?? s.source} at={s.statusAt ?? s.at} />
          </div>}
      </div>
    ))}
    {part != null && !samples.length && data.samples.length > 0 &&
      <p className="mt-2 text-muted">{cellName(part, kind)} · {t("暂无读数")}</p>}
  </section>
}
