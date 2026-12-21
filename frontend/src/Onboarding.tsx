import { ConfirmAction, Feedback } from "./Feedback"
import { copy } from "./clipboard"
import { useEffect, useRef, useState } from "react"
import { Button, Card, Input, TextArea, Tooltip } from "@heroui/react"
import { listen } from "@tauri-apps/api/event"
import {
  ArrowLeft,
  BookOpen,
  MessageSquarePlus,
  Bot,
  Cable,
  Check,
  ChevronRight,
  Copy,
  FileJson,
  LayoutGrid,
  FlaskConical,
  Monitor,
  RefreshCw,
  SlidersHorizontal,
  Terminal,
} from "lucide-react"
import { call, type Cell } from "./model"
import { formatReading } from "./reading"
import { local, type Profile, type Report } from "./multiProfile"
import { ConfirmTaskQuery, hasQuery, queryHint } from "./ReportPlan"
import { localizeMessage, t } from "./i18n"
import { ProfileLab, type LabSelection, labTitle, PartLevels } from "./ProfileLab"
import { PartsPicker, buildTitle, say, partName, kindHint, resolveNames } from "./PartsPicker"
import { Profiles } from "./Profiles"
import { UsbSetup, type UsbCapability } from "./UsbCapture"
import { CapturePanel, sharesQuery, tokenChanged, queryDisclosure, type LiveReports } from "./CapturePanel"
import { formatName, AISettings, service, type Service } from "./AI"

type Device = { name: string; vid: number; pid: number; ambiguous?: boolean }
type Row = { id: string; enabled: boolean; profile: { name: string; source: Device } }
type Job = Device & {
  active: true
  reports: number
  reportOptions?: Report[]
  live?: LiveReports | null
  usb?: UsbCapability
  canSample?: boolean
  suggestedSource?: "review" | "observeVendor" | "compareReports"
  samples: number
  references: number[]
  referenceProgress?: { name: string; state: "missing" | "needsChange" | "ambiguous" | "unique" | "incomplete" | "noMatch"; matches: number }[]
  components?: string[]
  componentKind?: string | null
  componentReferences?: { name: string; percent: number }[]
  notes: string
  tested: { percent: number; level?: string; charging: boolean; batteries?: Cell[] } | null
  profile: Profile | null
  evidence: string
  log: string[]
  external: boolean
  answer: string
  watching: boolean
}
type State = { active: false; pending?: string } | Job
type HandOff = { prompt: string; config: object }
const notesLimit = 12000
const task = <T = State,>(action: string, data: unknown = {}) =>
  call<T>("assistant", { scope: "task", action, data })
const profiles = <T,>(action: string, data: unknown = {}) => call<T>("profiles", { action, data })
const hex = (x: number) => x.toString(16).toUpperCase().padStart(4, "0")
const id = (d: Device) => hex(d.vid) + ":" + hex(d.pid)

