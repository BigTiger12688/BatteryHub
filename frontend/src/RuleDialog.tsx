import { useEffect, useRef, useState } from "react"
import { flushSync } from "react-dom"
import { Button, Input, Label, Modal, TextField } from "@heroui/react"
import { call } from "./model"
import { localizeMessage, t } from "./i18n"
import { ConfirmAction, Feedback } from "./Feedback"
import { ExportProfile } from "./ExportProfile"
import { IconPicker } from "./ProfileEditor"
import { RuleChoice } from "./RuleChoice"
import { SlidersHorizontal } from "lucide-react"
import { ByteInput, FlowEditor, type Flow } from "./FlowEditor"
import { ProtocolEditor } from "./ProtocolEditor"
import { libraryDraft } from "./libraryDraft"
import type { PowerPolicy, Profile } from "./multiProfile"
import { PowerEditor } from "./Energy"
type Test = number[]
export type Frame = {
  exact?: boolean
  length: number
  percent: number
  mask: number
  label?: string
  voltage?: number[]
  when: Test[]
  charging: Test[]
  low?: Test[]
  full?: Test[]
  online: Test[]
  muted: Test[]
  invertLast?: boolean
}
type Template = {
  transport?: {
    type: "input" | "feature"
    id: number
    length: number
    shift: number
    output?: number
    chargeReport?: string
    echoEnd?: number
  }
  collection: string
  request: number[]
  frames: Frame[]
}
import {CalibrationEditor, type Calibration} from "./Calibration"
type Settings = {
  calibration?: Calibration
  flows?: Flow[]
  reports: string[]
  transactions: number[]
  graceSec: number | null
  sampleSeconds: number | null
  stepPercent: number | null
  chargeSignal: boolean | null
  intervalSec: number | null
  timeoutMs: number | null
  rawMax: number | null
  chargingValue: number | null
}
export type FileRule = { powerPolicy?: PowerPolicy; config: Settings; templates: Record<string, Template>; source: unknown }
function queryChannel(engine: string, file: FileRule) {
  if (engine !== "Windows" || file.config.flows?.some(({ system }) => system?.transport === "hidUsage")) return "hid"
  return file.config.flows?.some(({ system }) =>
    system && ["gatt", "batteryService", "rfcomm", "accessory"].includes(system.transport)
  ) ? "bluetooth" : "system"
}
const hex = (n: number) => n.toString(16).toUpperCase().padStart(2, "0")
function Numeric({
  label,
  value,
  change,
  min = 0,
  max = 255,
  optional = false,
}: {
  label: string
  value: number | null
  change: (v: number) => void
  min?: number
  max?: number
  optional?: boolean
}) {
  return (
    <label className="flex min-w-0 flex-col justify-end gap-1 text-xs text-muted wrap-anywhere">
      {label}
      <Input
        dir="ltr"
        className="text-foreground tabular-nums w-full min-w-0"
        type="number"
        value={value == null || Number.isNaN(value) ? "" : value}
        min={min}
        max={max}
        step={1}
        required={!optional}
        placeholder={optional ? "—" : undefined}
        onChange={(e) => change(e.target.value === "" ? Number.NaN : Number(e.target.value))}
      />
    </label>
  )
}
function Conditions({
  name,
  tests,
  length,
  change,
  invert,
}: {
  name: string
  tests: Test[]
  length: number
  change: (v: Test[]) => void
  invert?: boolean
}) {
  return (
    <details className="rounded-xl bg-surface p-3">
      <summary className="cursor-pointer text-sm font-medium">
        {name} · {tests.length}
      </summary>
      {tests.map((test, i) => {
        const values = [test[0], test[1], test[2] ?? test[1], test[3] ?? 255]
        return (
          <div key={i} className="flex items-end gap-1 mt-2">
            <div className="grid grid-cols-2 sm:grid-cols-4 gap-2 flex-1">
              {values.map((v, j) => (
                <Numeric
                  key={j}
                  label={
                    [t("字节位置"), t("最小值"), t("最大值"), t("掩码")][j] +
                    (invert && i === tests.length - 1 && j === 1 ? " ≠" : "")
                  }
                  value={v}
                  max={j ? 255 : length - 1}
                  min={j === 3 ? 1 : 0}
                  change={(n) => {
                    values[j] = n
                    change(tests.map((t, k) => (k === i ? values : t)))
                  }}
                />
              ))}
            </div>
            <Button
              isIconOnly
              size="sm"
              variant="ghost"
              aria-label={t("删除")}
              isDisabled={invert || (name === t("匹配条件") && tests.length === 1)}
              onPress={() => change(tests.filter((_, k) => k !== i))}
            >
              −
            </Button>
          </div>
        )
      })}
      {!invert && (
        <Button
          className="mt-2"
          size="sm"
          variant="secondary"
          isDisabled={tests.length >= 32}
          onPress={() => change([...tests, [0, 1]])}
        >
          + {name}
        </Button>
      )}
    </details>
  )
}
type ParameterProps = { file: FileRule; change: (next: FileRule) => void }
function Parameters({ file, change }: ParameterProps) {
  const c = file.config
  const set = (patch: Partial<Settings>) => change({ ...file, config: { ...c, ...patch } })
  const names = Object.keys(file.templates)
  const number = (key: keyof Settings, label: string, min: number, max: number, optional = true) => (
    <Numeric
      label={label}
      value={c[key] as number | null}
      min={min}
      max={max}
      optional={optional}
      change={(v) => set({ [key]: Number.isNaN(v) ? null : v })}
    />
  )
  return (
    <>
      <div className="flex flex-col gap-3 rounded-2xl bg-surface-secondary p-4">
        <strong className="text-sm">{t("电量参数")}</strong>
        <div className="grid grid-cols-2 gap-3">
          {number("sampleSeconds", t("采样间隔") + " (s)", 1, 1799)}
          {number("stepPercent", t("电量步长") + " (%)", 1, 50)}
          {number("graceSec", t("缓存时长") + " (s)", 0, 86400)}
          <div className="min-w-0 flex flex-col justify-end gap-1">
            <span className="text-xs text-muted">{t("解析充电状态")}</span>
            <RuleChoice
              label={t("解析充电状态")}
              value={c.chargeSignal == null ? "auto" : String(c.chargeSignal)}
              options={[
                ["auto", t("自动学习")],
                ["true", t("已启用")],
                ["false", t("已停用")],
              ]}
              change={(v) => set({ chargeSignal: v === "auto" ? null : v === "true" })}
            />
          </div>
          {c.intervalSec != null && number("intervalSec", t("读取间隔（秒）"), 1, 3600, false)}
          {names.some((k) => !["Slots", "Push", "Core"].includes(k)) &&
            number("timeoutMs", t("响应超时") + " (ms)", 50, 5000)}
          {c.rawMax != null && number("rawMax", t("原始电量") + " · " + t("最大值"), 1, 255, false)}
          {c.chargingValue != null && number("chargingValue", t("充电中"), 0, 255, false)}
        </div>
        <p className="text-xs text-muted leading-5">
          {t("采样间隔和步长用于辅助学习。缓存时长决定读取失败后保留上次电量的时间。")}
        </p>
        {c.transactions.length > 0 && (
          <div dir="ltr" className="text-xs text-muted">
            HID · TID {c.transactions.map(hex).join(" → ")}
          </div>
        )}
      </div>
      <CalibrationEditor base={(file.source as {curve?:number[]})?.curve} value={c.calibration} change={calibration=>set({calibration})} />
    </>
  )
}

