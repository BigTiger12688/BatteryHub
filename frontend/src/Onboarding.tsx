import { ProfileEditor, RuleIcon } from "./ProfileEditor"
import { ExportProfile } from "./ExportProfile"
import { ConfirmAction, Feedback } from "./Feedback"
import { copy } from "./clipboard"
import { useEffect, useRef, useState } from "react"
import { Button, Card, Input, TextArea, Tooltip } from "@heroui/react"
import { listen } from "@tauri-apps/api/event"
import {
  ArrowLeft,
  BookOpen,
  MessageSquarePlus,
  Cable,
  Check,
  ChevronRight,
  Copy,
  FileJson,
  Share2,
  LayoutGrid,
  FlaskConical,
  RefreshCw,
  SlidersHorizontal,
  Terminal,
  Trash2,
} from "lucide-react"
import { action, call, type Cell } from "./model"
import { formatReading } from "./reading"
import { local, type Profile, type Report } from "./multiProfile"
import { ConfirmTaskQuery, hasQuery, queryHint } from "./ReportPlan"
import { localizeMessage, t } from "./i18n"
import { ProfileLab, type LabSelection, labTitle, PartLevels } from "./ProfileLab"
import { buildTitle, say, kindHint } from "./PartsPicker"
import { Profiles } from "./Profiles"
import { UsbSetup, UsbAccess, type UsbCapability } from "./UsbCapture"
import { CapturePanel, sharesQuery, queryDisclosure, type LiveReports } from "./CapturePanel"

type Device = { name: string; vid: number; pid: number; ambiguous?: boolean }
type Row = { id: string; enabled: boolean; profile: Profile }
type Job = Device & {
  active: true
  reports: number
  reportOptions?: Report[]
  live?: LiveReports | null
  usb?: UsbCapability
  canSample?: boolean
  suggestedSource?: "review" | "observeVendor" | "compareReports"
  samples: number
  componentKind?: string | null
  notes: string
  tested: { percent: number; level?: string; charging: boolean; batteries?: Cell[] } | null
  profile: Profile | null
  evidence: string
  log: string[]
  external: boolean
}
type State = { active: false; pending?: string } | Job
type HandOff = { prompt: string; config: object }
const notesLimit = 12000
const task = <T = State,>(action: string, data: unknown = {}) =>
  call<T>("assistant", { scope: "task", action, data })
const profiles = <T,>(action: string, data: unknown = {}) => call<T>("profiles", { action, data })
const hex = (x: number) => x.toString(16).toUpperCase().padStart(4, "0")
const id = (d: Pick<Device, "vid" | "pid">) => hex(d.vid) + ":" + hex(d.pid)

