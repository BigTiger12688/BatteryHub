import { AlertDialog, Button, Input, Label, ListBox, Select, TextArea, TextField } from "@heroui/react"
import { Plus, ShieldAlert, Trash2 } from "lucide-react"
import { t } from "./i18n"
import { parsePrefix, prefixHelp, showPrefix, flagKeys, local, type Mode, type PartDraft, type Profile, type Query, type Sequence, type Report } from "./multiProfile"

type CounterDraft = { offset: string; echo: string; algo: "none" | "sum8" | "negSum8" | "xor8"; start: string; dest: string }
type Param = { report: string; from: string; offset: string; echo: string }
type BranchDraft = Record<"report" | "offset" | "mask" | "equals" | "otherwise", string>
type StreamDraft = Record<"index" | "length" | "payload" | "minLength" | "base" | "end" | "lastMask", string> & { mode: "count" | "last" | "size" }
type Command = {
  session?: string; branch?: BranchDraft; stream?: StreamDraft
  type: Query["type"]; hex: string; timeout: string; counter?: CounterDraft
  initialize?: boolean; join?: boolean; parameters?: Param[]; sum?: Pick<CounterDraft, "algo" | "start" | "dest">
}
const newParameter = (): Param => ({ report: "0", from: "", offset: "", echo: "" })
const serialLabel = () => local("递增序号", "遞增序號", "Incrementing counter")
const serialOffset = () => local("请求序号位置", "請求序號位置", "Request offset")
const echoOffset = () => local("回包回显位置", "回覆回顯位置", "Echo offset")
const noSum = () => local("不校验", "不校驗", "None")
function editCounter(s?: Sequence): CounterDraft | undefined {
  return s && { offset: String(s.offset), echo: String(s.echo), algo: s.checksum?.type ?? "none",
    start: String(s.checksum?.start ?? 0), dest: String(s.checksum?.offset ?? "") }
}
function buildCounter(c: CounterDraft): Sequence {
  const offset = (v: string) => {
    if (!/^\d{1,3}$/.test(v)) throw Error(local("请填写十进制位置", "請填寫十進位位置", "Enter decimal offsets"))
    return Number(v)
  }
  return { offset: offset(c.offset), echo: offset(c.echo),
    ...(c.algo === "none" ? {} : { checksum: { type: c.algo, start: offset(c.start), offset: offset(c.dest) } }) }
}
type Extra = { type: Mode; id: string; length: string; prefix: string; query?: Command }
export type Plan = { query?: Command; reports: Extra[] }
type Channel = {
  outputIds?: number[]
  output?: number
  featureIds: number[]
  feature: number
}

const hex = (v: number, size = 2) => v.toString(16).toUpperCase().padStart(size, "0")
const dump = (bytes: number[] = []) => bytes.map((b) => hex(b)).join(" ")
const reportText = (r: Pick<Report, "type" | "reportId" | "length">) =>
  (r.type === "input" ? "Input" : "Feature") + " · ID " + hex(r.reportId) + " · " + r.length + " B"
const heading = () => local("厂商查询与多份报告", "廠商查詢與多份報告", "Vendor queries and multiple reports")
export const risk = () => local(
  "错误的命令可能更改设备设置。请对照厂商协议核实每条命令仅查询状态，无法确认时请取消。",
  "錯誤的指令可能更改裝置設定。請依廠商協定確認每條指令僅查詢狀態，無法確認時請取消。",
  "An incorrect command can change device settings. Verify each status query against the vendor protocol. Cancel if unsure.",
)
export const queryTitle = () => local("厂商查询", "廠商查詢", "Vendor query")
export const queryAction = (enable: boolean) => enable
  ? local("允许定时查询", "允許定時查詢", "Allow polling")
  : local("允许本次查询", "允許本次查詢", "Allow one test")
export const queryQuestion = (enable: boolean) => enable
  ? local("允许后台定时发送查询？", "允許背景定時傳送查詢？", "Send queries in the background?")
  : local("向设备发送查询命令？", "向裝置傳送查詢指令？", "Send queries to this device?")
export const queryHint = () => local(
  "导入、保存和离线试算均不发送命令。实机试读和启用监测需要分别授权。",
  "匯入、儲存和離線試算都不傳送指令。實機試讀與啟用監測需要分別授權。",
  "Import, save and offline tests send no commands. Live testing and monitoring require separate approval.",
)

export function hasQuery(p?: Profile | null) {
  return !!(p?.source.query || p?.source.reports?.some((r) => r.query))
}