function ProtocolParameters({ file, change }: ParameterProps) {
  const c = file.config
  const set = (patch: Partial<Settings>) => change({ ...file, config: { ...c, ...patch } })
  const names = Object.keys(file.templates)
  return (
    <>
      <ProtocolEditor
        data={c}
        keys={["endpoints", "wireless", "radio", "notification", "transactions"]}
        change={set}
      />
      {c.flows && <FlowEditor flows={c.flows} change={(flows) => set({ flows })} />}
      {names.map((key) => {
        const w = file.templates[key]
        function parts(frames: Frame[]) {
          change({ ...file, templates: { ...file.templates, [key]: { ...w, frames } } })
        }
        function update(i: number, patch: Partial<Frame>) {
          change({
            ...file,
            templates: {
              ...file.templates,
              [key]: { ...w, frames: w.frames.map((v, k) => (k === i ? { ...v, ...patch } : v)) },
            },
          })
        }
        return (
          <section key={key} className="bg-surface-secondary p-4 flex flex-col gap-3 rounded-2xl">
            <div className="flex flex-wrap justify-between gap-2">
              <strong className="text-sm">
                {t("电量报告")} · {key}
              </strong>
              <span dir="ltr" className="text-xs text-muted">
                {w.collection}
              </span>
            </div>
            {!!w.request.length && (
              <ByteInput
                value={w.request}
                change={(request) =>
                  change({ ...file, templates: { ...file.templates, [key]: { ...w, request } } })
                }
              />
            )}
            {w.frames.map((frame, i) => (
              <div key={i} className="flex flex-col gap-3 border-t border-separator pt-3">
                {frame.label != null ? (
                  <TextField
                    value={frame.label}
                    onChange={(label) => update(i, { label })}
                    isRequired
                    maxLength={40}
                  >
                    <Label>{t("部件名称")}</Label>
                    <Input />
                  </TextField>
                ) : (
                  <span dir="ltr" className="text-xs font-medium">
                    #{i + 1} · {frame.length} B
                  </span>
                )}
                {frame.label != null && (
                  <div className="flex flex-wrap gap-2 justify-end">
                    <Button
                      type="button"
                      size="sm"
                      variant="secondary"
                      isDisabled={w.frames.length >= 24}
                      onPress={() =>
                        parts([
                          ...w.frames,
                          { ...structuredClone(frame), label: t("部件名称") + " " + (w.frames.length + 1) },
                        ])
                      }
                    >
                      {t("复制")} · {t("电池")}
                    </Button>
                    <Button
                      type="button"
                      size="sm"
                      variant="ghost"
                      isDisabled={w.frames.length < 2}
                      onPress={() => parts(w.frames.filter((_, j) => j !== i))}
                    >
                      {t("删除")}
                    </Button>
                  </div>
                )}
                <ProtocolEditor
                  data={frame}
                  keys={["sum", "nonzero", "millivolts", ...(frame.charging?.length ? ["invertLast"] : [])]}
                  change={(v) => update(i, v)}
                />
                <div className="grid grid-cols-2 gap-3">
                  <Numeric
                    label={t("电量位置")}
                    value={frame.percent}
                    max={frame.length - 1}
                    change={(percent) => update(i, { percent })}
                  />
                  <Numeric
                    label={t("电量掩码")}
                    value={frame.mask}
                    min={1}
                    change={(mask) => update(i, { mask })}
                  />
                  <Button type="button" size="sm" variant="secondary" onPress={()=>update(i,{voltage:frame.voltage?undefined:[1,2]})}>{frame.voltage?t("删除"):"+ "} mV</Button>
                  {frame.voltage?.map((v, j) => (
                    <Numeric
                      key={j}
                      label={"mV · " + (j ? "LSB" : "MSB")}
                      value={v}
                      max={frame.length - 1}
                      change={(n) => update(i, { voltage: frame.voltage!.map((p, k) => (k === j ? n : p)) })}
                    />
                  ))}
                </div>
                {(["when", "charging", "online", "muted", "low", "full"] as const).map((prop, index) => {
                  if (index < 4 && (!frame[prop] || (index > 1 && frame.label == null))) return null
                  return (
                    <Conditions
                      key={prop}
                      name={[t("匹配条件"), t("充电中"), t("已连接"), t("已静音"), t("硬件低电信号"), t("设备确认充满")][index]}
                      tests={frame[prop]??[]}
                      length={frame.length}
                      invert={prop === "charging" && frame.invertLast}
                      change={(v) => update(i, { [prop]: v })}
                    />
                  )
                })}
              </div>
            ))}
          </section>
        )
      })}
    </>
  )
}
export type NativeRule = {
  ruleRevision?: number
  hasPrevious?: boolean
  compatibility?: { missing: string[] }
  adding?: boolean
  replaceRoute?: boolean
  local?: boolean
  alsoSupplied?: boolean
  defaultIcon?: string
  formats?: number
  imported?: FileRule
  current?: FileRule
  revision?: number
  personal?: boolean
  id: string
  name: string
  engine: string
  icon?: string | null
  baseName?: string
  serialModels?: string[]
  hardwareModels?: string[]
  searchNames?: string[]
  vendorScope?: import("./librarySearch").VendorScope
  enabled?: boolean
  product: string
  deleted?: boolean
  edited?: boolean
  release?: string
  issue?: number
}
const profiles = <T,>(action: string, data: unknown = {}) => call<T>("profiles", { action, data })
// Compare the complete validated snapshot, including defaults and the user's
// edits in this dialog. Paths identify the exact flag, request byte or field.
function differences(before: unknown, after: unknown, path = "", rows: string[] = []): string[] {
  if (before === after) return rows
  if (before && after && typeof before === "object" && typeof after === "object" && Array.isArray(before) === Array.isArray(after)) {
    for (const key of new Set([...Object.keys(before), ...Object.keys(after)])) {
      const next = Array.isArray(before) ? path + "[" + key + "]" : (path ? path + "." : "") + key
      differences(Reflect.get(before, key), Reflect.get(after, key), next, rows)
    }
  } else {
    const show = (v: unknown) => v == null ? "∅" : JSON.stringify(v)
    if (show(before) !== show(after)) rows.push(path + "  " + show(before) + " → " + show(after))
  }
  return rows
}