export function Onboarding({ demo, help, request }: { demo: boolean; help: () => void; request: (ids: string) => void }) {
  const [mode, open] = useState<"auto" | "advanced" | "import" | "lab" | "template">("auto")
  const [editing, setEditing] = useState<Row>()
  const [draft, setDraft] = useState<{ profile: unknown; packet: string }>()
  const [selection, setSelection] = useState<LabSelection>()
  function startLab(custom: boolean) {
    setSelection({ example: custom ? "custom" : "earbuds", index: 0, components: [] })
    open("lab")
  }
  const [state, show] = useState<State>({ active: false })
  const [devices, list] = useState<Device[]>([])
  const [personal, save] = useState<Row[]>([])
  const [library, official] = useState<Row[]>([])
  const [scanning, scan] = useState(false)
  const [busy, work] = useState("")
  const [message, tell] = useState("")
  const sequence = useRef(0)
  const loaded = useRef(0)
  const [ready, setReady] = useState(demo)
  const [notesDraft, setNotesDraft] = useState<string>()
  const blocked = !!busy || !ready || demo
  async function sync() {
    const version = ++sequence.current
    const next = await task("state")
    if (version === sequence.current) {
      if (!next.active) setNotesDraft(undefined)
      show(next)
      setReady(true)
    }
  }
  async function refresh() {
    if (demo) return
    const token = ++loaded.current
    scan(true)
    try {
      const [user, rules] = await Promise.all([profiles<Row[]>("list"), profiles<Row[]>("official")])
      if (token !== loaded.current) return
      save(user)
      official(rules)
      const all = await profiles<Device[]>("candidates")
      const found = new Map<string, Device>()
      for (const d of all) {
        const key = id(d)
        if (user.some((r) => r.enabled && id(r.profile.source) === key)) continue
        if (!found.has(key) || d.ambiguous) found.set(key, d)
      }
      if (token === loaded.current) list([...found.values()])
    } catch (e) {
      tell(localizeMessage(e))
    } finally {
      if (token === loaded.current) scan(false)
    }
  }
  useEffect(() => {
    if (demo || mode !== "auto") return
    if (!ready) {
      void sync().catch((e) => tell(localizeMessage(e)))
      return
    }
    if (state.active) {
      let polling = false
      const timer = setInterval(() => {
        if (polling) return
        polling = true
        void sync()
          .catch((e) => tell(localizeMessage(e)))
          .finally(() => {
            polling = false
          })
      }, 1200)
      return () => clearInterval(timer)
    }
    void refresh()
    let timer: ReturnType<typeof setTimeout>
    const un = listen("device-arrival", () => {
      clearTimeout(timer)
      timer = setTimeout(() => void refresh(), 550)
    })
    return () => {
      clearTimeout(timer)
      void un.then((remove) => remove())
      loaded.current++
    }
  }, [demo, mode, ready, state.active])
  async function run(name: string, fn: () => Promise<void>) {
    if (busy) return
    work(name)
    tell("")
    try {
      await fn()
    } catch (e) {
      tell(localizeMessage(e))
    } finally {
      try {
        if (!demo) await sync()
      } catch (e) {
        tell(localizeMessage(e))
      }
      work("")
    }
  }
  function send(name: string, data: unknown = {}) {
    void run(name, async () => {
      const result = await task<{ official?: boolean } | null>(name, data)
      if (result?.official) {
        tell(t("已匹配设备库。请到设备总览查看电量。"))
        void refresh()
      }
      if (name === "approve") tell(t("已加入监测。设备总览会在下次刷新时显示电量。"))
    })
  }
  if (mode === "lab")
    return (
      <ProfileLab
        back={() => open("auto")}
        initial={selection}
        edit={(profile, packet, picked) => {
          setSelection(picked)
          setDraft({ profile, packet })
          open("template")
        }}
      />
    )
  if (mode !== "auto")
    return (
      <div className="bh-stack">
        <div>
          <Button
            variant="ghost"
            size="sm"
            onPress={() => {
              setEditing(undefined)
              open(mode === "template" ? "lab" : "auto")
              tell("")
            }}
          >
            <ArrowLeft size={15} />
            {mode === "template"
              ? selection?.example === "custom"
                ? buildTitle()
                : labTitle()
              : t("返回自动识别")}
          </Button>
        </div>
        <Profiles
          demo={demo}
          importFirst={mode === "import"}
          onBuild={() => startLab(true)}
          initialId={editing?.id}
          initialProfile={mode === "template" ? draft?.profile : editing?.profile}
          initialPacket={mode === "template" ? draft?.packet : undefined}
        />
      </div>
    )
  const discard = (
    <ConfirmAction title={t("删除这次识别记录？")} cancel={t("保留")} accept={t("确认删除")}
      disabled={blocked} onConfirm={() => send("cancel")}>
      <Button size="sm" variant="ghost" isDisabled={blocked}>{t("放弃任务")}</Button>
    </ConfirmAction>
  )
  return (
    <div className="bh-stack">
      <div className="bh-bar">
        <p className="mr-auto min-w-0 flex-1 basis-52">
          {state.active
            ? t("核对读数后，再把设备加入监测。")
            : t("已支持的设备会自动出现在总览中。这里用于接入新设备。")}
        </p>
        {!demo && !state.active && <UsbSetup />}
        <Button size="sm" variant="secondary" onPress={() => request(state.active ? id(state) : "")}>
          <MessageSquarePlus size={15} />
          {t("申请设备支持")}
        </Button>
        <Button size="sm" variant="ghost" onPress={help}>
          <BookOpen size={15} />
          {t("使用帮助")}
        </Button>
      </div>
      <Feedback message={message} />
      {state.active ? (
        <>
          <Session job={state} busy={busy} send={send} run={run} tell={tell} sync={sync}
            notes={notesDraft ?? state.notes} edit={setNotesDraft} />
          <div className="bh-bar">
            <span className="mr-auto">{t("暂停后，进度保存在本机。")}</span>
            <Button
              size="sm"
              variant="secondary"
              isDisabled={blocked}
              onPress={() => send("pause", { text: notesDraft ?? state.notes })}
            >
              {t("暂停任务")}
            </Button>
            {discard}
          </div>
        </>
      ) : (
        <>
          {state.pending && (
            <Card className="bh-panel">
              <div className="bh-bar">
                <div className="mr-auto">
                  <h2>{state.pending}</h2>
                  <p>{t("上次的识别尚未完成，请接回同一台设备。")}</p>
                </div>
                <Button size="sm" isDisabled={blocked} onPress={() => send("resume")}>
                  {t("继续识别")}
                </Button>
                {discard}
              </div>
            </Card>
          )}
          <Card className="bh-panel">
            <div className="bh-bar">
              <h2 className="mr-auto">{t("选择设备")}</h2>
              <Button
                size="sm"
                variant="ghost"
                isDisabled={scanning || !!busy || demo}
                onPress={() => {
                  tell("")
                  if (!ready) void sync().catch((e) => tell(localizeMessage(e)))
                  else void refresh()
                }}
              >
                <RefreshCw size={14} className={scanning ? "animate-spin" : ""} />
                {t("重新扫描")}
              </Button>
            </div>
            <p>
              {t(
                "插入 USB 接收器，唤醒设备。选中后只读取该设备开放的状态数据。蓝牙设备请先在 Windows 中配对。",
              )}
            </p>
            {!devices.length ? (
              <div className="bh-blank">
                <Cable size={26} />
                <strong>
                  {demo
                    ? t("演示模式不会扫描硬件")
                    : scanning
                      ? t("正在查找接收器…")
                      : t("暂时没有可添加的设备")}
                </strong>
                <p>
                  {demo
                    ? say(
                        "展开下方「手动搭建与示例」体验添加流程。",
                        "Try the samples below to walk through setup.",
                        "用下方範例體驗新增流程。",
                      )
                    : t("检查接收器是否插好。已识别的设备和不提供可用接口的设备不会列在这里。")}
                </p>
              </div>
            ) : (
              <div className="bh-rows">
                {devices.map((d) => (
                  <div key={id(d)} className="bh-bar">
                    <Cable size={18} />
                    <div className="mr-auto">
                      <strong>{d.name}</strong>
                      <p>
                        {id(d)}
                        {d.ambiguous && <> · {t("请先拔掉另一个同型号接收器")}</>}
                      </p>
                    </div>
                    <Tooltip delay={400}>
                      <Button size="sm" variant="ghost" isIconOnly aria-label={t("申请设备支持") + " · " + d.name}
                        onPress={() => request(id(d))}>
                        <MessageSquarePlus size={16} />
                      </Button>
                      <Tooltip.Content>{t("申请设备支持")}</Tooltip.Content>
                    </Tooltip>
                    <Button
                      size="sm"
                      isDisabled={blocked || !!state.pending || d.ambiguous}
                      onPress={() => send("start", { vid: d.vid, pid: d.pid })}
                    >
                      {busy === "start" ? t("识别中…") : t("自动识别")}
                      <ChevronRight size={14} />
                    </Button>
                  </div>
                ))}
              </div>
            )}
          </Card>
          <div className="bh-bar">
            <Button size="sm" variant="secondary" isDisabled={!!busy} onPress={() => open("import")}>
              <FileJson size={15} />
              {t("导入配置")}
            </Button>
            <Button size="sm" variant="secondary" isDisabled={!!busy} onPress={() => void run("community", () => action("communityProfiles"))}>
              <Share2 size={15} />{t("配置分享中心")}
            </Button>
            <Button size="sm" variant="ghost" isDisabled={!!busy} onPress={() => open("advanced")}>
              <SlidersHorizontal size={15} />
              {t("高级管理")}
            </Button>
          </div>
          <details>
            <summary className="cursor-pointer text-sm text-muted">{local("手动搭建与示例","手動建立與範例","Manual setup and examples")}</summary>
            <div className="bh-bar mt-3">
              <Button size="sm" variant="secondary" isDisabled={!!busy} onPress={() => startLab(true)}>
                <LayoutGrid size={15} />
                {buildTitle()}
              </Button>
              <Button size="sm" variant="secondary" isDisabled={!!busy} onPress={() => startLab(false)}>
                <FlaskConical size={15} />
                {labTitle()}
              </Button>
            </div>
          </details>
          {[personal, library].map(
            (rows, i) =>
              rows.length > 0 && (
                <Card key={i} className="bh-panel">
                  <h2>{i ? t("设备库规则") : t("个人规则")}</h2>
                  <div className="bh-rows">
                    {rows.map((r) => (
                      <div key={r.id} className="bh-bar" data-personal-rule={i ? undefined : r.profile.name}>
                        {!i && <RuleIcon profile={r.profile} />}
                        <div className="mr-auto flex-1 basis-44">
                          <strong>{r.profile.name}</strong>
                          <p>
                            {id(r.profile.source)} · {r.enabled ? t("已启用") : t("已停用")}
                            {!i && <> · {r.profile.intervalSec} s</>}
                          </p>
                        </div>
                        {!i && <div className="bh-bar">
                          <ProfileEditor profile={r.profile} disabled={blocked}
                            advanced={() => { setEditing(r); open("advanced") }}
                            onSave={async data => {
                              const rows = await profiles<Row[]>("personalize", { id: r.id, ...data })
                              save(rows)
                              if (scanning) void refresh()
                            }} />
                          <Button data-rule-action="share" size="sm" variant="secondary" isDisabled={blocked} onPress={() =>
                            void run("share", async () => {
                              const copied = await profiles<boolean>("share", { id: r.id, original: r.profile })
                              tell(copied ? t("已复制配置文件，在 GitHub 附件栏按 Ctrl+V 上传。") :
                                t("请将配置文件拖到 GitHub 附件栏。"))
                            })}>
                            <Share2 size={14} aria-hidden />{t("分享")}
                          </Button>
                          <ExportProfile disabled={blocked} source={() => ({ id: r.id })} />
                          <Button size="sm" variant="secondary" isDisabled={blocked} onPress={() =>
                            void run("export", async () => {
                              await copy((await profiles<{json: string}>("portable", { profile: r.profile })).json)
                              tell(t("已复制设备配置，可在另一台电脑上导入。"))
                            })}>
                            <Copy size={14} />{t("复制配置")}
                          </Button>
                          <ConfirmAction title={t("删除设备配置？")}
                            description={r.profile.name + " · " + id(r.profile.source) + " — " + t("只删除本机的这份配置，此操作无法撤销。")}
                            accept={t("确认删除")} disabled={blocked}
                            onConfirm={() => void run("delete", async () => {
                              const remaining = await profiles<Row[]>("delete", { id: r.id, confirm: true })
                              save(remaining)
                              tell(t("已删除设备配置"))
                              await refresh()
                            })}>
                            <Button data-rule-action="delete" size="sm" variant="ghost" isDisabled={blocked} aria-label={t("删除") + " · " + r.profile.name}>
                              <Trash2 size={14} aria-hidden />{t("删除")}
                            </Button>
                          </ConfirmAction>
                        </div>}
                        {!!i && (
                          <Button
                            size="sm"
                            variant="secondary"
                            isDisabled={blocked}
                            onPress={() =>
                              void run("toggle", async () =>
                                official(await profiles("toggleOfficial", { id: r.id, enabled: !r.enabled })),
                              )
                            }
                          >
                            {r.enabled ? t("停用") : t("启用")}
                          </Button>
                        )}
                      </div>
                    ))}
                  </div>
                </Card>
              ),
          )}
        </>
      )}
    </div>
  )
}