export function editPlan(source?: Profile["source"]): Plan {
  const command = (q?: Query): Command | undefined =>
    q && { type: q.type, hex: dump(q.bytes), timeout: String(q.timeoutMs ?? 500), counter: editCounter(q.sequence),
      initialize: q.initialize, join: q.join, session: q.sessionPolls?.toString(),
      branch: q.branch && { report: String(q.branch.report), offset: String(q.branch.offset),
        mask: String(q.branch.mask), equals: String(q.branch.equals), otherwise: dump(q.branch.otherwise) },
      stream: q.stream && { index: String(q.stream.index ?? ""), length: String(q.stream.length), payload: String(q.stream.payload),
        minLength: String(q.stream.minLength), base: String(q.stream.base ?? 0), mode: q.stream.index == null ? "size" : q.stream.count == null ? "last" : "count",
        end: String(q.stream.count ?? q.stream.last), lastMask: String(q.stream.lastMask ?? "") },
      parameters: q.parameters?.map(p => ({ report: String(p.report), from: String(p.from), offset: String(p.offset), echo: String(p.echo ?? "") })),
      sum: q.checksum && { algo: q.checksum.type, start: String(q.checksum.start), dest: String(q.checksum.offset) } }
  return {
    query: command(source?.query),
    reports: (source?.reports ?? []).map((r) => ({
      type: r.type, id: hex(r.reportId), length: String(r.length),
      prefix: showPrefix(r), query: command(r.query),
    })),
  }
}

function decodeHex(value: string, maxLength: number) {
  const digits = value.replace(/\s/g, "")
  if (digits.length > maxLength * 2 || !/^(?:[a-f\d]{2})*$/i.test(digits))
    throw Error(local("请检查十六进制字节及长度。", "請檢查十六進位位元組及長度。", "Check the hex bytes and length."))
  return (digits.match(/../g) ?? []).map((v) => parseInt(v, 16))
}

export function buildPlan(plan: Plan, prefix: string) {
  function command(q: Command | undefined, header: string, index: number) {
    if (!q) return {}
    const bytes = decodeHex(q.hex, 256)
    const timeoutMs = Number(q.timeout)
    if (!header.trim() || bytes.length < 2 || !/^\d{3,4}$/.test(q.timeout) || timeoutMs < 100 || timeoutMs > 1000)
      throw Error("#" + index + " · " + local(
        "查询需要完整的命令、回包前缀和 100 到 1000 毫秒的超时。",
        "查詢需要完整的指令、回覆前綴及 100 到 1000 毫秒的逾時。",
        "Provide the complete command, reply prefix and a timeout of 100 to 1000 ms.",
      ))
    function position(v: string) {
      if (!/^\d{1,3}$/.test(v)) throw Error("#" + index + " · " + local("请填写十进制位置", "請填寫十進位位置", "Enter decimal offsets"))
      return Number(v)
    }
    const query: Query = { type: q.type, bytes, timeoutMs }
    if (q.counter) query.sequence = buildCounter(q.counter)
    if (q.initialize) query.initialize = true
    if (q.initialize && q.session && q.session !== "1") {
      if (!/^\d{1,4}$/.test(q.session) || +q.session < 2 || +q.session > 1024)
        throw Error(local("会话轮数须为 1 至 1024", "工作階段輪數須為 1 至 1024", "Choose 1 to 1024 polls per session"))
      query.sessionPolls = +q.session
    }
    const b = q.branch
    if (b) query.branch = { report: position(b.report), offset: position(b.offset), mask: position(b.mask),
      equals: position(b.equals), otherwise: decodeHex(b.otherwise, 256) }
    const s = q.stream
    if (s) {
      query.stream = { length: position(s.length), payload: position(s.payload), minLength: position(s.minLength) }
      if (s.mode !== "size") {
        query.stream.index = position(s.index)
        query.stream.base = position(s.base)
        if (s.mode === "count") query.stream.count = position(s.end)
        else { query.stream.last = position(s.end); query.stream.lastMask = position(s.lastMask) }
      }
    }
    if (q.join) query.join = true
    if (q.parameters) {
      query.parameters = q.parameters.map(p => ({
        report: position(p.report), from: position(p.from), offset: position(p.offset),
        ...(p.echo && { echo: position(p.echo) }),
      }))
      if (q.sum && q.sum.algo !== "none")
        query.checksum = { type: q.sum.algo, start: position(q.sum.start), offset: position(q.sum.dest) }
    }
    return { query }
  }
  const reports = plan.reports.map((r, i) => {
    const length = Number(r.length)
    if (!/^[a-f\d]{1,2}$/i.test(r.id) || !/^\d{1,3}$/.test(r.length) || length < 2 || length > 256)
      throw Error("#" + (i + 1) + " · " + local(
        "请输入十六进制报告 ID 和 2 到 256 字节的长度。",
        "請輸入十六進位報告 ID 與 2 到 256 位元組的長度。",
        "Enter a hex report ID and a length of 2 to 256 bytes.",
      ))
    return {
      type: r.type, reportId: parseInt(r.id, 16), length,
      ...parsePrefix(r.prefix), ...command(r.query, r.prefix, i + 1),
    }
  })
  return { ...command(plan.query, prefix, 0), ...(reports.length ? { reports } : {}) }
}

