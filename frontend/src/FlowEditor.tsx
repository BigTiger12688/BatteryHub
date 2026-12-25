import { Button, Input, Label, Switch, TextField } from "@heroui/react"
import { Plus, Trash2 } from "lucide-react"
import { useEffect, useState } from "react"
import { ProtocolEditor } from "./ProtocolEditor"
import { localeCode, t } from "./i18n"
import { risk } from "./ReportPlan"

type Test = [number, number, number, number, number]
type Field = {
  from: [number, number]
  label?: string | null
  mask: number
  shift: number
  scale: number
  divide: number
  add: number
  voltage?:number[] | null
  levels?:number[]
  divisor?:number[] | null
  curve?:number[][]
  mvSteps?:number[][]
  word?:boolean
  offline?: boolean
  chargeAlways?: boolean
  unless?:Test[]
  when: Test[]
  charging: Test[]
  full: Test[]
}
type Step = {
  size?: number
  op: string
  request: number[]
  timeout: number
  min: number
  delay: number
  reads?:number | null
  discard?:number
  attempts: number
  waits?:number[]
  enter?:number[]
  leave?:number[]
  sequence?:number[]
  alternate?:number[]
  retryQuery?:[number,number[]]
  retryDelay?:number
  accept: Test[]
  copy: number[][]
  reject: Test[]
  fragments?:{next:number[]}
  onlyIf: Test[]
  skipIf: Test[]
}
type Branch = {
  minBytes: number
  capabilities: number | null
  query: number
  variants: [number, number | null][]
  preferPair: boolean
}
type AudioPlan = {
  codec: string
  negotiation?: { probe:number; budgetMs:number; branches:Branch[] }
  reading?: { identity:number; levels:number; charging:number; fallback:number; passive:number; commandAt:number }
}
type Polling = {
  interval: number
  retry: number[]
  expiry: number
  clearOnFailure: boolean
  listen?: boolean
  freshnessSec?: number
  trend?: number[] | null
}
export type Flow = {
  kind?:string
  system?: {transport:string; product?:number[]; serial?:number[]; services?:string[]; audio?:AudioPlan; usages?:number[][]; polling?:Polling}
  pages?:number[]
  aliases?:[string,string][]
  minInterval?:number
  interval?:number | null
  page: number | null
  usages: number[]
  interface: number | null
  bluetooth?: boolean | null
  name: string
  steps: Step[]
  fields: Field[]
}
const hex = (n: number, digits = 2) => n.toString(16).toUpperCase().padStart(digits, "0")
const bytes = (b: number[]) => b.map(n => hex(n)).join(" ")
const replace = <T,>(values: T[], i: number, patch: Partial<T>) =>
  values.map((v, j) => j === i ? { ...v, ...patch } : v)

export function ByteInput({ value, change, fixed = true }: {value: number[]; fixed?: boolean; change: (next: number[]) => void}) {
  const [text, set] = useState(() => bytes(value))
  const actual = bytes(value)
  useEffect(()=>{set(text=>text.trim().toUpperCase().replace(/\s+/g," ")===actual?text:actual)},[actual])
  const parse = (s: string) => s.trim().split(/\s+/)
  const valid = (words: string[]) => words.length === value.length && words.every(w => /^[\da-f]{2}$/i.test(w)) && (!fixed || parseInt(words[0], 16) === value[0])
  return <TextField isRequired isInvalid={!valid(parse(text))} value={text}
    validate={s => valid(parse(s)) || (fixed ? "ID " + hex(value[0]) + " · " : "") + value.length + " B"}
    onChange={s => { set(s); const words = parse(s); if (valid(words)) change(words.map(v => parseInt(v, 16))) }}>
    <Label>{t("发送数据")} · HEX {fixed && ("· ID "+hex(value[0]))} · {value.length} B</Label>
    <Input dir="ltr" spellCheck={false} className="w-full font-mono text-xs" />
  </TextField>
}