function Session({
  job,
  busy,
  send,
  run,
  tell,
  sync,
  notes,
  edit,
}: {
  notes: string
  sync: () => Promise<void>
  edit: (text: string) => void
  job: Job
  busy: string
  send: (name: string, data?: unknown) => void
  run: (name: string, fn: () => Promise<void>) => Promise<void>
  tell: (text: string) => void
}) {
  const usbReady = job.usb?.reason === "ready" && job.usb.available
  const [label, setLabel] = useState("")
  const [revoking, setRevoking] = useState(false)
  const permission = useRef(0)
  const kind = job.componentKind ?? kindHint(job.name)
  const notesCount = Array.from(notes).length
  const tooLong = notesCount > notesLimit
  const [preview, setPreview] = useState("")
  const clientBusy = !!busy || revoking
  const blocked = clientBusy || !!job.live?.usb?.running
  const querying = hasQuery(job.profile)
  const shareTrial = sharesQuery(job)
  async function revoke() {
    if (revoking || !job.live) return
    setRevoking(true)
    permission.current++
    setPreview("")
    setLabel("")
    setReview(undefined)
    try {
      await task("revokeCapture")
      await sync()
      tell(local("已断开 AI 客户端。","已中斷 AI 用戶端連線。","AI client disconnected."))
    } catch (e) {
      tell(localizeMessage(e))
    } finally {
      setRevoking(false)
    }
  }
  function capture(name: "capture" | "usbCapture") {
    const current = permission.current
    void run(name, async () => {
      try {
        await task(name, { label: label.trim(), ...(name === "usbCapture" ? { action: "start" } : {}) })
        if (current === permission.current) setLabel("")
      } catch (e) {
        if (permission.current === current) throw e
      }
    })
  }
  async function stopCapture() {
    try {
      await task("usbCapture", { action: "stop" })
      await sync()
    } catch (e) {
      tell(localizeMessage(e))
    }
  }
  const queryOnly = job.canSample === false || job.live?.canCapture === false
  type Request = { profile: Profile; enable: boolean; tested: Job["tested"] }
  const [review, setReview] = useState<Request>()
  function submit({ profile, enable, tested }: Request) {
    const consent = hasQuery(profile) ? { profile, confirmQuery: true } : {}
    if (!enable) {
      if (!shareTrial) return send("retry", consent)
      void run("retry", async () => {
        await task("retry", { ...consent, label: label.trim() })
        setLabel("")
      })
    } else if (tested) send("approve", {
      ...consent,
      confirm: true,
      profile,
      percent: tested.percent,
      level: tested.level,
      batteries: tested.batteries ?? [],
    })
  }
  function request(enable: boolean) {
    if (!job.profile) return
    const action = { profile: job.profile, enable, tested: job.tested }
    if (querying) setReview(action)
    else submit(action)
  }
  useEffect(() => {
    if (review && JSON.stringify(review.profile) !== JSON.stringify(job.profile)) setReview(undefined)
  }, [job.profile, review])
  function sendToClient(kind: "prompt" | "config") {
    void run("client", () => copyForClient(kind))
  }
  async function copyForClient(kind: "prompt" | "config") {
      setPreview("")
      const current = permission.current
      const data = kind === "prompt" ? await task<HandOff>("external", { text: notes }) : await task<HandOff>("mcpConfig", {})
      if (permission.current !== current) return
      setPreview(data.prompt)
      await copy(kind === "prompt" ? data.prompt : JSON.stringify(data.config, null, 2))
      tell(
        kind === "prompt"
          ? t("提示词已复制。请粘贴给这台电脑上的 AI 客户端。")
          : t("已复制 MCP 配置。添加到客户端后，还需复制本次任务的提示词。"),
      )
  }
  const notesField = (
    <div className="grid min-w-0 gap-2">
      <div className="flex items-center justify-between gap-2 text-sm">
        <label htmlFor="device-notes">{t("设备备注")}</label>
        <span dir="ltr" className="text-xs tabular-nums text-muted">{notesCount} / {notesLimit}</span>
      </div>
      <TextArea
        id="device-notes"
        aria-describedby="device-note-hint"
        aria-invalid={tooLong}
        className="min-h-24 w-full resize-y shadow-none"
        variant="secondary"
        rows={4}
        placeholder={local(
          "可选。补充准确型号、协议依据或已去除隐私信息的回包样例。",
          "選填。補充確切型號、協定依據或已去除隱私資訊的回報範例。",
          "Optional. Include the exact model, protocol details or sanitized example replies.",
        )}
        value={notes}
        disabled={blocked}
        onChange={(e) => edit(e.target.value)}
      />
      <p id="device-note-hint" role={tooLong ? "alert" : undefined} className={tooLong ? "font-semibold" : ""}>
        {tooLong ? t("设备备注不能超过 12,000 个字符，请精简后重试。") : local(
          "本机 AI 客户端可读取保存后的内容，请勿填写密钥或个人信息。",
          "本機 AI 用戶端可讀取儲存後的內容，請勿填入金鑰或個人資訊。",
          "Your AI client can read saved notes. Leave out secrets and personal data.",
        )}
      </p>
    </div>
  )
  return (
    <>
      <Card className="bh-panel">
        <div className="bh-bar">
          <Cable size={20} />
          <div className="mr-auto">
            <h2>{job.name}</h2>
            <p>
              {id(job)} · {t("可读报告")} {job.reports}
            </p>
          </div>
          {job.tested && (
            <strong className="bh-percent">
              {formatReading(job.tested)}{job.tested.charging && <small> {t("充电中")}</small>}
            </strong>
          )}
        </div>
        <Feedback message={localizeMessage(job.log.at(-1) ?? "")} />
        {!!job.tested?.batteries?.length && <PartLevels kind={kind} cells={job.tested.batteries} />}
        {!!job.profile && (
          <>
            <div className="bh-bar">
              <RuleIcon profile={job.profile} />
              <div className="mr-auto flex-1 basis-48">
                <strong>{job.profile.name}</strong>
                <p>{t("读取间隔")} · {job.profile.intervalSec} s
                  {job.profile.source.batteries?.map((part,i) => <span key={i}> · {part.name}</span>)}
                </p>
              </div>
              <ProfileEditor profile={job.profile} disabled={blocked} onSave={async data => {
                await task("personalize", data)
                setReview(undefined)
                await sync()
              }} />
            </div>
            <p>{localizeMessage(job.evidence)}</p>
            {querying && <p>{queryHint()}</p>}
            {review && (
              <ConfirmTaskQuery
                profile={review.profile}
                enable={review.enable}
                retest
                disclosure={!review.enable && shareTrial && job.live ? queryDisclosure(label) : undefined}
                busy={blocked}
                cancel={() => setReview(undefined)}
                proceed={() => {
                  setReview(undefined)
                  submit(review)
                }}
              />
            )}
            <div className="bh-bar">
              <ExportProfile disabled={clientBusy} source={() => ({ profile: job.profile })} />
              {job.tested && (
                <Button
                  size="sm"
                  isDisabled={blocked}
                  onPress={() => request(true)}
                >
                  <Check size={15} />
                  {t("确认并加入监测")}
                </Button>
              )}
              {(!shareTrial || !job.tested) && (
                <Button
                  size="sm"
                  variant="secondary"
                  isDisabled={blocked}
                  onPress={() => request(false)}
                >
                  {querying ? local("核对查询并试读", "核對查詢並試讀", "Review and test") : t("重新试读")}
                </Button>
              )}
            </div>
          </>
        )}
        {job.log.length > 0 && (
          <details>
            <summary>{t("查看识别过程")}</summary>
            <p>{t("候选字段")} · {job.samples}</p>
            {job.log.map((entry, i) => (
              <p key={i}>{localizeMessage(entry)}</p>
            ))}
          </details>
        )}
      </Card>
      <Card className="bh-panel">
          <div className="bh-bar"><Terminal size={18}/><h2>{t("我的 AI 客户端")}</h2></div>
          {job.usb && <UsbAccess capability={job.usb} session={job.live?.usb} refresh={sync} />}
          <p>{usbReady ? local(
            "将提示词交给本机 AI 客户端。由 AI 按需监听厂商软件与接收器的通信、分析协议、生成配置并验证。复制不会启动监听。",
            "將提示詞交給本機 AI 用戶端。由 AI 按需監聽廠商軟體與接收器的通訊、分析協定、建立設定並驗證。複製不會啟動監聽。",
            "Give the prompt to your local AI client. It decides when to observe vendor traffic, analyze the protocol, build a profile and test it. Copying does not start capture."
          ) : local(
            "USBPcap 可用于分析厂商请求和回复。驱动未就绪时，AI 仍可读取设备主动提供的报告。",
            "USBPcap 可用於分析廠商請求與回覆。驅動程式未就緒時，AI 仍可讀取裝置主動提供的報告。",
            "USBPcap makes vendor requests and replies available for analysis. While it is unavailable, AI can still read reports provided directly by the device."
          )}</p>
          <details className="text-sm">
            <summary className="cursor-pointer">{t("设备备注")} · {local("可选","選用","Optional")}</summary>
            <div className="mt-3">{notesField}</div>
          </details>
          <div className="bh-bar">
            <Button size="sm" isDisabled={clientBusy || tooLong} onPress={() => sendToClient("prompt")}>
              <Copy size={15} />{t("复制提示词")}
            </Button>
            <Button size="sm" variant="secondary" isDisabled={clientBusy || tooLong} onPress={() => sendToClient("config")}>
              {t("复制 MCP 配置")}
            </Button>
          {job.live && <Button size="sm" variant="outline" isDisabled={revoking} onPress={() => void revoke()}>
            {local("断开 AI","中斷 AI","Disconnect AI")}
          </Button>}
          </div>
          <p className="text-xs text-muted">{local(
            "任务码仅交给可信客户端。客户端可读取此设备的完整厂商报告、试发有抓包依据的查询，并可能向模型服务商发送数据。暂停、断开或退出后失效。",
            "工作碼只交給可信用戶端。用戶端可讀取此裝置的完整廠商報告、試送有擷取依據的查詢，並可能向模型服務商傳送資料。暫停、中斷或退出後失效。",
            "Share the task code only with a trusted client. It can read full vendor reports, test captured queries and send data to its provider. Access ends on pause, disconnect or exit."
          )}</p>
          {preview && (
            <details>
              <summary>{t("查看提示词")}</summary>
              <TextArea
                aria-label={t("本机任务提示词")}
                readOnly
                className="mt-3 h-36 w-full"
                value={preview}
              />
            </details>
          )}
      </Card>
      {job.live && (
        <details className="text-sm">
          <summary className="cursor-pointer">{local("报告与通信记录","報告與通訊紀錄","Reports and traffic")}</summary>
          <CapturePanel
          device={job}
          busy={blocked}
          queryOnly={queryOnly}
          label={label}
          setLabel={setLabel}
          capture={() => capture("capture")}
          captureUsb={() => capture("usbCapture")}
          stopUsb={() => void stopCapture()}
          usbStarting={busy === "usbCapture"}
          test={() => request(false)}
          />
        </details>
      )}
    </>
  )
}