// Use the same routing for the library, custom profiles and support requests.
// Only inspect the envelope here. Rust parses the complete file on opening.
export function libraryFileId(raw: string): string | undefined {
  try {
    const file = JSON.parse(raw.trim().replace(/^\uFEFF/, ""))
    if (file?.batteryhubRule === 1 || file?.adapter || file?.driver)
      return String(file.id ?? file.product ?? "")
  } catch {
    // Let the profile decoder explain malformed files.
  }
  return undefined
}

export function RuleDialog({
  rule,
  close,
  done,
  advanced,
}: {
  rule: NativeRule
  close: () => void
  done: () => void
  advanced?: (p: Profile) => void
}) {
  const [choice, pick] = useState("")
  const [protocol, setProtocol] = useState(false)
  const body = useRef<HTMLDivElement>(null)
  const exact = /^[\dA-F]{4}:[\dA-F]{4}$/.test(rule.id)
  const [name, setName] = useState(rule.name)
  const [icon, setIcon] = useState(rule.icon ?? undefined)
  const [params, setParams] = useState<FileRule | undefined>(rule.imported)
  const form = useRef<HTMLFormElement>(null)
  const [revision, setRevision] = useState(rule.revision)
  useEffect(() => {
    if (rule.imported) return
    let active = true
    void profiles<{ json: string; revision: number }>("ruleFile", { rule: rule.id })
      .then((result) => {
        if (!active) return
        const base = JSON.parse(result.json)
        setRevision(result.revision)
        setName(base.name)
        setIcon(base.icon ?? undefined)
        setParams(base)
      })
      .catch((e) => tell(localizeMessage(e)))
    return () => {
      active = false
    }
  }, [rule])
  const [busy, setBusy] = useState(false)
  const [error, tell] = useState("")
  const file = { ...params, batteryhubRule: 1, id: rule.id, engine: rule.engine, name: name.trim(), icon: icon ?? null }
  const changes = rule.current ? differences(rule.current, file) : []
  const same = !rule.adding && changes.length === 0
  const actionText = rule.deleted
    ? same ? t("恢复读取") : t("恢复并替换")
    : t("替换本机规则")
  const blocked = busy || !params || !name.trim() || revision == null
  async function submit(action: string) {
    if (blocked) return
    // Imported files use a confirmation button outside the native submit path.
    if (rule.imported && (action === "ruleEdit" || action === "ruleInstall") && form.current && !form.current.checkValidity()) {
      requestAnimationFrame(() => form.current?.reportValidity())
      return
    }
    setBusy(true)
    try {
      await profiles(action, { rule: rule.id, file, revision, replaceRoute: rule.replaceRoute })
      done()
    } catch (e) {
      tell(localizeMessage(e))
    } finally {
      setBusy(false)
    }
  }
  return (
    <Modal.Backdrop
      isOpen
      onOpenChange={(v) => {
        if (!v && !busy) close()
      }}
    >
      <Modal.Container scroll="inside">
        <Modal.Dialog className="wrap-anywhere sm:max-w-[620px]">
          <Modal.Header>
            <div className="flex flex-wrap items-center justify-between gap-2">
              <Modal.Heading>
                {rule.imported ? t("导入配置") : t("编辑")} · {t("设备库规则")}
              </Modal.Heading>
              <div role="group" aria-label={t("设备库规则")} className="mode-buttons grid grid-cols-2 items-stretch">
                {[false, true].map((value) => (
                  <Button
                    key={String(value)}
                    className="w-full"
                    type="button"
                    size="sm"
                    variant="ghost"
                    aria-pressed={protocol === value}
                    isDisabled={busy || !params}
                    onPress={() => {
                      if (protocol === value) return
                      setProtocol(value)
                      body.current?.scrollTo(0, 0)
                    }}
                  >
                    {value && <SlidersHorizontal size={14} aria-hidden />}
                    {value ? t("高级设置") : t("常规")}
                  </Button>
                ))}
              </div>
            </div>
          </Modal.Header>
          <Modal.Body ref={body}>
            <form
              ref={form}
              id="library-rule-form"
              className="flex flex-col gap-4"
              onInvalidCapture={(event) => {
                // Keep drafts mounted across modes. Reveal the first invalid control
                // before the browser tries to focus it, including nested conditions.
                const field = event.target as HTMLElement
                if (field !== form.current?.querySelector(":invalid")) return
                const panel = field.closest("[data-rule-panel]")
                if (panel) flushSync(() => setProtocol(panel.getAttribute("data-rule-panel") === "protocol"))
                for (let parent = field.closest("details"); parent; parent = parent.parentElement?.closest("details") ?? null)
                  parent.open = true
              }}
              onSubmit={(e) => {
                e.preventDefault()
                if (!rule.imported) void submit("ruleEdit")
              }}
            >
              <p dir="ltr" className="text-sm text-muted wrap-anywhere">
                {rule.product} · {rule.engine}
              </p>
              {rule.personal && <p className="text-sm text-muted">{t("设备正在使用个人规则")} {t("停用个人规则后，设备库规则才会生效。")}</p>}
              {rule.adding && <p className="rounded-xl bg-surface-secondary p-3 text-sm wrap-anywhere">
                {t("配置仅保存在本机。添加后，设备连接时将按配置读取电量。")}
              </p>}
              {rule.imported && !rule.adding && <section className="rounded-xl bg-surface-secondary p-3 flex flex-col gap-2 text-sm wrap-anywhere">
                {rule.deleted && <b>{t("已删除")} · {t("本机将恢复此规则。")}</b>}
                {same ? <p>{t("与本机规则相同")}</p> : <>
                  <p>{t("将替换本机的整条规则，不会新增副本。")}</p>
                  <details>
                    <summary className="cursor-pointer font-medium">{t("配置差异")} · {changes.length}</summary>
                    <pre dir="ltr" className="mt-2 max-h-48 overflow-auto whitespace-pre-wrap text-xs leading-5 select-text">{changes.join("\n")}</pre>
                  </details>
                </>}
                <div><ExportProfile disabled={busy} source={() => ({rule:rule.id})}/></div>
              </section>}
              <div data-rule-panel="general" className={protocol ? "hidden" : "flex flex-col gap-4"}>
                <TextField value={name} onChange={setName} isDisabled={busy} maxLength={96}>
                  <Label>{t("设备名称")}</Label>
                  <Input />
                </TextField>
                <IconPicker value={icon} kind={rule.defaultIcon ?? "other"} change={setIcon} disabled={busy} />
                {params && <PowerEditor value={params.powerPolicy} disabled={busy} channel={queryChannel(rule.engine, params)}
                  retryControls={rule.engine !== "Windows"} firstReplyTiming={rule.engine !== "Windows"}
                  change={powerPolicy => setParams(old => old && ({ ...old, powerPolicy }))} />}
                {params && <Parameters file={params} change={setParams} />}
              </div>
              <div data-rule-panel="protocol" className={protocol ? "flex flex-col gap-4" : "hidden"}>
                {/* Only the optional personal draft needs a HID template. Always edit
                    the native protocol in place, preserving all steps and variants. */}
                {advanced && exact && !rule.adding && !rule.replaceRoute && params && params.config.reports.length > 0 && (
                  <div className="flex flex-wrap items-center gap-2 p-3 bg-surface-secondary rounded-xl">
                    {params.config.reports.length > 1 && (
                      <div className="flex-1 min-w-32">
                        <RuleChoice
                          label={t("电量报告")}
                          value={choice || params.config.reports[0]}
                          options={params.config.reports.map((k) => [k, k])}
                          change={pick}
                        />
                      </div>
                    )}
                    <Button
                      type="button"
                      variant="secondary"
                      isDisabled={busy || !name.trim()}
                      onPress={() => {
                        advanced(
                          libraryDraft(rule, params, choice || params.config.reports[0], name.trim(), icon),
                        )
                      }}
                    >
                      <SlidersHorizontal size={16} />
                      {t("个人规则")}
                    </Button>
                    <p className="basis-full text-xs leading-5 text-muted">
                      {t("保存为个人规则，试读并启用后生效。")}
                    </p>
                  </div>
                )}
                {params && <ProtocolParameters file={params} change={setParams} />}
              </div>
            </form>
            <Feedback message={error} />
          </Modal.Body>
          <Modal.Footer className="flex-wrap">
            {rule.alsoSupplied && !rule.imported && (
              <ConfirmAction
                title={t("使用官方规则")}
                description={t("此编号已有官方规则。切换后本机导入的规则将停用。")}
                accept={t("使用官方规则")}
                onConfirm={() => void submit("ruleUseLibrary")}
                disabled={blocked}
              >
                <Button variant="ghost" isDisabled={blocked}>{t("使用官方规则")}</Button>
              </ConfirmAction>
            )}
            {rule.edited && !rule.imported && (
              <Button
                className="me-auto"
                variant="ghost"
                isDisabled={busy}
                onPress={() => void submit("ruleReset")}
              >
                {t("恢复默认")}
              </Button>
            )}
            <Button variant="secondary" isDisabled={busy} onPress={close}>
              {t("取消")}
            </Button>
            {rule.adding ? (
              <Button type="button" isDisabled={blocked} onPress={() => void submit("ruleInstall")}>
                {t("添加到设备库")}
              </Button>
            ) : rule.imported ? (
              (!same || rule.deleted) && <ConfirmAction
                title={actionText}
                description={[name.trim(), rule.product, same ? t("本机将恢复此规则。") : t("将替换本机的整条规则，不会新增副本。"), rule.personal && t("停用个人规则后，设备库规则才会生效。")].filter(Boolean).join(" · ")}
                accept={actionText}
                onConfirm={() => void submit(same ? "ruleRestore" : rule.replaceRoute ? "ruleInstall" : "ruleEdit")}
                disabled={blocked}
              >
                <Button type="button" isDisabled={blocked}>{actionText}</Button>
              </ConfirmAction>
            ) : (
              <Button type="submit" form="library-rule-form" isDisabled={blocked}>{t("保存")}</Button>
            )}
          </Modal.Footer>
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  )
}