function NumberBox({ label, n, min = 0, max = 255, set }: {label: string; n: number; min?: number; max?: number; set: (n: number) => void}) {
  return <label className="flex min-w-0 flex-col justify-end gap-1 text-xs text-muted wrap-anywhere">
    {label}
    <Input dir="ltr" className="w-full min-w-0 tabular-nums text-foreground" type="number"
      value={Number.isFinite(n) ? n : ""} min={min} max={max} required step={1}
      onChange={e => set(e.target.valueAsNumber)} />
  </label>
}
function PollingEditor({ system, policy, change }: {
  system: NonNullable<Flow["system"]>
  policy: Polling
  change: (policy: Polling) => void
}) {
  const { transport, audio } = system
  const notifications = transport === "accessory" || transport === "gatt" ||
    (transport === "rfcomm" && (audio?.codec === "framed" || audio?.codec === "scaled"))
  const { retry, expiry } = policy
  const set = (patch: Partial<Polling>) => change({ ...policy, ...patch })
  return <section className="grid gap-3 bg-surface rounded-xl p-3 min-w-0"
    dir={["ar", "fa", "he"].includes(localeCode()) ? "rtl" : "ltr"}>
    {notifications && <Switch size="sm" isSelected={policy.listen ?? false} onChange={listen => set({ listen })}>
      <Switch.Content className="text-sm wrap-anywhere">
        <Switch.Control><Switch.Thumb /></Switch.Control>
        {t("监听蓝牙电量通知")}
      </Switch.Content>
    </Switch>}
    <div className="grid grid-cols-2 gap-3">
      <NumberBox label={t("读取间隔（秒）")} min={5} max={65535} n={policy.interval} set={interval => set({ interval })} />
      <NumberBox label={t("缓存时长") + " (s)"} min={1} max={65535} n={expiry} set={expiry => set({ expiry })} />
    </div>
    {notifications && <div className="grid gap-2 grid-cols-[minmax(0,1fr)_minmax(0,1fr)] items-end">
      <NumberBox label={t("优先保留精细读数") + " (s)"} max={Number.isFinite(expiry) ? expiry : 65535}
        n={policy.freshnessSec ?? (Number.isFinite(expiry) ? Math.min(10, expiry) : 10)}
        set={freshnessSec => set({ freshnessSec })} />
      <p className="text-xs text-muted leading-5 wrap-anywhere">{t("电量接近时，短暂保留更精细的读数。充电状态始终取最新值。")}</p>
    </div>}
    <Switch size="sm" isSelected={policy.clearOnFailure} onChange={clearOnFailure => set({ clearOnFailure })}>
      <Switch.Content className="text-sm wrap-anywhere">
        <Switch.Control><Switch.Thumb /></Switch.Control>
        {t("读取失败时清空缓存")}
      </Switch.Content>
    </Switch>
    <fieldset className="grid min-w-0 gap-2 grid-cols-[repeat(auto-fit,minmax(min(100%,135px),1fr))] border-t border-separator pt-2">
      <legend className="text-xs text-muted pe-2">{t("重试间隔")} (s)</legend>
      {retry.map((n, index) => (
        <div key={index} className="flex gap-1 items-end min-w-0">
          <NumberBox label={"#" + (index + 1)} n={n} min={5} max={65535}
            set={v => set({ retry: retry.map((old, i) => i === index ? v : old) })} />
          <Button type="button" isIconOnly size="sm" variant="ghost" isDisabled={retry.length === 1}
            aria-label={t("删除") + " · " + t("重试间隔") + " #" + (index + 1)}
            onPress={() => set({ retry: retry.filter((_, i) => i !== index) })}><Trash2 size={14} /></Button>
        </div>
      ))}
      <Button type="button" size="sm" variant="secondary" className="self-end justify-self-start"
        isDisabled={retry.length >= 16} onPress={() => set({ retry: [...retry, retry.at(-1) ?? 5] })}>
        <Plus size={14} />{t("添加")}
      </Button>
    </fieldset>
    {policy.trend && <ProtocolEditor data={policy} keys={["trend"]} change={change} />}
  </section>
}

