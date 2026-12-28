import { ExportProfile } from "./ExportProfile"
import { useLayoutEffect, useMemo, useRef, useState } from "react"
import { RuleDialog, libraryFileId, type NativeRule } from "./RuleDialog"
import { Button, Input, Modal, TextArea } from "@heroui/react"
import { ArrowLeft, Check, Copy, ExternalLink, Trash2, Upload } from "lucide-react"
import { t, localizeMessage } from "./i18n"
import { action, call } from "./model"
import { copy } from "./clipboard"
import type { Profile, Reading } from "./multiProfile"
import { cellName, cellUnavailable, formatReading, cellSummary, stateLabel, trialChargeLabel } from "./reading"
import { ConfirmTaskQuery, hasQuery } from "./ReportPlan"

type Candidate = { profile: Profile; fingerprint: string }
type Readout = { reading: Reading; release: number }
type Sample = {
  result?: Readout
  failure?: string
  references: string[]
  verdict: "match" | "mismatch" | "failed" | "unknown"
}
const api = <T,>(action: string, data: object) => call<T>("profiles", { action, data })
const hex = (n: number) => n.toString(16).padStart(4, "0").toUpperCase()
const pair = (p: Profile) => hex(p.source.vid) + ":" + hex(p.source.pid)
const MAX = 65536
const MAX_SAMPLES = 32
const cellsOf = (r: Reading) => r.batteries?.length ? r.batteries : [{ ...r, online: true }]
export function sampleSummary(reading: Reading, profile: Profile) {
  const { source, kind } = profile
  if (!source.batteries) {
    const value = formatReading(reading)
    const charge = trialChargeLabel(reading, source)
    return charge && charge !== value ? value + " " + charge : value
  }
  return reading.batteries?.map((cell, i) =>
    cellName(cell.name, kind) + " " + cellSummary(cell, source.batteries[i]),
  ).join(" · ") || formatReading(reading)
}
type TrialCell = ReturnType<typeof cellsOf>[number]
// Named readings can omit an empty status code yet still carry independent flags.
const hasValue = (cell?: { online: boolean; status?: string; level?: string; percent: number }) =>
  !!cell && !cellUnavailable(cell) && (!!cell.level || (Number.isInteger(cell.percent) && cell.percent >= 0 && cell.percent <= 100))
const covered = (samples: Sample[], count: number) =>
  samples.length > 0 && samples.every((s) => s.verdict === "match") &&
  Array.from({ length: count }, (_, i) =>
    samples.some((s) => {
      const cell = s.result && cellsOf(s.result.reading)[i]
      return hasValue(cell)
    }),
  ).every(Boolean)

// Parse the owner's observation separately from the decoded value. Only
// canonical units enter a matched report, including translated state names.
function referenceValue(text: string, cell?: TrialCell) {
  const raw = text.normalize("NFKC").trim().replace(/\s+/g, "")
  // A top gauge alone cannot corroborate a claim that charging finished.
  const confirmed = cell && "full" in cell && cell.full && !cellUnavailable(cell)
  const states = ["Empty", "Critical", "Low", "Normal", "Medium", "High", "Full", "Offline", "Sleeping"]
  const translated = (s: string) => s === "Offline" ? t("离线") : s === "Sleeping" ? t("休眠") : stateLabel(s)
  const state = states.find((s) => [s, translated(s), s === "Full" && confirmed ? t("已充满") : undefined].some(
    (label) => label && label.replace(/\s+/g, "").toLowerCase() === raw.toLowerCase(),
  ))
  if (state) return state
  const pct = raw.match(/^[~≈]?(100|[1-9]?\d)%?$/)
  if (pct) return pct[1] + "%"
  const bars = raw.match(/^(100|[1-9]?\d)\/(100|[1-9]\d?)$/)
  return bars && Number(bars[1]) <= Number(bars[2]) ? raw : undefined
}

export function agrees(cell: TrialCell, text: string) {
  const ref = referenceValue(text, cell)
  if (!ref) return false
  if ("status" in cell && cell.status === "sleeping") return ref === "Sleeping"
  if (!cell.online || ("status" in cell && cell.status === "offline")) return ref === "Offline"
  return hasValue(cell) && ref === (cell.level || cell.percent + "%").replace(/^~/, "")
}