export function Onboarding({ demo, help, request }: { demo: boolean; help: () => void; request: (ids: string) => void }) {
  const [mode, open] = useState<"auto" | "advanced" | "import" | "lab" | "template">("auto")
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
          initialProfile={mode === "template" ? draft?.profile : undefined}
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
            <span className="mr-auto">{t("暂停后，本机保留进度 7 天。")}</span>
            <Button
              size="sm"
              variant="secondary"
              isDisabled={blocked && busy !== "ai"}
              onPress={() => {
                if (busy === "ai") void service("cancel").catch((e) => tell(localizeMessage(e)))
                else send("pause", { text: notesDraft ?? state.notes })
              }}
            >
              {busy === "ai" ? t("停止分析") : t("暂停任务")}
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
                      <div key={r.id} className="bh-bar">
                        <div className="mr-auto">
                          <strong>{r.profile.name}</strong>
                          <p>
                            {id(r.profile.source)} · {r.enabled ? t("已启用") : t("已停用")}
                          </p>
                        </div>
                        {i ? (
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
                        ) : (
                          <Button
                            size="sm"
                            variant="secondary"
                            isDisabled={blocked}
                            onPress={() =>
                              void run("export", async () => {
                                await copy(JSON.stringify(await profiles("export", { id: r.id }), null, 2))
                                tell(t("已复制设备配置，可在另一台电脑上导入。"))
                              })
                            }
                          >
                            <Copy size={14} />
                            {t("复制配置")}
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

const methods = [
  ["ai", "内置 AI", "用自己的 API Key 分析", Bot],
  ["client", "我的 AI 客户端", "交给能操作电脑的 AI", Terminal],
] as const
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
  const [selected, choose] = useState<string>(
    job.watching ? "reference" : job.external ? "client" : job.answer ? "ai"
      : !job.profile && (job.references.length || job.componentReferences?.length) ? "reference" : "",
  )
  const owner = job.live?.recipient === "builtin" ? "ai" : job.live?.recipient
  const method = owner ?? selected
  const recipient = method === "ai" ? "builtin" : "client"
  const [label, setLabel] = useState("")
  const [revoking, setRevoking] = useState(false)
  const permission = useRef(0)
  const [reference, input] = useState("")
  const [parts, selectParts] = useState<string[]>(job.components ?? [])
  const [part, selectPart] = useState(job.components?.[0] ?? "")
  const multi = parts.length > 0
  const previousKind = job.componentKind ?? kindHint(job.name)
  const [kind, setKind] = useState(previousKind)
  const switched =
    kind !== previousKind ||
    parts.length !== (job.components?.length ?? 0) ||
    parts.some((name, i) => job.components?.[i] !== name)
  const notesCount = Array.from(notes).length
  const tooLong = notesCount > notesLimit
  const [preview, setPreview] = useState("")
  const [model, setModel] = useState<Service>()
  const [configure, config] = useState(false)
  const blocked = !!busy || revoking || !!job.live?.usb?.running
  const querying = hasQuery(job.profile)
  const shareTrial = sharesQuery(job) && (job.live?.remaining ?? 0) > 0
  function grant(reports: number[], usb: boolean, baseUrl?: string) {
    void run("grantCapture", async () => {
      await task("grantCapture", {
        recipient, reports, confirm: true,
        ...(usb ? { usb: true } : {}),
        ...(recipient === "builtin" ? { baseUrl } : {}),
      })
      permission.current++
      setPreview("")
      setLabel("")
      if (recipient === "client" || job.external) tell(tokenChanged())
    })
  }
  async function revoke() {
    if (revoking || !job.live) return
    setRevoking(true)
    permission.current++
    setPreview("")
    setLabel("")
    setReview(undefined)
    try {
      // Revocation must not wait for a running model or a slow capture.
      if (busy === "ai" || (owner === "ai" && model?.running)) void service("cancel").catch(() => {})
      await task("revokeCapture")
      await sync()
      tell(tokenChanged())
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
  useEffect(() => {
    if (method !== "ai") return
    let stopped = false
    const update = () =>
      void service("get")
        .then((s) => {
          if (!stopped) setModel(s)
        })
        .catch((e) => {
          if (!stopped) tell(localizeMessage(e))
        })
    update()
    const timer = setInterval(update, 1400)
    return () => {
      stopped = true
      clearInterval(timer)
    }
  }, [method])
  function sendToClient(kind: "prompt" | "config") {
    void run("client", async () => {
      setPreview("")
      const current = permission.current
      const data = await task<HandOff>("external", { text: notes })
      if (permission.current !== current) return
      setPreview(data.prompt)
      await copy(kind === "prompt" ? data.prompt : JSON.stringify(data.config, null, 2))
      tell(
        kind === "prompt"
          ? t("提示词已复制。请粘贴给这台电脑上的 AI 客户端。")
          : t("已复制 MCP 配置。添加到客户端后，还需复制本次任务的提示词。"),
      )
    })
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
        disabled={blocked || (method === "ai" && model?.running)}
        onChange={(e) => edit(e.target.value)}
      />
      <p id="device-note-hint" role={tooLong ? "alert" : undefined} className={tooLong ? "font-semibold" : ""}>
        {tooLong ? t("设备备注不能超过 12,000 个字符，请精简后重试。") : local(
          "两种 AI 共用本次任务的备注。已授权的客户端可读取保存后的内容，请勿填写密钥或个人信息。",
          "兩種 AI 共用本次工作的備註。已授權的用戶端可讀取儲存後的內容，請勿填入金鑰或個人資訊。",
          "Both AI options share these notes. Authorized clients can read saved notes. Leave out secrets and personal data.",
        )}
      </p>
    </div>
  )
  const progress = job.referenceProgress?.find(g => g.name === (multi ? part : ""))
  const readings = multi ? (job.componentReferences ?? []).filter(r => r.name === part).map(r => r.percent) : job.references
  const duplicate = readings.includes(Number(reference)) && !switched
  const valid = /^([1-9][0-9]?|100)$/.test(reference) && !duplicate
  const canCompare = job.watching || (!queryOnly && !querying && job.reports > 0 && !owner)
  const [showMethods, setShowMethods] = useState(false)
  const comparing = canCompare && method === "reference" && (!job.tested || showMethods || job.watching)
  const needsHelp = !job.profile || comparing || (!!method && method !== "reference") || showMethods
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
        {job.watching && <p role="status">{t("正在比对")}</p>}
        {queryOnly && !job.live && !job.profile ? <p>{local(
          "已找到接收器。这个接口不能直接读电量。选择 AI 后，在「选择报告」里勾选观察厂商通信。开始监听，再打开厂商软件或网页并连接设备。",
          "已找到接收器。這個介面無法直接讀取電量。選擇 AI 後，在「選擇報告」勾選觀察廠商通訊。開始監聽，再開啟廠商軟體或網頁並連接裝置。",
          "Receiver detected. Direct reads are unavailable. Choose an AI, then select reports and enable vendor traffic. Start listening before connecting in the vendor app or website."
        )}</p> : job.suggestedSource === "observeVendor" && !job.live && !job.profile && !comparing ?
          <p>{local(
            "未找到明确的电量字段。若厂商软件能显示电量，建议选择 AI 并授权观察厂商通信。也可直接采样。",
            "未找到明確的電量欄位。若廠商軟體能顯示電量，建議選擇 AI 並授權觀察廠商通訊。也可直接取樣。",
            "No clear battery field yet. If the vendor app shows battery readings, choose an AI and allow vendor traffic. Direct sampling is also available."
          )}</p> : <Feedback message={localizeMessage(job.log.at(-1) ?? "")} />}
        {!!job.tested?.batteries?.length && <PartLevels kind={kind} cells={job.tested.batteries} />}
        {!!job.profile && (
          <>
            <p>{localizeMessage(job.evidence)}</p>
            {querying && <p>{queryHint()}</p>}
            {review && (
              <ConfirmTaskQuery
                profile={review.profile}
                enable={review.enable}
                retest
                disclosure={!review.enable && shareTrial && job.live ? queryDisclosure(job.live.recipient, label) : undefined}
                busy={blocked || job.watching || (review.enable && switched)}
                cancel={() => setReview(undefined)}
                proceed={() => {
                  setReview(undefined)
                  submit(review)
                }}
              />
            )}
            <div className="bh-bar">
              {job.tested && (
                <Button
                  size="sm"
                  isDisabled={blocked || job.watching || switched}
                  onPress={() => request(true)}
                >
                  <Check size={15} />
                  {t("确认并加入监测")}
                </Button>
              )}
              {!shareTrial && (
                <Button
                  size="sm"
                  variant="secondary"
                  isDisabled={blocked || job.watching}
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
      {!needsHelp && <Button size="sm" className="self-start" variant="ghost" onPress={() => setShowMethods(true)}>
        {t("读数不符？换一种方式验证")}
      </Button>}
      {needsHelp && <>
      <h2>{local("选择 AI 协助分析", "選擇 AI 協助分析", "Choose an AI to analyze the device")}</h2>
      <div className="bh-methods">
        {methods.map(([key, title, desc, Icon]) => (
          <Button
            key={key}
            variant="secondary"
            aria-pressed={method === key}
            isDisabled={blocked || job.watching || (!!owner && owner !== key)}
            onPress={() => choose(method === key && !owner ? "" : key)}
          >
            <Icon size={19} />
            <span>
              {t(title)}
              <small>{t(desc)}</small>
            </span>
          </Button>
        ))}
      </div>
      {canCompare && (!job.tested || showMethods) && (!method || comparing) && (
        <Button variant="ghost" size="sm" className="self-start" isDisabled={blocked || job.watching}
          aria-expanded={comparing} onPress={() => choose(comparing ? "" : "reference")}>
          <Monitor size={15} />
          {comparing ? local("收起本地比对","收起本機比對","Hide local comparison") :
            local("能看到准确的百分比？试试本地比对", "看得到確切百分比？試試本機比對", "Know the exact percentage? Compare locally")}
        </Button>
      )}
      </>}
      {(method === "ai" || method === "client") && (
        <CapturePanel
          key={method}
          device={job}
          recipient={recipient}
          api={model?.model && !configure ? model.baseUrl : undefined}
          busy={blocked || job.watching || (method === "ai" && !!model?.running)}
          revoking={revoking}
          queryOnly={queryOnly}
          label={label}
          setLabel={setLabel}
          grant={grant}
          refresh={sync}
          revoke={() => void revoke()}
          capture={() => capture("capture")}
          captureUsb={() => capture("usbCapture")}
          stopUsb={() => void stopCapture()}
          usbStarting={busy === "usbCapture"}
          test={() => request(false)}
        />
      )}
      {comparing && (
        <Card className="bh-panel">
          <h2>{t("厂商软件比对")}</h2>
          <p>{local(
            "仅适用于设备直接上报百分比的情况。第一次只能找出可能的位置，电量变化后还要再比对。需要厂商命令、只有格数或只显示低电时，请改用 AI 分析。",
            "僅適用於裝置直接回報百分比的情況。第一次只能找出可能的位置，電量變化後還要再比對。需要廠商指令、只有格數或只顯示低電時，請改用 AI 分析。",
            "For devices that report a percentage directly. Compare again when the level changes to narrow down possible fields. Use AI for vendor commands, bars or low-battery flags."
          )}</p>
          <details open={multi || undefined}>
          <summary>{local("设备有多块电池？", "裝置有多顆電池？", "Multiple batteries?")}</summary>
          <div className="mt-3 grid gap-3">
          <PartsPicker
            names={parts}
            kind={kind}
            onKindChange={setKind}
            disabled={blocked || job.watching}
            onChange={(order, focus) => {
              const names = resolveNames(parts, order)
              selectParts(names)
              selectPart(names[focus] ?? "")
              input("")
            }}
          />
          {!!parts.length && (
            <Button
              className="self-start"
              size="sm"
              variant="ghost"
              isDisabled={blocked || job.watching}
              onPress={() => {
                selectParts([])
                selectPart("")
                input("")
              }}
            >
              {say("切回单电池", "Switch to single battery", "切回單電池")}
            </Button>
          )}
          </div></details>
          {switched && (!!job.components?.length || !!job.references.length) && (
            <p>
              {!multi && job.components?.length
                ? say(
                    "先手动比对一次单电池读数，即可清除多部件参考值并使用窗口比对。",
                    "Compare a single reading manually to clear the part references and enable window comparison.",
                    "先手動比對一次單電池讀數，即可清除多部件參考值並使用視窗比對。",
                  )
                : say(
                    "下次比对会保留同名部件的读数。新增或改名后需重新比对。",
                    "The next comparison keeps readings for matching names. Collect new readings for added or renamed parts.",
                    "下次比對會保留同名部件的讀數。新增或改名後需重新比對。",
                  )}
            </p>
          )}
          {multi ? (
            <>
              <p>
                {say(
                  "选择一个部件，对照厂商软件输入它此刻的电量。每个部件至少提供两次不同读数，全部匹配后会一起试读。",
                  "Select a part and enter its current reading from the vendor app. Provide two different values per part. Once all match, BatteryHub tests them together.",
                  "選擇一個部件，對照廠商軟體輸入此刻的電量。每個部件至少提供兩次不同讀數，全部匹配後會一起試讀。",
                )}
              </p>
              <div className="bh-bar">
                {parts.map((name) => (
                  <Button
                    size="sm"
                    key={name}
                    isDisabled={blocked}
                    aria-pressed={name === part}
                    variant={name === part ? "primary" : "secondary"}
                    onPress={() => {
                      selectPart(name)
                      input("")
                    }}
                  >
                    {partName(name, kind)}
                    {job.componentReferences
                      ?.filter((item) => item.name === name)
                      .map((item) => item.percent + "%")
                      .join(" / ")}
                  </Button>
                ))}
              </div>
            </>
          ) : null}
          {progress && progress.state !== "missing" && <div role="status" className="rounded-xl bg-default px-4 py-3">
            <strong>{readings.map(n => n + "%").join(" → ")} · {progress.matches} {t("处匹配")}</strong>
            <p>{progress.state === "incomplete" ? local("部分报告未读到，无法排除其他位置。请检查连接或使用 AI。","部分報告未讀到，無法排除其他位置。請檢查連線或使用 AI。","Some reports are missing. Check the connection or use AI.")
              : progress.state === "noMatch" ? local("没有位置跟随电量变化，请改用 AI 分析通信。","沒有位置跟隨電量變化，請改用 AI 分析通訊。","No field tracked the readings. Use AI to analyze the traffic.")
              : progress.state === "unique" ? local("仅剩一个候选位置。核对其他部件和实际试读结果。","僅剩一個候選位置。核對其他部件和實際試讀結果。","One candidate remains. Check the other parts and test reading.")
              : progress.state === "ambiguous" ? local("多个位置同时变化，暂时无法确定。请等待另一个电量值。","多個位置同時變化，暫時無法確定。請等待另一個電量值。","Multiple fields still match. Compare another distinct reading.")
              : t("等电量变化后，输入新的百分比，再比对一次。")}</p>
          </div>}
          {!job.watching && (
            <div>
              <strong>{multi ? partName(part, kind) + " · " + t("参考电量") : t("参考电量")}</strong>
              <div className="bh-bar mt-3">
                <Input
                  aria-label={t("参考电量")}
                  className="max-w-48"
                  inputMode="numeric"
                  placeholder={t("当前电量 1–100")}
                  value={reference}
                  onChange={(e) => input(e.target.value.trim())}
                />
                <Button
                  variant="secondary"
                  size="sm"
                  isDisabled={blocked || !valid}
                  onPress={() => {
                    send("reference", {
                      percent: Number(reference),
                      kind,
                      ...(multi ? { component: part, components: parts } : {}),
                    })
                    input("")
                  }}
                >
                  {t("比对一次")}
                </Button>
              </div>
              {duplicate && <p role="status">{t("等电量变化后，输入新的百分比，再比对一次。")}</p>}
            </div>
          )}
          {!multi && <details open={job.watching || undefined}>
            <summary>{t("开始窗口比对")}</summary>
              <p>
                {t(
                  "打开厂商软件，让窗口里只显示这台设备的电量。点击后请在 5 秒内切换到它。BatteryHub 将在本机每分钟读取该窗口的电量文字，直到找到唯一匹配或任务结束。",
                )}
              </p>
              <div className="bh-bar">
                <Button
                  size="sm"
                  isDisabled={blocked || !!job.components?.length}
                  onPress={() => (job.watching ? send("unwatch") : send("watch", { kind }))}
                >
                  {job.watching ? t("停止比对") : t("开始窗口比对")}
                </Button>
                <span>
                  {job.references.length
                    ? t("已比对") + " " + job.references.map((n) => n + "%").join(" / ")
                    : t("至少需要两次不同的电量读数")}
                </span>
              </div>
          </details>}
        </Card>
      )}
      {method === "ai" && (
        <>
          {model && (!model.model || configure) && (
            <AISettings
              demo={false}
              changed={(s) => {
                setModel(s)
                config(false)
              }}
            />
          )}
          {model?.model && !configure && (
            <Card className="bh-panel">
              <div className="bh-bar">
                <h2 className="mr-auto">{model.model}</h2>
                <Button
                  size="sm"
                  variant="ghost"
                  isDisabled={blocked || model.running || !!job.live}
                  onPress={() => config(true)}
                >
                  {t("更改配置")}
                </Button>
              </div>
              <p>
                {formatName(model.format)} · {t("API 地址")} <bdi>{model.baseUrl}</bdi>
                <br />
                {t(
                  "分析时会向该地址发送这台设备的接口信息、候选读数、下方备注和工具结果。服务商可能计费。请勿填入密钥或隐私信息。",
                )}
              </p>
              {notesField}
              <div className="bh-bar">
                {model.running || busy === "ai" ? (
                  <Button
                    size="sm"
                    onPress={() => void service("cancel").catch((e) => tell(localizeMessage(e)))}
                  >
                    {t("停止分析")}
                  </Button>
                ) : (
                  <Button
                    size="sm"
                    isDisabled={blocked || tooLong}
                    onPress={() =>
                      void run("ai", async () => {
                        const current = permission.current
                        await task("notes", { text: notes })
                        if (permission.current === current) await task("ai")
                      })
                    }
                  >
                    {t("开始分析")}
                  </Button>
                )}
                {model.requests > 0 && (
                  <span>
                    {t("请求次数")} {model.requests} · {t("工具调用次数")} {model.toolCalls}
                    {model.totalTokens > 0 && (
                      <>
                        {" "}
                        · {t("Token 用量")} {model.totalTokens}
                      </>
                    )}
                  </span>
                )}
              </div>
              {job.answer && <p className="whitespace-pre-wrap">{job.answer}</p>}
            </Card>
          )}
        </>
      )}
      {method === "client" && (
        <Card className="bh-panel">
          <h2>{t("让本机 AI 接手")}</h2>
          <p>
            {t(
              "把提示词粘贴给能运行本机命令的 Codex、Claude 等客户端。AI 可以对当前设备取样、比对和试读，结果会自动回到这里。一般无需配置 MCP。",
            )}
          </p>
          <p>
            {t(
              "提示词含本机路径和临时授权，仅交给可信客户端。任务创建 30 分钟后失效，暂停或结束也会撤销授权。",
            )}
          </p>
          {notesField}
          <div className="bh-bar">
            <Button size="sm" isDisabled={blocked || tooLong} onPress={() => sendToClient("prompt")}>
              <Copy size={15} />
              {t("复制提示词")}
            </Button>
            <Button size="sm" variant="secondary" isDisabled={blocked || tooLong} onPress={() => sendToClient("config")}>
              {t("复制 MCP 配置")}
            </Button>
          </div>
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
      )}
    </>
  )
}
