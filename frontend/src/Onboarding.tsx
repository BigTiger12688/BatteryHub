import { useEffect, useRef, useState } from "react"
import { Button, Card, Input, TextArea } from "@heroui/react"
import { listen } from "@tauri-apps/api/event"
import {
  ArrowLeft,
  BookOpen,
  Bot,
  Cable,
  Check,
  ChevronRight,
  Copy,
  FileJson,
  Monitor,
  RefreshCw,
  SlidersHorizontal,
  Terminal,
} from "lucide-react"
import { call } from "./model"
import { Profiles } from "./Profiles"
import { AISettings, service, type Service } from "./AI"

type Device = { name: string; vid: number; pid: number; ambiguous?: boolean }
type Row = { id: string; enabled: boolean; profile: { name: string; source: Device } }
type Job = Device & {
  active: true
  reports: number
  samples: number
  references: number[]
  notes: string
  tested: { percent: number; charging: boolean } | null
  profile: unknown
  evidence: string
  log: string[]
  external: boolean
  answer: string
  watching: boolean
}
type State = { active: false; pending?: string } | Job
type HandOff = { prompt: string; config: object }
const task = <T = State,>(action: string, data: unknown = {}) =>
  call<T>("assistant", { scope: "task", action, data })
const profiles = <T,>(action: string, data: unknown = {}) => call<T>("profiles", { action, data })
const hex = (x: number) => x.toString(16).toUpperCase().padStart(4, "0")
const id = (d: Device) => hex(d.vid) + ":" + hex(d.pid)

async function copy(text: string) {
  try {
    await navigator.clipboard.writeText(text)
  } catch {
    const el = document.createElement("textarea")
    el.value = text
    el.style.position = "fixed"
    el.style.opacity = "0"
    document.body.append(el)
    try {
      el.select()
      if (!document.execCommand("copy")) throw Error("复制失败，请检查剪贴板权限。")
    } finally {
      el.remove()
    }
  }
}

