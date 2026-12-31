import { Profiles } from "./Profiles"
import { RuleChoice } from "./RuleChoice"
import { useContext, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react"
import { MotionContext } from "./useMotion"
import { revealGroup } from "./interfaceMotion"
import { Button, Card, Input, Spinner } from "@heroui/react"
import {
  ArrowLeft,
  FileInput,
  ChevronLeft,
  ChevronRight,
  Copy,
  Pencil,
  RotateCcw,
  Share2,
  Trash2,
} from "lucide-react"
import { call, type Device } from "./model"
import { localizeMessage, t } from "./i18n"
import { ConfirmAction, Feedback } from "./Feedback"
import { RuleDialog, type NativeRule } from "./RuleDialog"
import { ProfileEditor, RuleIcon } from "./ProfileEditor"
import { ExportProfile } from "./ExportProfile"
import { copy } from "./clipboard"
import { layoutHint, librarySearch } from "./librarySearch"
import type { Profile } from "./multiProfile"


type Compatibility = {
  version: number
  issues: { id: string; revision: number; kept: number | null; missing: string[] }[]
}
type Row = { id: string; enabled: boolean; profile: Profile }
const profiles = <T,>(action: string, data: unknown = {}) => call<T>("profiles", { action, data })
const hex = (x: number) => x.toString(16).toUpperCase().padStart(4, "0")
const id = (d: { vid: number; pid: number }) => hex(d.vid) + ":" + hex(d.pid)
const sizes = [8, 16, 32, 50, 100]
const preference = "batteryhub.library.pageSize"
const localWindowsRule = (r: NativeRule) => r.engine === "Windows" && r.edited

function LibraryTitle({ rule, known, lookup }: {
  rule: NativeRule
  known?: string
  lookup: ReturnType<typeof librarySearch>
}) {
  const title = (!rule.edited && !rule.local && known) || rule.name
  const names = lookup.labels(rule, title)
  return <>
    <strong>{title}</strong>
    {!!names.length && <p className="truncate" dir="auto" title={names.join(" · ")}>
      {names.slice(0, 2).join(" · ")}{names.length > 2 && " …"}
    </p>}
  </>
}

export function DeviceLibrary({ demo, devices = [], request }: {
  demo: boolean
  devices?: Device[]
  request: (product: string) => void
}) {
  const [report, setReport] = useState<Compatibility>()
  const [personal, setPersonal] = useState<Row[]>([])
  const [library, setLibrary] = useState<NativeRule[]>()
  const linked = useMemo(() => new Map(library?.map(rule => [rule.id, rule])), [library])
  const [importing, setImporting] = useState(false)
  const [editing, setEditing] = useState<Row>()
  const [native, setNative] = useState<NativeRule>()
  const [query, search] = useState("")
  const [page, setPage] = useState(0)
  const [size, resize] = useState(() => sizes.find((n) => n === Number(localStorage.getItem(preference))) ?? 8)
  const [draft, jump] = useState<string>()
  const [view, show] = useState(0)
  const motion = useContext(MotionContext)
  const results = useRef<HTMLUListElement>(null)
  // Paging and switching collections only. Never replay while typing, or
  // when a periodic snapshot updates a device's correspondence to a rule.
  useLayoutEffect(() => {
    if (results.current && motion === "full") revealGroup(results.current, ":scope > .library-row", 6)
  }, [page, view, size, !!library])
  const [busy, setBusy] = useState(false)
  const [message, tell] = useState("")
  const blocked = busy || demo
  async function refresh() {
    try {
      const [user, rules, compatibility] = await Promise.all([
        profiles<Row[]>("list"), profiles<NativeRule[]>("ruleIndex"),
        profiles<Compatibility>("libraryCompatibility"),
      ])
      setReport(compatibility)
      setPersonal(user)
      setLibrary(rules)
    } catch (e) {
      tell(localizeMessage(e))
    }
  }
  useEffect(() => {
    void refresh()
  }, [])
  async function run(_name: string, job: () => Promise<void>) {
    tell("")
    setBusy(true)
    try {
      await job()
    } catch (e) {
      tell(localizeMessage(e))
    } finally {
      setBusy(false)
    }
  }
  function mutate(action: string, rule: string) {
    void run(action, async () => {
      await profiles(action, { rule })
      await refresh()
    })
  }
  if (editing || importing)
    return (
      <div className="bh-stack">
        <Button
          size="sm"
          variant="ghost"
          className="self-start"
          onPress={() => {
            setEditing(undefined)
            setImporting(false)
            void refresh()
          }}
        >
          <ArrowLeft size={15} />
          {t("设备库")}
        </Button>
        <Profiles demo={demo} importFirst={importing} onCancelImport={() => setImporting(false)} onRuleSaved={(rule)=>{
          setImporting(false)
          setEditing(undefined)
          search(rule)
          setPage(0)
          show(2)
          void refresh()
        }} initialId={editing?.id} initialProfile={editing?.profile} />
      </div>
    )

  const lookup = librarySearch(query)
  const mine = personal.filter(({ profile }) => lookup.personal(profile.name, id(profile.source),
    profile.source.libraryRule ? linked.get(profile.source.libraryRule) : undefined))
  const known = new Map(devices.filter((d) => d.libraryRule).map((d) => [d.libraryRule, d.name]))
  const all = (library ?? []).filter((r) => lookup.direct(r, known.get(r.id)))
  const missingId = library && !all.length && (view === 2 || (view === 0 && !mine.length))
    ? lookup.product : null
  const related = missingId && library ? library.filter((r) => !r.deleted && lookup.related(r)) : []
  const byModel = (a: NativeRule, b: NativeRule) =>
    lookup.rank(a, known.get(a.id)) - lookup.rank(b, known.get(b.id))
  const active = all
    .filter((r) => !r.deleted)
    .sort(
      (a, b) =>
        byModel(a, b) || Number(known.has(b.id)) - Number(known.has(a.id)) || Number(b.edited ?? false) - Number(a.edited ?? false),
    )
  const removed = all.filter((r) => r.deleted).sort(byModel)
  // A local Windows override has one identity, even when visible in both filters.
  const overrides = active.filter(r => r.local || localWindowsRule(r))
  const list: (Row | NativeRule)[] = [
    ...(view < 2 ? mine : []),
    ...(view === 3 ? removed : view === 1 ? overrides : active),
  ]
  const last = Math.max(0, Math.ceil(list.length / size) - 1)
  const current = Math.min(page, last)
  const start = current * size
  return (
    <div className="bh-stack">
      <Feedback message={message} />
      {!!report?.issues?.length && (
        <details className="bh-panel min-w-0">
          <summary className="cursor-pointer wrap-anywhere">
            {t("设备库")} V{report.version} · {t("需要新版读取引擎")} ({report.issues.length})
          </summary>
          <ul className="mt-2 max-h-52 overflow-auto text-sm">
            {report.issues.map(issue => (
              <li className="wrap-anywhere py-1" key={issue.id}>
                <bdi>{issue.id} · R{issue.revision}</bdi>
                {" · "}{issue.kept ? t("沿用兼容版本") + " R" + issue.kept : t("已停用")}
                {" · "}<bdi>{issue.missing.join(", ")}</bdi>
              </li>
            ))}
          </ul>
        </details>
      )}
      <div className="bh-bar @container">
        <div className="grid w-full grid-cols-2 gap-1 me-auto @xl:flex @xl:w-auto @xl:flex-wrap">
          {[t("全部"), t("个人规则"), t("设备库规则"), t("已删除")].map((label, i) => (
            <Button
              size="sm"
              key={i}
              className="h-auto min-h-8 w-full min-w-0 whitespace-normal wrap-anywhere @xl:w-fit"
              variant={view === i ? "secondary" : "ghost"}
              aria-pressed={view === i}
              onPress={() => {
                show(i)
                setPage(0)
                jump(undefined)
              }}
            >
              {label}{" "}
              <span className="shrink-0 text-xs text-muted">
                {[mine.length + active.length, mine.length + overrides.length, active.length, removed.length][i]}
              </span>
            </Button>
          ))}
        </div>
        <div className="flex flex-1 basis-[320px] flex-wrap items-center gap-2">
          <Input
            aria-label={t("搜索设备")}
            placeholder={t("搜索设备") + " · VID:PID"}
            className="min-w-0 flex-1 basis-40"
            value={query}
            onChange={(e) => {
              search(e.target.value)
              setPage(0)
              jump(undefined)
            }}
          />
          <Button variant="secondary" size="sm" isDisabled={blocked} onPress={() => setImporting(true)}>
            <FileInput size={15} />
            {t("导入配置")}
          </Button>
        </div>
      </div>
      <Card className="bh-panel">
        {!library && !message ? (
          <Spinner size="sm" />
        ) : (
          <ul className="divide-y divide-separator" ref={results}>
            {list.slice(start, start + size).map((r) =>
              "profile" in r ? (
                <li key={"profile:" + r.id} className="library-row" data-personal-rule={r.profile.name}>
                  <RuleIcon profile={r.profile} />
                  <div className="library-description">
                    <strong>{r.profile.name}</strong>
                    <p>
                      {t("个人规则")} · <bdi dir="ltr">{id(r.profile.source)}</bdi> ·{" "}
                      {r.enabled ? t("已启用") : t("已停用")} · {r.profile.intervalSec} s
                    </p>
                  </div>
                  <div className="library-buttons">
                    <ProfileEditor
                      profile={r.profile}
                      disabled={blocked}
                      advanced={() => {
                        setEditing(r)
                      }}
                      onSave={async (data) => {
                        const rows = await profiles<Row[]>("personalize", { id: r.id, ...data })
                        setPersonal(rows)
                      }}
                    />
                    <Button
                      data-rule-action="share"
                      size="sm"
                      variant="secondary"
                      isDisabled={blocked}
                      onPress={() =>
                        void run("share", async () => {
                          const copied = await profiles<boolean>("share", { id: r.id, original: r.profile })
                          tell(
                            copied
                              ? t("已复制配置文件，在 GitHub 附件栏按 Ctrl+V 上传。")
                              : t("请将配置文件拖到 GitHub 附件栏。"),
                          )
                        })
                      }
                    >
                      <Share2 size={14} aria-hidden />
                      {t("分享")}
                    </Button>
                    <ExportProfile disabled={blocked} source={() => ({ id: r.id })} />
                    <Button
                      size="sm"
                      variant="secondary"
                      isDisabled={blocked}
                      onPress={() =>
                        void run("export", async () => {
                          await copy((await profiles<{ json: string }>("portable", { profile: r.profile })).json)
                          tell(t("已复制"))
                        })
                      }
                    >
                      <Copy size={14} />
                      {t("复制配置")}
                    </Button>
                    <ConfirmAction
                      title={t("删除设备配置？")}
                      description={
                        r.profile.name +
                        " · " +
                        id(r.profile.source) +
                        " — " +
                        t("只删除本机的这份配置，此操作无法撤销。")
                      }
                      accept={t("确认删除")}
                      disabled={blocked}
                      onConfirm={() =>
                        void run("delete", async () => {
                          const remaining = await profiles<Row[]>("delete", { id: r.id, original: r.profile, confirm: true })
                          setPersonal(remaining)
                          tell(t("已删除设备配置"))
                        })
                      }
                    >
                      <Button
                        data-rule-action="delete"
                        size="sm"
                        variant="ghost"
                        isDisabled={blocked}
                        aria-label={t("删除") + " · " + r.profile.name}
                      >
                        <Trash2 size={14} aria-hidden />
                        {t("删除")}
                      </Button>
                    </ConfirmAction>
                  </div>
                </li>
              ) : (
                <li key={r.id} className="library-row">
                  <RuleIcon
                    profile={{
                      kind: "other",
                      icon:
                        r.icon ??
                        devices.find((d) => d.libraryRule === r.id)?.icon ??
                        devices.find((d) => d.libraryRule === r.id)?.kind ??
                        r.defaultIcon ??
                        "battery",
                    }}
                  />
                  <div className="library-description">
                    <LibraryTitle rule={r} known={known.get(r.id)} lookup={lookup} />
                      {r.local && <p>{t("本机导入")}</p>}
                    {lookup.term && lookup.matchingModels(r)
                      ?.map(model => <p key={model} dir="ltr">{model}</p>)}
                      {localWindowsRule(r) && <p>{t("已在本机修改")}</p>}
                    {r.personal && <p>{t("设备正在使用个人规则")}</p>}
                    <p dir="ltr">
                      {r.product} · {r.engine}
                      {!r.local && !!r.ruleRevision && <> · <bdi title={t("规则修订版本")}>R{r.ruleRevision}</bdi></>}
                      {r.release && " · " + r.release}
                      {r.issue && " · #" + r.issue}
                    </p>
                  </div>
                  <div className="library-buttons">
                    {r.deleted ? (
                      <Button size="sm" isDisabled={blocked} onPress={() => mutate("ruleRestore", r.id)}>
                        <RotateCcw size={14} />
                        {t("恢复读取")}
                      </Button>
                    ) : (
                      <>
                        {r.enabled != null && (
                          <Button
                            size="sm"
                            variant="ghost"
                            isDisabled={blocked}
                            onPress={() =>
                              void run("toggle", async () => {
                                await profiles("toggleOfficial", { id: r.id, enabled: !r.enabled })
                                await refresh()
                              })
                            }
                          >
                            {r.enabled ? t("停用") : t("启用")}
                          </Button>
                        )}
                        {r.hasPrevious && !r.local && !r.personal && (
                          <Button size="sm" variant="ghost" className="h-auto min-h-8 whitespace-normal wrap-anywhere"
                            isDisabled={blocked} onPress={() => void run("previous", async () => {
                              setNative(await profiles<NativeRule>("rulePrevious", { rule: r.id }))
                            })}>
                            <RotateCcw size={14} aria-hidden />
                            {t("比较并恢复上一版")}
                          </Button>
                        )}
                        <Button size="sm" variant="secondary" isDisabled={blocked} onPress={() => setNative(r)}>
                          <Pencil size={14} />
                          {t("编辑")}
                        </Button>
                        <Button
                          size="sm"
                          variant="secondary"
                          isDisabled={blocked}
                          onPress={() =>
                            void run("share", async () => {
                              const copied = await profiles<boolean>("share", { rule: r.id })
                              tell(
                                copied
                                  ? t("已复制配置文件，在 GitHub 附件栏按 Ctrl+V 上传。")
                                  : t("请将配置文件拖到 GitHub 附件栏。"),
                              )
                            })
                          }
                        >
                          <Share2 size={14} />
                          {t("分享")}
                        </Button>
                        <ExportProfile disabled={blocked} source={() => ({ rule: r.id })} />
                        <Button
                          size="sm"
                          variant="secondary"
                          isDisabled={blocked}
                          onPress={() =>
                            void run("copy", async () => {
                              await copy((await profiles<{ json: string }>("ruleFile", { rule: r.id })).json)
                              tell(t("已复制"))
                            })
                          }
                        >
                          <Copy size={14} />
                          {t("复制配置")}
                        </Button>
                        <ConfirmAction
                          title={t("删除设备配置？")}
                          description={
                            r.name + " · " + r.product + " — " + t("本机将停用此规则，可在已删除中恢复。")
                          }
                          accept={t("确认删除")}
                          disabled={blocked}
                          onConfirm={() => mutate("ruleDelete", r.id)}
                        >
                          <Button size="sm" variant="ghost" isDisabled={blocked}>
                            <Trash2 size={14} />
                            {t("删除")}
                          </Button>
                        </ConfirmAction>
                      </>
                    )}
                  </div>
                </li>
              ),
            )}
            {missingId ? (
              <li className="py-4 text-sm" role="status">
                <div className="flex flex-wrap items-center gap-2">
                  <bdi dir="ltr" className="font-semibold">{missingId}</bdi>
                  <span className="me-auto">{t("没有该编号的专用规则。")}</span>
                  <Button size="sm" variant="secondary" onPress={() => request(missingId)}>
                    {t("申请设备支持")}
                  </Button>
                </div>
                {!!related.length && <p className="mt-1 text-muted">{t("以下规则仅厂商编号相同，仍需核对 HID 接口和通信协议。")}</p>}
                {related.map((rule) => (
                  <div key={rule.id} className="library-row">
                    <div className="library-description">
                      <strong>{rule.name}</strong>
                      <p dir="ltr">{["VID " + rule.vendorScope?.vid, layoutHint(rule.vendorScope)].filter(Boolean).join(" · ")}</p>
                    </div>
                    <Button size="sm" variant="secondary" onPress={() => {
                      search(rule.id)
                      setPage(0)
                      jump(undefined)
                    }}>{t("查看")}</Button>
                  </div>
                ))}
              </li>
            ) : !list.length && <li className="py-8 text-sm text-muted text-center">{t("未找到设备")}</li>}
          </ul>
        )}
        <div className="flex flex-wrap items-center justify-between gap-2 pt-3" hidden={!list.length}>
          <div className="flex gap-2 items-center text-sm">
            <span>{t("每页")}</span>
            <div className="w-24">
              <RuleChoice
                label={t("每页")}
                value={String(size)}
                options={sizes.map((n) => [String(n), String(n)])}
                change={(v) => {
                  localStorage.setItem(preference, v)
                  resize(Number(v))
                  setPage(Math.floor(start / Number(v)))
                  jump(undefined)
                }}
              />
            </div>
          </div>
          <span dir="ltr" className="text-xs text-muted tabular-nums">
            {list.length ? start + 1 : 0}–{Math.min(list.length, start + size)} / {list.length}
          </span>
          <form
            className="flex gap-2 items-center"
            onSubmit={(e) => {
              e.preventDefault()
              setPage(Math.min(last, Math.max(0, (Number(draft) || current + 1) - 1)))
              jump(undefined)
            }}
          >
            <Button
              type="button"
              size="sm"
              isIconOnly
              variant="secondary"
              isDisabled={!current}
              aria-label={t("上一页")}
              onPress={() => {
                setPage(current - 1)
                jump(undefined)
              }}
            >
              <ChevronLeft size={16} />
            </Button>
            <Input
              dir="ltr"
              className="w-[4.75rem] text-center tabular-nums"
              aria-label={t("页码")}
              inputMode="numeric"
              maxLength={5}
              value={draft ?? String(current + 1)}
              onFocus={(e) => e.target.select()}
              onChange={(e) => jump(e.target.value.replace(/[^0-9]/g, ""))}
              onKeyDown={(e) => {
                if (e.key === "Escape") jump(undefined)
              }}
            />
            <span dir="ltr" className="text-sm tabular-nums text-muted">
              / {last + 1}
            </span>
            <Button type="submit" size="sm" variant="secondary">
              {t("跳转")}
            </Button>
            <Button
              type="button"
              size="sm"
              isIconOnly
              variant="secondary"
              isDisabled={current >= last}
              aria-label={t("下一页")}
              onPress={() => {
                setPage(current + 1)
                jump(undefined)
              }}
            >
              <ChevronRight size={16} />
            </Button>
          </form>
        </div>
      </Card>
      {native && (
        <RuleDialog
          rule={native}
          advanced={(profile) => {
            const existing =
              personal.find((row) => row.profile.source.libraryRule === native.id && row.enabled) ??
              personal.find((row) => row.profile.source.libraryRule === native.id)
            setEditing(existing ?? { id: "", enabled: false, profile })
            setNative(undefined)
          }}
          close={() => setNative(undefined)}
          done={() => {
            setNative(undefined)
            void refresh()
          }}
        />
      )}
    </div>
  )
}