function Choice({ label, options, value, change, busy }: {
  label: string
  options: [string, string][]
  value: string
  change: (id: string) => void
  busy: boolean
}) {
  return (
    <Select className="min-w-0" value={value} isDisabled={busy}
      onChange={(v) => { if (typeof v === "string" && v !== value) change(v) }}>
      <Label>{label}</Label>
      <Select.Trigger className="min-w-0 shadow-none">
        <Select.Value className="min-w-0 truncate" />
        <Select.Indicator />
      </Select.Trigger>
      <Select.Popover>
        <ListBox>
          {options.map(([id, name]) => (
            <ListBox.Item key={id} id={id} textValue={name}>{name}<ListBox.ItemIndicator /></ListBox.Item>
          ))}
        </ListBox>
      </Select.Popover>
    </Select>
  )
}

export function ReportIndex({ label, labels, value, change, busy, parent }: {
  label: string
  labels: string[]
  value?: number
  change: (v?: number) => void
  busy: boolean
  parent?: number
}) {
  if (labels.length < 2) return null
  const options = labels.map<[string, string]>((s, i) => [String(i), s])
  if (parent !== undefined) options.unshift(["inherit", local("跟随电量", "跟隨電量", "Same as level") + " · #" + parent])
  return <Choice label={label} options={options} busy={busy} value={String(value ?? (parent === undefined ? 0 : "inherit"))}
    change={(id) => change(id === "inherit" ? undefined : Number(id))} />
}

export function replyLabels(report: Report, plan: Plan) {
  return ["#0 · " + reportText(report), ...plan.reports.map((r, i) =>
    "#" + (i + 1) + " · " + (r.type === "input" ? "Input" : "Feature") + " · ID " + (r.id || "?") + " · " + (r.length || "?") + " B")]
}

function Entry({ label, value, change, limit, busy }: {
  label: string; value: string; change: (text: string) => void; limit: number; busy: boolean
}) {
  return (
    <TextField value={value} onChange={change} isDisabled={busy} className="min-w-0">
      <Label>{label}</Label>
      <Input maxLength={limit} autoComplete="off" spellCheck={false} />
    </TextField>
  )
}