function Filters({ name, tests, slots, change }: {name:string;tests:Test[];slots:number;change:(v:Test[])=>void}) {
  return <details className="rounded-xl bg-surface px-3 py-2">
    <summary className="cursor-pointer text-sm">{name} · {tests.length}</summary>
    {tests.map((row,i) => <div key={i} className="mt-2 flex items-end gap-1">
      <div className="grid flex-1 grid-cols-2 gap-2 sm:grid-cols-5">
        {row.map((n,j) => <NumberBox key={j} label={["#",t("字节位置"),t("最小值"),t("最大值"),t("掩码")][j]}
          n={n} min={j===4?1:0} max={j===0?slots-1:j===1?1023:255}
          set={next=>change(tests.map((r,k)=>k!==i?r:r.map((v,m)=>m===j?next:v) as Test))} />)}
      </div>
      <Button type="button" variant="ghost" size="sm" isIconOnly aria-label={t("删除")} onPress={()=>change(tests.filter((_,k)=>k!==i))}><Trash2 size={14}/></Button>
    </div>)}
    <Button type="button" className="mt-2" size="sm" variant="ghost" isDisabled={tests.length>=48}
      onPress={()=>change([...tests,[0,0,1,1,255]])}><Plus size={14}/>{t("添加")}</Button>
  </details>
}

function AudioRoutes({plan, steps, change}:{plan:AudioPlan;steps:Step[];change:(plan:AudioPlan)=>void}) {
  const {negotiation,reading} = plan
  if (!reading && !negotiation) return null
  const last = steps.length - 1
  return <details className="rounded-xl bg-surface p-3">
    <summary className="cursor-pointer font-medium text-sm">{t("匹配条件")} · {plan.codec.toUpperCase()}</summary>
    {negotiation && <>
      <ProtocolEditor data={negotiation} keys={["framing","capabilities","responses"]} change={v=>change({...plan,negotiation:v})}/>
      <div className="mt-3 grid grid-cols-2 gap-2">
        <NumberBox label={"TX # → RX"} n={negotiation.probe} max={last}
          set={probe=>change({...plan,negotiation:{...negotiation,probe}})}/>
        <NumberBox label={t("响应超时")+" · ms"} n={negotiation.budgetMs} min={1} max={11000}
          set={budgetMs=>change({...plan,negotiation:{...negotiation,budgetMs}})}/>
      </div>
      {negotiation.branches.map((b,i)=>{
        const set = (patch:Partial<Branch>)=>change({...plan,negotiation:{...negotiation,branches:replace(negotiation.branches,i,patch)}})
        const variant=(j:number,x:[number,number|null])=>set({variants:b.variants.map((v,k)=>k===j?x:v)})
        return <div className="grid gap-2 border-t border-separator mt-3 pt-3" key={i}>
          <div className="grid grid-cols-3 gap-2">
            <NumberBox label={"RX #"+negotiation.probe+" ≥ B"} n={b.minBytes}
              min={i+1<negotiation.branches.length?negotiation.branches[i+1].minBytes+1:0}
              max={i?negotiation.branches[i-1].minBytes-1:8192} set={minBytes=>set({minBytes})}/>
            {b.capabilities!=null && <NumberBox label="→ CAP #" n={b.capabilities} max={last} set={capabilities=>set({capabilities})}/>}
            <NumberBox label={"→ "+t("电量报告")+" #"} n={b.query} max={last} set={query=>set({query})}/>
          </div>
          <div dir="ltr" className="text-xs text-muted font-mono">TX #{b.query} · {steps[b.query]?.request?.length ? hex(steps[b.query].request[0]):"??"} XX</div>
          {b.variants.map(([tx,box],j)=><div key={j} className="flex items-end gap-2">
            <NumberBox label={"XX · "+t("电池")} n={tx} set={n=>variant(j,[n,box])}/>
            <label className="flex gap-1 items-center mb-2 text-xs"><input type="checkbox" checked={box!=null} onChange={e=>variant(j,[tx,e.target.checked?0:null])}/>{t("充电盒")}</label>
            {box!=null && <NumberBox label={"XX · "+t("充电盒")} n={box} set={n=>variant(j,[tx,n])}/>}
            <Button size="sm" type="button" variant="ghost" isIconOnly aria-label={t("删除")} isDisabled={b.variants.length===1}
              onPress={()=>set({variants:b.variants.filter((_,k)=>k!==j)})}><Trash2 size={14}/></Button>
          </div>)}
          <Button type="button" variant="secondary" size="sm" isDisabled={b.variants.length>=16}
            onPress={()=>set({variants:[...b.variants,[0,null]]})}><Plus size={14}/>{t("添加")}</Button>
        </div>
      })}
    </>}
    {reading && <div className="grid grid-cols-2 gap-2 mt-3">
      <ProtocolEditor data={reading} keys={["model","passiveService","chargeValue","factors","layouts"]} change={v=>change({...plan,reading:v})}/>
      {(["identity","levels","charging","fallback","passive","commandAt"] as const).map((key,i)=>
        <NumberBox key={key} label={["ID #",t("电池")+" #",t("充电中")+" #","↳ #","RX #","ID · "+t("字节位置")][i]}
          n={reading[key]} max={key==="commandAt"?1023:last} set={v=>change({...plan,reading:{...reading,[key]:v}})}/>)}
    </div>}
  </details>
}