export function Onboarding({ demo, help }: { demo: boolean; help: () => void }) {
  const [mode, open] = useState<"auto" | "advanced" | "import">("auto")
  const [state, show] = useState<State>({ active: false })
  const [devices, list] = useState<Device[]>([])
  const [personal, save] = useState<Row[]>([])
  const [library, official] = useState<Row[]>([])
  const [scanning, scan] = useState(false)
  const [busy, work] = useState("")
  const [message, tell] = useState("")
  const [confirm, ask] = useState(false)
  const sequence = useRef(0)
  const loaded = useRef(0)
  const [ready, setReady] = useState(demo)
  const blocked = !!busy || !ready || demo
  async function sync() {
    const version = ++sequence.current
    const next = await task("state")
    if (version === sequence.current) {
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
        if (user.some((r) => id(r.profile.source) === key)) continue
        if (!found.has(key) || d.ambiguous) found.set(key, d)
      }
      if (token === loaded.current) list([...found.values()])
    } catch (e) {
      tell(String(e))
    } finally {
      if (token === loaded.current) scan(false)
    }
  }
  useEffect(() => {
    if (demo || mode !== "auto") return
    void sync().catch((e) => tell(String(e)))
    if (state.active) {
      let polling = false
      const timer = setInterval(() => {
        if (polling) return
        polling = true
        void sync()
          .catch((e) => tell(String(e)))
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
  }, [demo, mode, state.active])
  async function run(name: string, fn: () => Promise<void>) {
    if (busy) return
    work(name)
    tell("")
    ask(false)
    try {
      await fn()
    } catch (e) {
      tell(String(e))
    } finally {
      try {
        if (!demo) await sync()
      } catch (e) {
        tell(String(e))
      }
      work("")
    }
  }
  function send(name: string, data: unknown = {}) {
    void run(name, async () => {
      const result = await task<{ official?: boolean } | null>(name, data)
      if (result?.official) {
        tell("已匹配设备库。请到设备总览查看电量。")
        void refresh()
      }
      if (name === "approve") tell("已加入监测。设备总览会在下次刷新时显示电量。")
    })
  }
  if (mode !== "auto")
    return (
      <div className="bh-stack">
        <div>
          <Button
            variant="ghost"
            size="sm"
            onPress={() => {
              open("auto")
              tell("")
            }}
          >
            <ArrowLeft size={15} />
            返回自动识别
          </Button>
        </div>
        <Profiles demo={demo} importFirst={mode === "import"} />
      </div>
    )
  const discard = confirm ? (
    <>
      <span>删除这次识别记录？</span>
      <Button size="sm" variant="secondary" onPress={() => send("cancel")}>
        确认删除
      </Button>
      <Button size="sm" variant="ghost" onPress={() => ask(false)}>
        保留
      </Button>
    </>
  ) : (
    <Button size="sm" variant="ghost" isDisabled={blocked} onPress={() => ask(true)}>
      放弃任务
    </Button>
  )
  return (
    <div className="bh-stack">
      <div className="bh-bar">
        <p className="mr-auto">
          {state.active
            ? "核对读数后，再把设备加入监测。"
            : "已支持的设备会自动出现在总览中。这里用于接入新设备。"}
        </p>
        <Button size="sm" variant="ghost" onPress={help}>
          <BookOpen size={15} />
          使用帮助
        </Button>
      </div>
      {message && (
        <div role="status" className="bh-message">
          {message}
        </div>
      )}
      {state.active ? (
        <>
          <Session job={state} busy={busy} send={send} run={run} tell={tell} />
          <div className="bh-bar">
            <span className="mr-auto">暂停后，本机保留进度 7 天。</span>
            <Button
              size="sm"
              variant="secondary"
              isDisabled={blocked && busy !== "ai"}
              onPress={() => {
                if (busy === "ai") void service("cancel")
                else send("pause")
              }}
            >
              {busy === "ai" ? "停止分析" : "暂停任务"}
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
                  <p>上次的识别尚未完成，请接回同一台设备。</p>
                </div>
                <Button size="sm" isDisabled={blocked} onPress={() => send("resume")}>
                  继续识别
                </Button>
                {discard}
              </div>
            </Card>
          )}
          <Card className="bh-panel">
            <div className="bh-bar">
              <h2 className="mr-auto">选择设备</h2>
              <Button
                size="sm"
                variant="ghost"
                isDisabled={scanning || !!busy || demo}
                onPress={() => {
                  tell("")
                  void sync()
                  void refresh()
                }}
              >
                <RefreshCw size={14} className={scanning ? "animate-spin" : ""} />
                重新扫描
              </Button>
            </div>
            <p>
              插入 USB 接收器，唤醒设备。选中后只读取该设备开放的状态数据。蓝牙设备请先在 Windows 中配对。
            </p>
            {!devices.length ? (
              <div className="bh-blank">
                <Cable size={26} />
                <strong>
                  {demo ? "演示模式不会扫描硬件" : scanning ? "正在查找接收器…" : "暂时没有可添加的设备"}
                </strong>
                <p>
                  {demo
                    ? "可在使用帮助里查看完整接入步骤。"
                    : "检查接收器是否插好。已识别的设备和不提供可用接口的设备不会列在这里。"}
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
                        {d.ambiguous ? " · 请先拔掉另一个同型号接收器" : ""}
                      </p>
                    </div>
                    <Button
                      size="sm"
                      isDisabled={blocked || !!state.pending || d.ambiguous}
                      onPress={() => send("start", { vid: d.vid, pid: d.pid })}
                    >
                      {busy === "start" ? "识别中…" : "自动识别"}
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
              导入配置
            </Button>
            <Button size="sm" variant="ghost" isDisabled={!!busy} onPress={() => open("advanced")}>
              <SlidersHorizontal size={15} />
              高级管理
            </Button>
          </div>
          {[personal, library].map(
            (rows, i) =>
              rows.length > 0 && (
                <Card key={i} className="bh-panel">
                  <h2>{i ? "设备库规则" : "个人规则"}</h2>
                  <div className="bh-rows">
                    {rows.map((r) => (
                      <div key={r.id} className="bh-bar">
                        <div className="mr-auto">
                          <strong>{r.profile.name}</strong>
                          <p>
                            {id(r.profile.source)} · {r.enabled ? "已启用" : "已停用"}
                          </p>
                        </div>
                        {i ? (
                          <Button
                            size="sm"
                            variant="secondary"
                            isDisabled={blocked}
                            onPress={() =>
                              void run("toggle", async () =>
                                official(
                                  await profiles("toggleOfficial", { id: r.id, enabled: !r.enabled }),
                                ),
                              )
                            }
                          >
                            {r.enabled ? "停用" : "启用"}
                          </Button>
                        ) : (
                          <Button
                            size="sm"
                            variant="secondary"
                            isDisabled={blocked}
                            onPress={() =>
                              void run("export", async () => {
                                await copy(
                                  JSON.stringify(await profiles("export", { id: r.id }), null, 2),
                                )
                                tell("已复制设备配置，可在另一台电脑上导入。")
                              })
                            }
                          >
                            <Copy size={14} />
                            复制配置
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
  ["reference", "厂商软件比对", "能在其他地方看到电量", Monitor],
  ["ai", "内置 AI", "用自己的 API Key 分析", Bot],
  ["client", "我的 AI 客户端", "交给能操作电脑的 AI", Terminal],
] as const
function Session({
  job,
  busy,
  send,
  run,
  tell,
}: {
  job: Job
  busy: string
  send: (name: string, data?: unknown) => void
  run: (name: string, fn: () => Promise<void>) => Promise<void>
  tell: (text: string) => void
}) {
  const [method, choose] = useState<string>(
    job.watching ? "reference" : job.external ? "client" : job.answer ? "ai" : "",
  )
  const [reference, input] = useState("")
  const [notes, edit] = useState(job.notes)
  const [handoff, receive] = useState<HandOff>()
  const [model, setModel] = useState<Service>()
  const [configure, config] = useState(false)
  const blocked = !!busy
  useEffect(() => {
    if (method !== "ai") return
    let stopped = false
    const update = () =>
      void service("get")
        .then((s) => {
          if (!stopped) setModel(s)
        })
        .catch((e) => tell(String(e)))
    update()
    const timer = setInterval(update, 1400)
    return () => {
      stopped = true
      clearInterval(timer)
    }
  }, [method])
  function sendToClient(kind: "prompt" | "config") {
    void run("client", async () => {
      const data = handoff ?? (await task<HandOff>("external"))
      receive(data)
      await copy(kind === "prompt" ? data.prompt : JSON.stringify(data.config, null, 2))
      tell(
        kind === "prompt"
          ? "提示词已复制。请粘贴给这台电脑上的 AI 客户端。"
          : "已复制 MCP 配置。添加到客户端后，还需复制本次任务的提示词。",
      )
    })
  }
  const valid = /^([1-9][0-9]?|100)$/.test(reference)
  return (
    <>
      <Card className="bh-panel">
        <div className="bh-bar">
          <Cable size={20} />
          <div className="mr-auto">
            <h2>{job.name}</h2>
            <p>
              {id(job)} · {job.reports} 个可读报告 · {job.samples} 个候选字段
            </p>
          </div>
          {job.tested && (
            <strong className="bh-percent">
              {job.tested.percent}%{job.tested.charging && <small> 充电中</small>}
            </strong>
          )}
        </div>
        <p role="status">
          {job.watching ? "正在比对 · " : ""}
          {job.log.at(-1)}
        </p>
        {!!job.profile && (
          <>
            <p>{job.evidence}</p>
            <div className="bh-bar">
              {job.tested && (
                <Button
                  size="sm"
                  isDisabled={blocked || job.watching}
                  onPress={() =>
                    send("approve", { confirm: true, profile: job.profile, percent: job.tested?.percent })
                  }
                >
                  <Check size={15} />
                  确认并加入监测
                </Button>
              )}
              <Button
                size="sm"
                variant="secondary"
                isDisabled={blocked || job.watching}
                onPress={() => send("retry")}
              >
                重新试读
              </Button>
            </div>
          </>
        )}
        {job.log.length > 1 && (
          <details>
            <summary>查看识别过程</summary>
            {job.log.map((entry, i) => (
              <p key={i}>{entry}</p>
            ))}
          </details>
        )}
      </Card>
      <h2>{job.tested ? "读数不符？换一种方式验证" : "还需要一些线索"}</h2>
      <div className="bh-methods">
        {methods.map(([key, title, desc, Icon]) => (
          <Button
            key={key}
            variant="secondary"
            aria-pressed={method === key}
            isDisabled={blocked || job.watching}
            onPress={() => choose(key)}
          >
            <Icon size={19} />
            <span>
              {title}
              <small>{desc}</small>
            </span>
          </Button>
        ))}
      </div>
      {method === "reference" && (
        <Card className="bh-panel">
          <h2>对照厂商显示的电量</h2>
          <p>
            打开厂商软件，让窗口里只显示这台设备的电量。点击后请在 5 秒内切换到它。BatteryHub
            将在本机每分钟读取该窗口的电量文字，直到找到唯一匹配或任务结束。
          </p>
          <div className="bh-bar">
            <Button
              size="sm"
              isDisabled={blocked}
              onPress={() => send(job.watching ? "unwatch" : "watch")}
            >
              {job.watching ? "停止比对" : "开始窗口比对"}
            </Button>
            <span>
              {job.references.length
                ? "已比对 " + job.references.map((n) => n + "%").join("、")
                : "至少需要两次不同的电量读数"}
            </span>
          </div>
          {!job.watching && (
            <details>
              <summary>从手机或设备屏幕看到电量？</summary>
              <div className="bh-bar mt-3">
                <Input
                  aria-label="参考电量"
                  className="max-w-48"
                  inputMode="numeric"
                  placeholder="当前电量 1–100"
                  value={reference}
                  onChange={(e) => input(e.target.value.trim())}
                />
                <Button
                  variant="secondary"
                  size="sm"
                  isDisabled={blocked || !valid}
                  onPress={() => {
                    send("reference", { percent: Number(reference) })
                    input("")
                  }}
                >
                  比对一次
                </Button>
              </div>
              <p>等电量变化后再输入一次。无法确定时可暂停任务，稍后继续。</p>
            </details>
          )}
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
                  isDisabled={blocked || model.running}
                  onPress={() => config(true)}
                >
                  更改配置
                </Button>
              </div>
              <p>
                分析时会把这台设备的接口信息、候选读数、下方备注和工具结果发给 {model.baseUrl}
                。服务商可能计费。请勿填入密钥或隐私信息。
              </p>
              <TextArea
                aria-label="设备备注"
                placeholder="可选，补充准确型号、厂商协议说明或已知的电量显示方式。"
                value={notes}
                maxLength={2000}
                disabled={blocked || model.running}
                onChange={(e) => edit(e.target.value)}
              />
              <div className="bh-bar">
                {model.running || busy === "ai" ? (
                  <Button size="sm" onPress={() => void service("cancel")}>
                    停止分析
                  </Button>
                ) : (
                  <Button
                    size="sm"
                    isDisabled={blocked}
                    onPress={() =>
                      void run("ai", async () => {
                        await task("notes", { text: notes })
                        await task("ai")
                      })
                    }
                  >
                    开始分析
                  </Button>
                )}
                {model.requests > 0 && (
                  <span>
                    {model.requests} 次请求 · {model.toolCalls} 次工具调用
                    {model.totalTokens > 0 ? " · " + model.totalTokens + " tokens" : ""}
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
          <h2>让本机 AI 接手</h2>
          <p>
            把提示词粘贴给能运行本机命令的 Codex、Claude 等客户端。AI
            可以对当前设备取样、比对和试读，结果会自动回到这里。一般无需配置 MCP。
          </p>
          <p>
            提示词含本机路径和临时授权，仅交给可信客户端。任务创建 30 分钟后失效，暂停或结束也会撤销授权。
          </p>
          <div className="bh-bar">
            <Button size="sm" isDisabled={blocked} onPress={() => sendToClient("prompt")}>
              <Copy size={15} />
              复制提示词
            </Button>
            <Button
              size="sm"
              variant="secondary"
              isDisabled={blocked}
              onPress={() => sendToClient("config")}
            >
              复制 MCP 配置
            </Button>
          </div>
          {handoff && (
            <details>
              <summary>查看提示词</summary>
              <TextArea
                aria-label="本机任务提示词"
                readOnly
                className="mt-3 h-36 w-full"
                value={handoff.prompt}
              />
            </details>
          )}
        </Card>
      )}
    </>
  )
}