function CommandFields({ value, change, channel, busy, slot }: {
  slot: number
  value?: Command
  change: (q?: Command) => void
  channel?: Channel
  busy: boolean
}) {
  const c = value?.counter
  const patch = (diff: Partial<CounterDraft>) => { if (value && c) change({ ...value, counter: { ...c, ...diff } }) }
  const params = value?.parameters
  const sum = value?.sum ?? { algo: "none", start: "0", dest: "" }
  const modes: [string, string][] = [
    ["fixed", local("固定命令", "固定指令", "Fixed bytes")], ["serial", serialLabel()],
    slot === 0 ? ["init", local("初始化握手", "初始化交握", "Initialization")] :
      ["linked", local("从前序回复取值", "從前序回覆取值", "Copy from earlier replies")],
  ]
  if (slot > 0) modes.push(["combined", local("序号和动态参数", "序號和動態參數", "Counter and parameters")])
  const output = value?.type === "output"
  const ids = output ? channel?.outputIds : channel?.featureIds
  const size = output ? channel?.output : channel?.feature
  return (
    <>
      <div className="multi-numbers">
        <Choice label={queryTitle()} busy={busy} value={value?.type ?? "none"}
          options={[["none", local("不发送", "不傳送", "No command")], ["output", "HID Output"], ["feature", "HID Feature"]]}
          change={(type) => change(type === "output" || type === "feature" ? { hex: "", timeout: "500", ...value, type } : undefined)}
        />
        {value && <Entry label={local("超时 (ms)", "逾時 (ms)", "Timeout (ms)")} value={value.timeout} limit={4}
          change={(timeout) => change({ ...value, timeout })} busy={busy} />}
      </div>
      {value && (
        <>
          <TextField isDisabled={busy} value={value.hex} onChange={(text) => change({ ...value, hex: text })}>
            <Label>{local("发送内容（十六进制，含报告 ID 和补零）", "傳送內容（十六進位，含報告 ID 和補零）", "Full request in hex, including report ID and padding")}</Label>
            <TextArea rows={3} spellCheck={false} maxLength={1024} className="font-mono text-xs" />
          </TextField>
          <Choice label={local("请求模式", "請求模式", "Request mode")} options={modes}
            busy={busy} value={c && params ? "combined" : c ? "serial" : value.initialize ? "init" : params ? "linked" : "fixed"}
            change={id => change({ ...value, initialize: id === "init",
              counter: id === "serial" || id === "combined" ? c ?? {offset:"",echo:"", ...sum} : undefined,
              branch: id === "init" ? undefined : value.branch, stream: id === "init" ? undefined : value.stream,
              parameters: id === "linked" || id === "combined" ? params ?? [newParameter()] : undefined,
              sum: id === "linked" ? c ?? value.sum : undefined,
              join: id !== "init" && value.join })} />
          {value.initialize && <>
            <Entry label={local("每次握手后读取轮数", "每次交握後讀取輪數", "Polls per handshake")} busy={busy}
              limit={4} value={value.session ?? "1"} change={session => change({...value, session})} />
            <p>{local("默认每轮握手，最多保持 1024 轮。断开或读取失败后重新握手。","預設每輪交握，最多保持 1024 輪。斷線或讀取失敗後重新交握。","Default 1, maximum 1024. Disconnects and read failures reset the session.")}</p>
          </>}
          {params && <>
            <p>{local("从本轮较早的报告复制字节。位置从 0 开始，回显可留空，使用时在回复前缀填 ??。", "從本輪較早的報告複製位元組。位置從 0 開始，回顯可留空，使用時在回覆前綴填 ??。", "Copy bytes from earlier reports in this poll. Offsets start at 0. For an optional echo use ?? in the reply prefix.")}</p>
            {params.map((p, n) => {
              const update = (diff: Partial<Param>) => change({ ...value, parameters: params.map((v,j) => n === j ? { ...v, ...diff } : v) })
              return <div key={n} className="grid min-w-0 gap-2">
                <div className="multi-numbers">
                  <Choice label={local("来源报告", "來源報告", "Source report")} busy={busy} value={p.report}
                    options={Array.from({ length: slot }, (_, j) => [String(j), "#" + j])} change={report => update({report})} />
                  <Entry label={local("来源位置", "來源位置", "Source offset")} busy={busy} value={p.from} limit={3} change={from => update({from})} />
                  <Entry label={local("请求位置", "請求位置", "Request offset")} busy={busy} value={p.offset} limit={3} change={offset => update({offset})} />
                  <Entry label={echoOffset()} busy={busy} value={p.echo} limit={2} change={echo => update({echo})} />
                </div>
                {params.length > 1 && <Button variant="ghost" size="sm" className="justify-self-end" isDisabled={busy}
                  onPress={() => change({...value, parameters: params.filter((_, j) => j !== n)})}>
                  <Trash2 size={14} />{local("移除参数","移除參數","Remove parameter")}
                </Button>}
              </div>
            })}
            <Button size="sm" variant="secondary" className="justify-self-start" isDisabled={busy || params.length >= 8}
              onPress={() => change({...value, parameters: [...params, newParameter()]})}>
              <Plus size={14} />{local("添加参数","新增參數","Add parameter")}
            </Button>
            {!c && <div className="multi-numbers">
              <Choice label={local("校验", "校驗", "Checksum")} options={[["none",noSum()],["sum8","Sum8"],["negSum8","−Sum8"],["xor8","XOR8"]]}
                value={sum.algo} change={algo => change({...value, sum: {...sum, algo: algo as CounterDraft["algo"]}})} busy={busy} />
              {sum.algo !== "none" && <>
                <Entry label={local("校验起点", "校驗起點", "Checksum start")} value={sum.start} change={start => change({...value, sum: {...sum,start}})} limit={3} busy={busy} />
                <Entry label={local("校验字节位置", "校驗位元組位置", "Checksum offset")} value={sum.dest} change={dest => change({...value, sum: {...sum,dest}})} limit={3} busy={busy} />
              </>}
            </div>}
          </>}
          {!value.initialize && <FlowFields {...{busy,slot,value,change}} />}
          {value.join && <p>{local("各段使用相同查询和不同前缀。后续段去除 ID 和前缀，所有字段引用首段。", "各段使用相同查詢和不同前綴。後續段移除 ID 和前綴，所有欄位引用首段。", "Repeat the query with distinct prefixes. Later fragments lose their ID and prefix. Assign fields to the first fragment.")}</p>}
          {c && <>
            <p>{local("位置从报告 ID 的 0 开始，使用十进制。序号每次加 1，255 后回到 0。回显位置在前缀中填 ??。",
              "位置從報告 ID 的 0 開始，使用十進位。序號每次加 1，255 後回到 0。回顯位置在前綴中填 ??。",
              "Use decimal offsets from ID 0. The counter wraps from 255 to 0. Mark the echo as ?? in the prefix.")}</p>
            <div className="multi-numbers">
              <Entry label={serialOffset()} value={c.offset} change={offset=>patch({offset})} limit={3} busy={busy} />
              <Entry label={echoOffset()} value={c.echo} change={echo=>patch({echo})} limit={2} busy={busy} />
              <Choice label={local("校验", "校驗", "Checksum")} options={[["none",noSum()],["sum8","Sum8"],["negSum8","−Sum8"],["xor8","XOR8"]]}
                value={c.algo} change={algo=>patch({algo:algo as CounterDraft["algo"]})} busy={busy} />
              {c.algo !== "none" && <>
                <Entry label={local("校验起点", "校驗起點", "Checksum start")} value={c.start} change={start=>patch({start})} limit={3} busy={busy} />
                <Entry label={local("校验字节位置", "校驗位元組位置", "Checksum offset")} value={c.dest} change={dest=>patch({dest})} limit={3} busy={busy} />
              </>}
            </div>
          </>}
          <p>{ids?.length ? "ID " + ids.map((n) => hex(n)).join(" / ") + " · " + size + " B · " : ""}{risk()}</p>
        </>
      )}
    </>
  )
}