export function FlowEditor({ flows, change }: {flows:Flow[];change:(v:Flow[])=>void}) {
  return flows.map((flow,i) => {
    const sys = flow.system
    const audio = !!sys?.audio
    const passive = !!sys && !sys.serial && !flow.steps.some(s=>s.request.length)
    const slots = audio ? 1 : flow.steps.length
    const simple = !sys && flow.steps.every(s=>["input","output","feature","get","send"].includes(s.op)&&!s.fragments)
    const patch = (p:Partial<Flow>)=>change(replace(flows,i,p))
    return <details key={i} open={i === 0} className="rounded-2xl bg-surface-secondary p-4">
      <summary className="cursor-pointer text-sm font-medium wrap-anywhere">
        {t("电量报告")} {i+1} · {flow.aliases?.length ? flow.aliases.map(a=>a[1]).join(" / ") : flow.name} · <bdi dir="ltr">{sys?.transport}{(flow.page!=null || !!flow.pages?.length) && (flow.page!=null?hex(flow.page,4):flow.pages!.map(p=>hex(p,4)).join("/"))+":"+(flow.usages.map(u=>hex(u,4)).join("/")||"*")}{flow.interface != null && " IF "+flow.interface}{flow.bluetooth!=null && (flow.bluetooth?" Bluetooth":" USB")}</bdi>
      </summary>
      <div className="mt-3 flex flex-col gap-3">
        {sys && <div dir="ltr" className="text-xs font-mono text-muted wrap-anywhere grid gap-1">
          {[sys.product?.map(x=>hex(x,4)).join(":"),sys.serial?.[0] && sys.serial[0]+" baud",sys.audio?.codec].filter(Boolean).join(" · ")}
          {sys.services?.map(id=><span key={id}>{id.toUpperCase()}</span>)}
          {sys.usages?.map(row=><span key={row.join(":")}>{row.map(x=>hex(x,4)).join(":")}</span>)}
          {audio && <span>RX #0 · {(flow.kind==="speaker"?[t("电池")]:["L","R",t("充电盒")]).map((v,i)=>v+" ["+2*i+":%, "+(2*i+1)+":"+t("充电中")+"]").join(" · ")}</span>}
        </div>}
        {sys?.polling && <PollingEditor system={sys} policy={sys.polling} change={polling=>patch({system:{...sys,polling}})}/>}
        {sys?.audio && <AudioRoutes plan={sys.audio} steps={flow.steps} change={audio=>patch({system:{...sys,audio}})}/>}
        {flow.interval!=null && <NumberBox label={t("读取间隔（秒）")} n={flow.interval} min={flow.minInterval||1} max={3600} set={interval=>patch({interval})}/>}
        <ProtocolEditor data={flow} keys={["deadlineMs"]} change={patch}/>
        {sys && <ProtocolEditor data={sys} keys={["broadcast","dedup"]} change={system=>patch({system})}/>}
        {sys?.audio && <ProtocolEditor data={sys.audio} keys={["packets","requestCheck","stream","accessory","scales","codes","dual"]} change={audio=>patch({system:{...sys,audio}})}/>}
        {Object.entries({bus:["scanStep","maskAt"], directory:["scanStep","pidBytes"], address:["levelStep","nameStep"],slotTable:["scanStep","rowFields"]}).map(([key,keys])=>{
          const data=flow[key as keyof Flow]
          return !!data && typeof data==="object" && <ProtocolEditor key={key} data={data} keys={keys} change={v=>patch({[key]:v})}/>
        })}
        {flow.steps.map((s,j)=>{
          const set=(v:Partial<Step>)=>patch({steps:replace(flow.steps,j,v)})
          const variant = sys?.audio?.negotiation?.branches.some(b=>b.query===j)
          return <section key={j} className="grid gap-2 rounded-xl bg-surface p-3">
            <strong dir="ltr" className="text-xs">#{j} · {s.op.toUpperCase()} · ≥ {s.min} B</strong>
            {simple && <div className="flex gap-2 justify-end">
              <Button type="button" size="sm" variant="secondary" isDisabled={flow.steps.length>=16} onPress={()=>patch({steps:[...flow.steps,structuredClone(s)]})}><Plus size={14}/>{t("复制")} #{j}</Button>
              {j===flow.steps.length-1 && j>0 && <Button type="button" size="sm" variant="ghost" onPress={()=>patch({steps:flow.steps.slice(0,-1)})}><Trash2 size={14}/>{t("删除")}</Button>}
            </div>}
            <ProtocolEditor data={s} keys={["record","recordLayout","sum","confirm","acceptAny","rejectAny","onlyIfAny","stale","stop","abort","repeatDelay",...(s.enter?.length?["enterDelay"]:[])]} change={set}/>
            {s.fragments && <ProtocolEditor data={s.fragments} keys={["prefix","lengthMask","tag","marker","jsonType","binaryType","binaryPrefix","fields"]} change={fragments=>set({fragments})}/>}
            {variant && <div className="flex items-end gap-2"><ByteInput key="command" fixed={false} value={s.request.slice(0,1)} change={([v])=>set({request:[v,s.request[1]]})}/><span className="font-mono p-2">XX</span></div>}
            {!variant && s.request.length>0 && <ByteInput fixed={!sys || !!sys.serial || sys.transport==="gatt"} value={s.request} change={request=>set({request})}/>}
            {(["enter","leave"] as const).map((key,n)=>s[key]?.length?<div className="grid gap-1 text-xs" key={key}><span>{n===0?"↳":"↲"} {key.toUpperCase()}</span><ByteInput value={s[key]!} change={v=>set({[key]:v})}/></div>:null)}
            {!!s.waits?.length && <div className="grid grid-cols-3 gap-2">{s.waits.map((v,k)=><NumberBox key={k} label={"RX "+(k+1)+" · ms"} n={v} max={1000} set={n=>set({waits:s.waits!.map((old,i)=>i===k?n:old)})}/>)}</div>}
            {s.sequence && <div className="grid grid-cols-3 gap-2">{s.sequence.map((v,k)=><NumberBox key={k} label={"SEQ · "+[t("字节位置"),"OR",t("掩码")][k]} n={v} min={k===0&&v!==0?1:0} max={k===0?s.request.length-1:65535} set={n=>set({sequence:s.sequence!.map((old,i)=>i===k?n:old)})}/>)}</div>}
            {!!s.alternate?.length && <><span className="text-xs">↳ 2</span><ByteInput value={s.alternate} change={alternate=>set({alternate})}/></>}
            {s.retryQuery && <><span className="text-xs">↳ × {s.retryQuery[0]+1}</span><ByteInput value={s.retryQuery[1]} change={request=>set({retryQuery:[s.retryQuery![0],request]})}/></>}
            {s.retryDelay!=null && s.retryDelay>0 && <NumberBox label={"↻ · ms"} max={1000} n={s.retryDelay} set={retryDelay=>set({retryDelay})}/>}
            {s.fragments && <><span className="text-xs">↳ {t("电量报告")}</span><ByteInput value={s.fragments.next} change={next=>set({fragments:{...s.fragments!,next}})}/></>}
            <div className="grid grid-cols-3 gap-2">
              {(!passive || audio) && (sys ? sys.transport!=="gatt" : ["output","input","burst","property","call","register"].includes(s.op)||s.op==="feature"&&!s.size) ? <NumberBox label={t("响应超时")+" (ms)"} min={1} max={5000} n={s.timeout} set={timeout=>set({timeout})}/> : null}
              {(!sys || sys.transport==="accessory") && !s.fragments && !["burst","input"].includes(s.op) && <NumberBox label={t("发送")+" → ms"} max={1000} n={s.delay} set={delay=>set({delay})}/>}
              {s.reads!=null && <NumberBox label={"RX ×"} min={(s.discard||0)+1} max={64} n={s.reads} set={reads=>set({reads})}/>}
              {!sys && s.op!=="send" && s.op!=="slots" && <NumberBox label={t("最大值")+" ×"} min={1} max={10} n={s.attempts} set={attempts=>set({attempts})}/>}
            </div>
            {s.op!=="send" && <><Filters name={"✓ "+t("匹配条件")} tests={s.accept} slots={1} change={accept=>set({accept})}/>
              <Filters name={"× "+t("匹配条件")} tests={s.reject??[]} slots={1} change={reject=>set({reject})}/></>}
            {j>0 && !audio && <>
              <Filters name={"IF · "+t("匹配条件")} tests={s.onlyIf} slots={j} change={onlyIf=>set({onlyIf})}/>
              <Filters name={"IF NOT · "+t("匹配条件")} tests={s.skipIf} slots={j} change={skipIf=>set({skipIf})}/>
              {s.request.length>1 && <details>
                <summary className="text-sm cursor-pointer">{t("电量报告")} → {t("发送数据")} · {s.copy.length}</summary>
                {s.copy.map((row,k)=><div key={k} className="flex gap-1 mt-2 items-end">
                  <div className="grid min-w-0 grid-cols-2 sm:grid-cols-4 gap-2">
                    {row.map((v,col)=><NumberBox key={col} n={v} label={["#",t("字节位置"),"→ "+t("字节位置"),"B"][col]}
                      min={col>=2?1:0} max={[j-1,1023,s.request.length-1,s.request.length-1][col]}
                      set={x=>set({copy:s.copy.map((r,h)=>h===k?r.map((y,b)=>b===col?x:y):r)})}/>)}
                  </div>
                  <Button type="button" variant="ghost" size="sm" isIconOnly aria-label={t("删除")} onPress={()=>set({copy:s.copy.filter((_,h)=>h!==k)})}><Trash2 size={14}/></Button>
                </div>)}
                <Button type="button" size="sm" variant="secondary" className="mt-2" isDisabled={s.copy.length>=16}
                  onPress={()=>set({copy:[...s.copy,[j-1,0,1,1]]})}><Plus size={14}/>{t("添加")}</Button>
              </details>}
            </>}
          </section>
        })}
        {flow.steps.some(s=>s.request.length>0) && <p className="text-xs text-muted">{risk()}</p>}
        {flow.fields.map((f,j)=>{
          const set = (p:Partial<Field>)=>patch({fields:replace(flow.fields,j,p)})
          return <section key={j} className="flex flex-col gap-2 border-t border-separator pt-3">
            <div className="flex items-center justify-between gap-2">
              <strong className="text-sm">{f.offline?t("未连接"):t("电池")} {j+1}</strong>
              <Button type="button" size="sm" variant="ghost" isDisabled={flow.fields.length===1}
                onPress={()=>patch({fields:flow.fields.filter((_,k)=>k!==j)})}><Trash2 size={14}/>{t("删除")}</Button>
            </div>
            {!f.offline && <>
              <TextField value={f.label??""} onChange={s=>set({label:s||null})} maxLength={40}>
                <Label>{t("部件名称")}</Label><Input/>
              </TextField>
              <div className="grid grid-cols-3 gap-2">
                <NumberBox label={t("电量报告")+" #"} n={f.from[0]} max={slots-1} set={n=>set({from:[n,f.from[1]]})}/>
                <NumberBox label={t("电量位置")} n={f.from[1]} max={1023} set={n=>set({from:[f.from[0],n]})}/>
                <NumberBox label={t("电量掩码")} n={f.mask} min={1} set={mask=>set({mask})}/>
              </div>
              <div className="grid grid-cols-4 gap-2">
                <NumberBox label=">>" n={f.shift} max={7} set={shift=>set({shift})}/>
                <NumberBox label="×" n={f.scale} set={scale=>set({scale})}/>
                <NumberBox label="+" n={f.add} min={-32768} max={32767} set={add=>set({add})}/>
                <NumberBox label="÷" n={f.divide} min={1} set={divide=>set({divide})}/>
              </div>
              <div className="flex flex-wrap gap-3 text-xs">
                <label className="flex gap-2"><input type="checkbox" checked={!!f.word} onChange={e=>set({word:e.target.checked})}/>16 bit · LE</label>
                <label className="flex gap-2"><input type="checkbox" checked={!!f.voltage} onChange={e=>set({voltage:e.target.checked?[f.from[0],0,1]:null})}/>mV</label>
                <label className="flex gap-2"><input type="checkbox" checked={!!f.chargeAlways} onChange={e=>set({chargeAlways:e.target.checked})}/>{t("充电中")} · 1</label>
              </div>
              {f.divisor && <div className="grid grid-cols-2 gap-2">{f.divisor.map((v,k)=><NumberBox key={k} label={t("最大值")+(k===0?" · #":" · byte")} n={v} max={k===0?slots-1:1023} set={n=>set({divisor:f.divisor!.map((old,i)=>i===k?n:old)})}/>)}</div>}
              {f.voltage && <div className="grid grid-cols-3 gap-2">
                {f.voltage.map((v,k)=><NumberBox key={k} label={["mV · #","mV · MSB","mV · LSB"][k]} n={v} max={k===0?slots-1:1023} set={n=>set({voltage:f.voltage!.map((old,i)=>i===k?n:old)})}/>)}
              </div>}
              {(["curve","mvSteps"] as const).map(key=>f[key]?.length?<details key={key}>
                <summary className="cursor-pointer text-sm">mV → % · {f[key]!.length}</summary>
                {f[key]!.map((row,k)=><div key={k} className="grid grid-cols-2 gap-2 mt-1">
                  {row.map((v,h)=><NumberBox key={h} label={h===0?"mV":"%"} n={v} min={h===0&&k>0?f[key]![k-1][0]+1:0}
                    max={h===0?(k+1<f[key]!.length?f[key]![k+1][0]-1:65535):100}
                    set={n=>set({[key]:f[key]!.map((old,i)=>i===k?old.map((x,j)=>h===j?n:x):old)})}/>)}
                </div>)}
              </details>:null)}
              {!!f.levels?.length && <details>
                <summary className="cursor-pointer text-sm">{t("原始电量")} → % · {f.levels.length}</summary>
                <div className="grid grid-cols-4 gap-2 pt-2">
                  {f.levels.map((v,k)=><NumberBox key={k} label={hex(k)+" → %"} max={100} n={v} set={n=>set({levels:f.levels!.map((old,i)=>i===k?n:old)})}/>)}
                </div>
              </details>}
            </>}
            {f.unless?.length ? <Filters name={"IF NOT · "+t("匹配条件")} tests={f.unless} slots={slots} change={unless=>set({unless})}/> : null}
            {(["when","charging","full"] as const).map((key,k)=>f.offline&&k!==0?null:
              <Filters key={key} name={[t("匹配条件"),t("充电中"),t("已充满")][k]} slots={slots}
                tests={f[key]} change={v=>set({[key]:v})}/>)}
          </section>
        })}
        <Button type="button" size="sm" variant="secondary" isDisabled={flow.fields.length>=24 || flow.fields.every(f=>f.offline)}
          onPress={()=>{
            const next=flow.fields.filter(f=>!f.offline).map((f,j)=>({...f,label:f.label||t("电池")+" "+(j+1)}))
            const part={...next[0],label:t("电池")+" "+(next.length+1)}
            if (audio) {
              const at = [0,2,4].find(o=>!next.some(f=>f.from[1]===o)) ?? 0
              part.from=[0,at]
              part.when=[[0,at,0,100,255]]
              part.charging=[[0,at+1,1,1,255]]
            }
            patch({fields:[...next,part,...flow.fields.filter(f=>f.offline)]})
          }}><Plus size={14}/>{t("添加")} · {t("电池")}</Button>
      </div>
    </details>
  })
}