function failureCode(error: unknown) {
  const reason = String(error)
  if (reason.includes("超时")) return "timeout"
  if (reason.includes("未找到")) return "not-found"
  if (reason.includes("多个接口")) return "ambiguous"
  if (/设备声明|字段|超出量程/.test(reason)) return "report-mismatch"
  if (/停用|占用|支持|忽略/.test(reason)) return "unavailable"
  if (/在线部件/.test(reason)) return "offline"
  return "read-error"
}
function issueId(value: string) {
  const id = Number(
    value
      .trim()
      .match(
        /^(?:https:\/\/github\.com\/BigTiger12688\/BatteryHub\/issues\/|#)?([1-9]\d{0,9})\/?(?:#issuecomment-\d+)?$/i,
      )?.[1],
  )
  return id <= 0xffffffff ? id : 0
}

// Keep raw reports, HID paths, device names, queries and local errors out of public replies.
function evidence(version: string, issue: number, c: Candidate, samples: Sample[]) {
  return JSON.stringify(
    {
      trial: 1,
      issue,
      version,
      device: pair(c.profile),
      fingerprint: c.fingerprint,
      samples: samples.map(({ result, references, verdict, failure }) => {
        if (!result) return { verdict, failure }
        const { release, reading: r } = result
        const cells = cellsOf(r)
        const refs = references.map((text, i) => referenceValue(text, cells[i]) ?? text.trim())
        return {
          verdict,
          ...(cells.length === 1 ? { reference: refs[0] } : { references: refs }),
          release,
          cells: cells.map((cell) => ({
            value: hasValue(cell) ? cell.level || cell.percent + "%" : null,
            charging: cell.charging,
            online: cell.online,
            ...("muted" in cell && { status: cell.status, full: cell.full, muted: cell.muted }),
          })),
        }
      }),
    },
    null,
    samples.length * (c.profile.source.batteries?.length ?? 1) > 32 ? 0 : 2,
  )
}
export function DeviceTrial({ version, back, close }: { version: string; back: () => void; close: () => void }) {
  const file = useRef<HTMLInputElement>(null)
  const [issueText, issue] = useState("")
  const [raw, setRaw] = useState("")
  const [expected, setExpected] = useState("")
  const [candidate, select] = useState<Candidate>()
  const [native, editRule] = useState<NativeRule>()
  const [installed, showInstalled] = useState(false)
  const libraryId = useMemo(() => libraryFileId(raw), [raw])
  const [samples, record] = useState<Sample[]>([])
  const [busy, work] = useState(false)
  const [review, confirm] = useState(false)
  const [error, warn] = useState("")
  const [copied, mark] = useState(false)
  const [saved, save] = useState(false)
  const locked = useRef(false)
  const id = issueId(issueText)
  const release = samples.find((s) => s.result)?.result?.release
  const current = samples.at(-1)
  const readout = useRef<HTMLDivElement>(null)
  const errorMessage = useRef<HTMLParagraphElement>(null)
  // In a short dialog the action stays visible while the last sample can
  // scroll out of sight. Don't scroll again while the user enters a reference.
  useLayoutEffect(() => {
    const target = error ? errorMessage.current : readout.current
    target?.scrollIntoView({ block: "nearest" })
  }, [current?.result, error])
  const valid = current?.result && cellsOf(current.result.reading).map((cell, i) => agrees(cell, current.references[i]))
  const report = candidate ? evidence(version, id, candidate, samples) : ""
  const matches = covered(samples, candidate?.profile.source.batteries?.length ?? 1)
  async function run(task: () => Promise<void>) {
    if (locked.current) return
    locked.current = true
    work(true)
    warn("")
    try {
      await task()
    } catch (e) {
      warn(localizeMessage(e))
    } finally {
      work(false)
      locked.current = false
    }
  }
  function reset() {
    showInstalled(false)
    select(undefined)
    record([])
    save(false)
    mark(false)
    warn("")
  }
  function read() {
    if (!candidate || (hasQuery(candidate.profile) && !review)) return
    confirm(false)
    void run(async () => {
      mark(false)
      try {
        const result = await api<Readout>("trialRead", {
          ...candidate,
          release,
          confirm: true,
          confirmQuery: review,
        })
        record((old) => [...old, { result, references: cellsOf(result.reading).map(() => ""), verdict: "unknown" }])
      } catch (e) {
        record((old) => [...old, { references: [], verdict: "failed", failure: failureCode(e) }])
        throw e
      }
    })
  }
  function adjust(changes: Partial<Sample>) {
    record((old) => old.map((s, i) => (i === old.length - 1 ? { ...s, ...changes } : s)))
    mark(false)
  }
  const heading = t("试用候选配置")
  if (native) return (
    <RuleDialog
      rule={native}
      close={() => editRule(undefined)}
      done={() => {
        editRule(undefined)
        // An import does not prove a hardware result. Never construct a
        // trial receipt from the rule's contents or a simulated percentage.
        showInstalled(true)
      }}
    />
  )
  return (
    <>
      <Modal.Backdrop
        isOpen
        isDismissable={!busy && !review}
        onOpenChange={(v) => {
          if (!v && !busy && !review) close()
        }}
      >
        <Modal.Container scroll="inside">
          <Modal.Dialog className="device-trial wrap-anywhere sm:max-w-[560px]" dir="auto">
            <Modal.Header>
              <Modal.Heading className="flex items-center gap-2">
                <Button
                  isIconOnly
                  size="sm"
                  variant="ghost"
                  aria-label={t("返回")}
                  isDisabled={busy}
                  onPress={() => (candidate || installed ? reset() : back())}
                >
                  <ArrowLeft size={16} />
                </Button>
                {heading}
              </Modal.Heading>
            </Modal.Header>
            <Modal.Body>
              <div className="grid min-w-0 grid-cols-1 gap-4 text-sm">
                {installed ? (
                  <div role="status" className="grid gap-2">
                    <strong dir="ltr">{libraryId}</strong>
                    <p>{t("规则已保存。请在设备总览中核对实际电量。")}</p>
                  </div>
                ) : !candidate ? (
                  <>
                    <p className="text-sm leading-6 text-muted">
                      {libraryId !== undefined
                        ? t("配置仅保存在本机。添加后，设备连接时将按配置读取电量。")
                        : t("选择维护者在原申请中提供的 JSON，或粘贴内容。试读不会自动保存或启用监测。")}
                    </p>
                    <div>
                      <label className="mb-2 block font-medium" htmlFor="trial-issue">
                        {libraryId !== undefined ? t("申请编号或链接（可选）") : t("申请编号或链接")}
                      </label>
                      <Input
                        id="trial-issue"
                        dir="ltr"
                        className="w-full"
                        value={issueText}
                        placeholder="#123"
                        maxLength={160}
                        disabled={busy}
                        onChange={(e) => {
                          issue(e.target.value)
                          warn("")
                        }}
                      />
                      {issueText && !id ? (
                        <p className="mt-1 text-xs text-muted">
                          https://github.com/BigTiger12688/BatteryHub/issues/123
                        </p>
                      ) : null}
                    </div>
                    <div className="grid gap-2">
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <label htmlFor="trial-json" className="font-medium">
                          {t("配置内容")}
                        </label>
                        <Button
                          size="sm"
                          variant="secondary"
                          isDisabled={busy}
                          onPress={() => file.current?.click()}
                        >
                          <Upload size={15} />
                          {t("选择文件")}
                        </Button>
                      </div>
                      <input
                        ref={file}
                        type="file"
                        accept=".json,application/json"
                        hidden
                        onChange={(e) => {
                          const f = e.target.files?.[0]
                          e.target.value = ""
                          if (f)
                            void run(async () => {
                              setRaw("")
                              setExpected("")
                              if (f.size > MAX) throw Error(t("文件不能超过 64 KiB。"))
                              const hit = f.name.match(/^BatteryHub-(\d+)-([a-f0-9]{16})\.json$/i)
                              if (hit) {
                                issue(hit[1])
                                setExpected(hit[1] + "-" + hit[2].toLowerCase())
                              }
                              setRaw(await f.text())
                            })
                        }}
                      />
                      <TextArea
                        id="trial-json"
                        className="w-full resize-y font-mono text-xs"
                        variant="secondary"
                        dir="ltr"
                        rows={6}
                        spellCheck={false}
                        maxLength={MAX + 1}
                        value={raw}
                        disabled={busy}
                        onChange={(e) => {
                          setRaw(e.target.value)
                          if (!e.target.value) setExpected("")
                          warn("")
                        }}
                      />
                    </div>
                  </>
                ) : (
                  <>
                    <div className="rounded-xl bg-surface-secondary p-3">
                      <div className="flex flex-wrap items-center justify-between gap-2">
                        <strong className="break-all">{candidate.profile.name}</strong>
                        <span dir="ltr">#{id}</span>
                      </div>
                      <p className="mt-1 break-all font-mono text-xs text-muted" dir="ltr">
                        {pair(candidate.profile)} · {candidate.profile.source.type} ·{" "}
                        {candidate.fingerprint.slice(0, 16)}
                      </p>
                    </div>
                    <p className="text-sm leading-5 text-muted">
                      {t("核对型号和接收器。对照厂商读数，再改变电量或充电状态复测。")}
                    </p>
                    {current?.result && (
                      <div className="grid gap-3">
                        <div ref={readout} className="rounded-xl bg-surface-secondary p-3" role="status">
                          <div className="flex flex-wrap justify-between gap-2">
                            <span>
                              {t("实机读数")} · {samples.length}/{MAX_SAMPLES}
                            </span>
                            <strong>{formatReading(current.result.reading)}</strong>
                          </div>
                          {current.result.reading.batteries?.map((cell, i) => (
                            <div key={i} className="mt-1 flex flex-wrap justify-between gap-2">
                              <span className="break-all">{cellName(cell.name, candidate.profile.kind)}</span>
                              <span>
                                {cellSummary(cell, candidate.profile.source.batteries?.[i])}
                              </span>
                            </div>
                          ))}
                          {!candidate.profile.source.batteries && candidate.profile.source.charge && (
                            <p>{trialChargeLabel(current.result.reading, candidate.profile.source)}</p>
                          )}
                        </div>
                        {current.references.map((value, index) => (
                          <div className="grid min-w-0 gap-1.5" key={index}>
                            <label htmlFor={"trial-ref-" + index} className="wrap-anywhere">
                              {t("参考电量")}{current.references.length > 1 && " · " + cellName(candidate.profile.source.batteries?.[index]?.name ?? "", candidate.profile.kind)}
                            </label>
                            <Input
                              id={"trial-ref-" + index}
                              value={value}
                              maxLength={100}
                              aria-invalid={!!value.trim() && !valid?.[index]}
                              aria-describedby={value.trim() && !valid?.[index] ? "trial-check-" + index : undefined}
                              className="w-full"
                              disabled={busy}
                              placeholder={"72% · 3/4 · " + t("电量低") + " · " + t("离线")}
                              onChange={(e) => adjust({
                                references: current.references.map((r, i) => i === index ? e.target.value : r),
                                verdict: "unknown",
                              })}
                            />
                            {value.trim() && !valid?.[index] && (
                              <span id={"trial-check-" + index} className="text-xs font-medium" role="status">
                                {t("参考电量")} · {t("不一致")}
                              </span>
                            )}
                          </div>
                        ))}
                        <div className="flex flex-wrap gap-2">
                          {(["match", "mismatch"] as const).map((v) => (
                            <Button
                              key={v}
                              size="sm"
                              variant={current.verdict === v ? "primary" : "secondary"}
                              aria-pressed={current.verdict === v}
                              isDisabled={busy || (v === "match" && !valid?.every(Boolean))}
                              onPress={() => adjust({ verdict: current.verdict === v ? "unknown" : v })}
                            >
                              {current.verdict === v && <Check size={14} />}
                              {v === "match" ? t("一致") : t("不一致")}
                            </Button>
                          ))}
                        </div>
                      </div>
                    )}
                    {samples.length > 0 && (
                      <>
                        <details>
                          <summary className="cursor-pointer font-medium">
                            {t("测试反馈")} · {samples.length}/{MAX_SAMPLES}
                          </summary>
                          <ol className="mt-2 grid gap-2">
                            {samples.map((s, i) => (
                              <li key={i} className="flex flex-wrap items-center gap-2 break-words text-xs">
                                <strong>#{i + 1}</strong>
                                <span>{s.result ? sampleSummary(s.result.reading, candidate.profile) : s.failure}</span>
                                <span className="min-w-0 flex-1 break-all">{s.references.join(" · ")}</span>
                                <span>
                                  {s.verdict === "match" ? t("一致") : s.verdict === "mismatch" ? t("不一致") : ""}
                                </span>
                                <Button
                                  isIconOnly
                                  size="sm"
                                  variant="ghost"
                                  isDisabled={busy}
                                  aria-label={t("确认删除") + " #" + (i + 1)}
                                  onPress={() => {
                                    record(samples.filter((_, n) => n !== i))
                                    warn("")
                                    mark(false)
                                  }}
                                >
                                  <Trash2 size={14} />
                                </Button>
                              </li>
                            ))}
                          </ol>
                          <pre
                            dir="ltr"
                            className="mt-2 max-h-40 select-text overflow-auto whitespace-pre-wrap break-all rounded-xl bg-surface-secondary p-3 text-xs"
                          >
                            {report}
                          </pre>
                        </details>
                        <p className="text-xs leading-5 text-muted">
                          {t("检查反馈后，复制并粘贴到原申请。请勿填写个人信息。")}
                        </p>
                        {saved && <p role="status">{t("已保存为停用状态。测试成功后即可启用。")}</p>}
                      </>
                    )}
                  </>
                )}
                {error && (
                  <p ref={errorMessage} role="alert" className="break-words text-sm">
                    {error}
                  </p>
                )}
              </div>
            </Modal.Body>
            <Modal.Footer className="flex-wrap gap-2">
              <Button size="sm" variant="ghost" isDisabled={busy} onPress={close}>
                {t("关闭")}
              </Button>
              {installed ? (
                id > 0 && <Button
                  size="sm"
                  className="h-auto min-h-8 max-w-full whitespace-normal py-1.5"
                  isDisabled={busy}
                  onPress={() => void run(async () => { await action("requestFeedback", { issue: id }) })}
                >
                  {t("回到原申请反馈结果")}<ExternalLink size={14} />
                </Button>
              ) : !candidate ? (
                <Button
                  size="sm"
                  isDisabled={busy || (libraryId === undefined && !id) || !raw.trim()}
                  onPress={() =>
                    void run(async () => {
                      if (libraryId !== undefined) {
                        editRule(await api<NativeRule>("rulePreview", { rule: libraryId, json: raw }))
                        return
                      }
                      const checked = await api<Candidate>("trialProfile", { json: raw })
                      if (expected && expected !== id + "-" + checked.fingerprint.slice(0, 16))
                        throw Error(t("设备或规则已变化，请重新测试"))
                      select(checked)
                    })
                  }
                >
                  {libraryId !== undefined ? t("打开配置") : t("验证并导入")}
                </Button>
              ) : (
                <>
                  <ExportProfile disabled={busy} source={() => ({ profile: candidate.profile })} />
                  {matches && !saved && (
                    <Button
                      size="sm"
                      variant="secondary"
                      isDisabled={busy}
                      onPress={() =>
                        void run(async () => {
                          await api("save", { profile: candidate.profile })
                          save(true)
                        })
                      }
                    >
                      {t("仅保存")}
                    </Button>
                  )}
                  {samples.length > 0 && (
                    <Button
                      size="sm"
                      variant="secondary"
                      isDisabled={busy}
                      onPress={() =>
                        void run(async () => {
                          await copy("```json\n" + report + "\n```")
                          mark(true)
                          await action("requestFeedback", { issue: id })
                        })
                      }
                    >
                      {copied ? <Check size={14} /> : <Copy size={14} />}
                      {copied ? t("已复制") : t("复制并打开申请")}
                      <ExternalLink size={13} />
                    </Button>
                  )}
                  <Button
                    size="sm"
                    isDisabled={busy || samples.length >= MAX_SAMPLES}
                    onPress={() => (hasQuery(candidate.profile) ? confirm(true) : read())}
                  >
                    {hasQuery(candidate.profile) ? t("核对查询并试读") : t("读取一次")}
                  </Button>
                </>
              )}
            </Modal.Footer>
          </Modal.Dialog>
        </Modal.Container>
      </Modal.Backdrop>
      {review && candidate && (
        <ConfirmTaskQuery
          profile={candidate.profile}
          enable={false}
          busy={busy}
          cancel={() => confirm(false)}
          proceed={read}
        />
      )}
    </>
  )
}