export function ReportPlan({ report, plan, prefix, change, parts, available, channel, busy, expanded }: {
  expanded?:boolean
  report: Report
  plan: Plan
  prefix: string
  change: (plan: Plan, prefix: string) => void
  parts?: PartDraft[]
  available: Report[]
  channel?: Channel
  busy: boolean
}) {
  const { reports, query } = plan
  const labels = replyLabels(report, plan)
  const prefixLabel = local("回包前缀（十六进制，不含 ID）", "回覆前綴（十六進位，不含 ID）", "Reply prefix in hex, excluding ID")
  const assigned = parts?.some((p) =>
    p.report === reports.length || p.status?.report === reports.length || flagKeys.some((key) => p[key]?.report === reports.length))
  const add = () => {
    const next = available.find((r) =>
      r.usage === report.usage && r.usagePage === report.usagePage &&
      !(r.type === report.type && r.reportId === report.reportId) &&
      !reports.some((e) => e.type === r.type && parseInt(e.id, 16) === r.reportId))
    change({ ...plan, reports: [...reports, {
      type: next?.type ?? "input", id: next ? hex(next.reportId) : "", length: next ? String(next.length) : "", prefix: "",
    }] }, prefix)
  }
  return (
    <details open={expanded || undefined} className="min-w-0 text-sm">
      <summary className="cursor-pointer font-medium">
        {heading()}
        {(query || reports.some((r) => r.query)) && " · " + local("需授权", "需授權", "Approval required")}
        {reports.length > 0 && " · " + labels.length + " / 8"}
      </summary>
      <div className="multi-editor mt-3">
        <p>{queryHint()}</p>
        <div className="report-row">
          <strong>{labels[0]}</strong>
          <CommandFields slot={0} busy={busy} value={query} channel={channel} change={(query) => change({ ...plan, query }, prefix)} />
          {(query || reports.length > 0) && <p className="text-xs leading-5 text-muted">{prefixHelp()}</p>}
          {query && <Entry label={prefixLabel} value={prefix} limit={48} busy={busy} change={(text) => change(plan, text)} />}
        </div>
        {reports.map((r, i) => {
          const patch = (diff: Partial<Extra>) =>
            change({ ...plan, reports: reports.map((item, j) => i === j ? { ...r, ...diff } : item) }, prefix)
          const last = i === reports.length - 1
          return (
            <div key={i} className="report-row">
              <div className="multi-line">
                <strong>{labels[i + 1]}</strong>
                {last && (
                  <Button variant="ghost" size="sm" isDisabled={busy || !!assigned}
                    onPress={() => change({ ...plan, reports: reports.slice(0, -1) }, prefix)}>
                    <Trash2 size={14} />{local("移除报告", "移除報告", "Remove report")}
                  </Button>
                )}
              </div>
              {last && assigned && <p>{local(
                "请先将引用此报告的字段移到其他报告，再移除它。",
                "請先將引用此報告的欄位移到其他報告，再移除它。",
                "Move fields to another report before removing this one.",
              )}</p>}
              <div className="report-fields">
                <Choice busy={busy} label={local("回包类型", "回覆類型", "Reply type")} value={r.type}
                  options={[["input", "Input"], ["feature", "Feature"]]}
                  change={(type) => patch({ type: type as Mode })} />
                <Entry busy={busy} label="ID (hex)" value={r.id} limit={2} change={(id) => patch({ id })} />
                <Entry busy={busy} label={local("长度 (B)", "長度 (B)", "Length (B)")} value={r.length} limit={3} change={(length) => patch({ length })} />
              </div>
              <Entry label={prefixLabel} value={r.prefix} limit={48} busy={busy} change={(prefix) => patch({ prefix })} />
              <CommandFields slot={i + 1} busy={busy} value={r.query} channel={channel} change={(query) => patch({ query })} />
            </div>
          )
        })}
        {parts ? (
          <>
            <p>{local(
              "同一接口最多 8 份报告。为每个部件选择电量报告，状态和标志也能指定其他报告。",
              "同一介面最多 8 份報告。為各部件選擇電量報告，狀態與旗標也能指定其他報告。",
              "Combine up to 8 reports from one interface. Choose a level report per part and override it for individual flags or status.",
            )}</p>
            <Button size="sm" variant="secondary" className="justify-self-start" isDisabled={busy || reports.length >= 7} onPress={add}>
              <Plus size={14} />{local("添加报告", "新增報告", "Add report")}
            </Button>
          </>
        ) : <p>{local("需要多份报告时，请打开「电池设置」。", "需要多份報告時，請開啟「電池設定」。", "For multiple reports, open Battery settings.")}</p>}
      </div>
    </details>
  )
}

export function QueryReview({ profile, enable, retest }: { profile: Profile; enable: boolean; retest?: boolean }) {
  const source = profile.source
  const commands = new Map<string, { query: Query; replies: string[] }>()
  const reports = [source, ...(source.reports ?? [])]
  reports.forEach((reply, i) => {
    const query = reply.query
    if (!query) return
    const key = query.type + ":" + dump(query.bytes)
    const record = commands.get(key) ?? { query, replies: [] }
    record.replies.push("#" + i + " · " + reportText(reply) + " · " + showPrefix(reply))
    commands.set(key, record)
  })
  return (
    <div className="grid min-w-0 gap-3 text-sm leading-6 [overflow-wrap:anywhere]">
      <div>
        <strong><bdi>{profile.name}</bdi></strong>
        <div className="font-mono text-xs text-muted" dir="ltr">
          VID:PID {hex(source.vid, 4)}:{hex(source.pid, 4)} · Usage {hex(source.usagePage, 4)}:{hex(source.usage, 4)}
        </div>
      </div>
      <p>{risk()}</p>
      {enable && <p className="font-medium">
        {retest && local("确认后将再次试读。", "確認後會再次試讀。", "Confirmation repeats the live test. ")}
        {local("后台定时发送，间隔", "背景定時傳送，間隔", "Background polling interval")} {profile.intervalSec} s
      </p>}
      {Array.from(commands.values()).map(({ query, replies }, index) => (
        <div className="min-w-0 rounded-xl bg-surface-secondary p-3" key={index}>
          <div className="flex flex-wrap items-center gap-2 text-xs font-medium">
            <ShieldAlert size={15} />
            {query.type === "output" ? "HID Output" : "HID Feature"} · {query.bytes.length} B · {query.timeoutMs ?? 500} ms
          </div>
          <code dir="ltr" className="my-2 block select-text break-words whitespace-normal text-xs leading-5">{dump(query.bytes)}</code>
          {query.sessionPolls && <p className="text-xs">{local("每次握手后读取轮数","每次交握後讀取輪數","Polls per handshake")} · {query.sessionPolls}</p>}
          {query.branch && <div className="my-2 text-xs">
            <p>{local("以下条件成立时使用上方模板，否则使用下方模板","以下條件成立時使用上方範本，否則使用下方範本","Use the template above if true, otherwise use the one below")}</p>
            <code dir="ltr">#{query.branch.report}[{query.branch.offset}] &amp; {query.branch.mask} = {query.branch.equals}</code>
            <code dir="ltr" className="block select-text break-words whitespace-normal">{dump(query.branch.otherwise)}</code>
          </div>}
          {query.stream && <p className="text-xs">{local("动态分段","動態分段","Variable fragments")} · <code dir="ltr" className="break-all">{JSON.stringify(query.stream)}</code></p>}
          {query.initialize && !query.sessionPolls && <p className="text-xs">{local("每轮先握手，等待确认回复", "每輪先交握，等待確認回覆", "Start each poll with a handshake and wait for acknowledgement")}</p>}
          {query.parameters?.map(p => <p key={p.offset} className="text-xs">
            {local("动态参数", "動態參數", "Dynamic parameter")} · <bdi dir="ltr">{local("回复", "回覆", "Reply")} #{p.report}[{p.from}] → {local("请求", "請求", "Request")}[{p.offset}]</bdi>
            {p.echo !== undefined && <> · {echoOffset()} #{p.echo}</>}
          </p>)}
          {query.checksum && <p dir="ltr" className="text-xs">{query.checksum.type} [#{query.checksum.start} … #{query.checksum.offset - 1}] → #{query.checksum.offset}</p>}
          {query.join && <p className="text-xs">{local("按下列顺序拼接分段，后续段去除 ID 和前缀", "依下列順序合併分段，後續段移除 ID 和前綴", "Join fragments in the order below, stripping subsequent IDs and prefixes")}</p>}
          {query.sequence && <div className="mb-2 text-xs">
            <strong>{serialLabel()} · 0–255 (+1)</strong>
            <p>{serialOffset()} #{query.sequence.offset} · {echoOffset()} #{query.sequence.echo}</p>
            {query.sequence.checksum && <p dir="ltr">{query.sequence.checksum.type} [#{query.sequence.checksum.start} … #{query.sequence.checksum.offset - 1}] → #{query.sequence.checksum.offset}</p>}
            <p>{local("上方是模板。实际发送时会更新序号及已配置的校验字节。", "上方是範本。實際傳送時會更新序號及已設定的校驗位元組。", "This template changes on each send at the counter and optional checksum offsets.")}</p>
          </div>}
          {replies.length > 1 && <p className="text-xs">{local(
            "以下回包共用此命令，每轮只发送一次。",
            "以下回覆共用這條指令，每輪只傳送一次。",
            "These replies share one command sent once per poll.",
          )}</p>}
          {replies.map((text) => <div key={text} className="text-xs text-muted" dir="ltr">→ {text}</div>)}
        </div>
      ))}
    </div>
  )
}

export function ConfirmTaskQuery({ profile, enable, busy, cancel, proceed, save, retest, disclosure }: {
  profile: Profile
  enable: boolean
  busy: boolean
  cancel: () => void
  proceed: () => void
  save?: boolean
  retest?: boolean
  disclosure?: string
}) {
  return (
    <AlertDialog.Backdrop isOpen onOpenChange={(v) => { if (!v) cancel() }}>
      <AlertDialog.Container>
        <AlertDialog.Dialog className="sm:max-w-[520px]">
          <AlertDialog.Header>
            <AlertDialog.Icon status="accent" />
            <AlertDialog.Heading>{queryQuestion(enable)}</AlertDialog.Heading>
          </AlertDialog.Header>
          <AlertDialog.Body className="min-w-0 overflow-y-auto">
            {save && <p className="mb-2">{local(
              "将先保存为停用配置，原有监测也会暂停。",
              "會先儲存為停用設定，原有監測也會暫停。",
              "Saving first pauses any existing monitoring for this profile.",
            )}</p>}
            {disclosure && <p className="mb-2 text-sm font-medium [overflow-wrap:anywhere]">{disclosure}</p>}
            <QueryReview profile={profile} enable={enable} retest={retest} />
          </AlertDialog.Body>
          <AlertDialog.Footer className="flex-wrap">
            <Button autoFocus variant="tertiary" onPress={cancel}>{t("取消")}</Button>
            <Button isDisabled={busy} onPress={proceed}>{queryAction(enable)}</Button>
          </AlertDialog.Footer>
        </AlertDialog.Dialog>
      </AlertDialog.Container>
    </AlertDialog.Backdrop>
  )
}

function FlowFields({ busy, slot, value, change }: {
  busy: boolean; slot: number; value: Command; change: (q: Command) => void
}) {
  const b = value.branch, s = value.stream
  const branch = (patch: Partial<BranchDraft>) => change({ ...value, branch: {
    report: "0", offset: "", mask: "255", equals: "", otherwise: "", ...b, ...patch,
  } })
  const stream = (patch: Partial<StreamDraft>) => change({ ...value, join: false, stream: {
    index: "", length: "", payload: "", minLength: "", base: "0", end: "", lastMask: "", mode: "count", ...s, ...patch,
  } })
  return <>
    {slot > 0 && <Choice busy={busy} label={local("命令选择", "指令選擇", "Command selection")}
      options={[["one", local("使用同一模板","使用同一範本","One template")],["branch",local("按前序回复选择","依前序回覆選擇","Choose by earlier reply")]]}
      value={b ? "branch" : "one"} change={v => v === "branch" ? branch({}) : change({...value, branch: undefined})} />}
    {b && <>
      <p>{local("回复字节与掩码按位与后，若等于指定值，使用上方模板。否则使用备用模板。", "回覆位元組與遮罩進行 AND 後，若等於指定值，使用上方範本。否則使用備用範本。", "Use the first template if (reply byte AND mask) equals the value. Otherwise use the alternate template.")}</p>
      <div className="multi-numbers">
        <Choice label={local("来源报告","來源報告","Source report")} busy={busy} value={b.report}
          options={Array.from({length:slot},(_, i) => [String(i), "#" + i])} change={report=>branch({report})} />
        <Entry busy={busy} label={local("位置","位置","Offset")} limit={3} value={b.offset} change={offset=>branch({offset})} />
        <Entry busy={busy} label={local("掩码（十进制）","遮罩（十進位）","Mask (decimal)")} limit={3} value={b.mask} change={mask=>branch({mask})} />
        <Entry busy={busy} label={local("等于（十进制）","等於（十進位）","Equals (decimal)")} limit={3} value={b.equals} change={equals=>branch({equals})} />
      </div>
      <TextField isDisabled={busy} value={b.otherwise} onChange={otherwise => branch({ otherwise })}>
        <Label>{local("备用模板（完整十六进制）","備用範本（完整十六進位）","Alternate template (full hex)")}</Label>
        <TextArea rows={3} spellCheck={false} maxLength={1024} className="font-mono text-xs" />
      </TextField>
    </>}
    <Choice busy={busy} label={local("回复处理","回覆處理","Reply handling")}
      options={[["single", local("独立报告","獨立報告","Separate reports")],["join",local("按报告顺序合并分段","依報告順序合併分段","Join fragments in report order")],
        ["size",local("单包 · 动态长度","單包 · 動態長度","One packet · variable length")],
        ["count",local("动态分段 · 总段数","動態分段 · 總段數","Variable · fragment count")],["last",local("动态分段 · 结束标志","動態分段 · 結束旗標","Variable · final flag")]]}
      value={s?.mode ?? (value.join ? "join" : "single")} change={id => id === "size" || id === "count" || id === "last" ? stream({mode:id}) : change({...value,stream:undefined,join:id === "join"})} />
    {s && <>
      <p>{local("位置从 0 开始。每段只取有效数据，按段号拼接并保留第一段的头。最多 32 段、合计 256 字节。","位置從 0 開始。每段只取有效資料，依段號拼接並保留第一段的標頭。最多 32 段、合計 256 位元組。","Use zero-based offsets. Join valid payloads in index order after the first header. Up to 32 fragments, 256 bytes total.")}</p>
      <div className="multi-numbers">
        {s.mode !== "size" && <><Entry busy={busy} limit={3} label={local("段号位置","段號位置","Index offset")} value={s.index} change={index=>stream({index})} />
        <Choice busy={busy} label={local("首段编号","首段編號","First index")} value={s.base} options={[["0","0"],["1","1"]]} change={base=>stream({base})} /></>}
        <Entry busy={busy} limit={3} label={local("有效长度位置","有效長度位置","Length offset")} value={s.length} change={length=>stream({length})} />
        <Entry busy={busy} limit={3} label={local("数据起点","資料起點","Payload start")} value={s.payload} change={payload=>stream({payload})} />
        {s.mode !== "size" && <Entry busy={busy} limit={3} label={s.mode === "count" ? local("总段数位置","總段數位置","Count offset") : local("结束标志位置","結束旗標位置","Final flag offset")} value={s.end} change={end=>stream({end})} />}
        {s.mode === "last" && <Entry busy={busy} limit={3} label={local("结束掩码（十进制）","結束遮罩（十進位）","Final mask (decimal)")} value={s.lastMask} change={lastMask=>stream({lastMask})} />}
        <Entry busy={busy} limit={3} label={local("合并后最短长度","合併後最短長度","Minimum joined length")} value={s.minLength} change={minLength=>stream({minLength})} />
      </div>
    </>}
  </>
}
