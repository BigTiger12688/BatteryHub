import { Button, Input } from "@heroui/react"
import { RuleChoice } from "./RuleChoice"
import { t } from "./i18n"

export type Calibration = {
  reportedLevel?: string
  preferredSource?: string
  curveSource?: string
  learning?: boolean
  maxCorrection?: number
  validationRuns?: number
  learnEndpoints?: boolean
  resolution?: number
  lowAt?: number
  curve?: number[]
}
export type Signal = { offset: number; mask: number; report?: number; inverted?: boolean }
export type Telemetry = { voltage?: { offset: number; bigEndian?: boolean; report?: number }; low?: Signal }
type Fields = Telemetry & {full?: Signal}
const gauges = () => [
  ["unknown", t("未知")], ["percentage", "0–100%"], ["coarsePercentage", t("分档百分比")],
  ["fuelGauge", t("电量计")], ["voltageOnly", t("仅电压")], ["bars", t("格数")], ["statusOnly", t("状态码")],
] as [string,string][]
const origins = () => [
  ["unknown", t("未知")], ["manufacturer", t("厂商提供")], ["manufacturerReference", t("厂商参考曲线")],
  ["measured", t("实测")], ["community", t("社区")], ["generic", t("通用")], ["learned", t("自动学习")],
] as [string,string][]
const sources = () => [["auto", t("默认")], ["reported", t("原始电量")], ["voltageCurve", t("电压校准")]] as [string,string][]
export const provenance = (v?: string) => origins().find(([key]) => key === v)?.[1] ?? t("未知")
export const sourceLabel = (v?: string) => sources().find(([key]) => key === v)?.[1] ?? t("默认")
function Field({ label, value, min, max, set }: {label:string;value?:number;min:number;max:number;set:(n?:number)=>void}) {
  return <label className="flex flex-col gap-1 text-xs text-muted min-w-0 justify-end">
    {label}
    <Input className="min-w-0 w-full text-foreground tabular-nums" aria-label={label} type="number" min={min} max={max} step={1} placeholder={min+"–"+max}
      value={value ?? ""} onChange={e=>set(e.target.value==="" ? undefined : Number(e.target.value))} />
  </label>
}
function Choice({label,...rest}:Parameters<typeof RuleChoice>[0]){
  return <div className="min-w-0 flex flex-col gap-1 justify-end"><span className="text-xs text-muted">{label}</span><RuleChoice label={label} {...rest}/></div>
}
export function SensorFields({value,change,single=false}:{value:Fields;change:(patch:Partial<Fields>)=>void;single?:boolean}){
  return <div className="flex flex-col gap-3">
    {(["voltage","low",...(single?["full" as const]:[])] as const).map(k=>{
      const f=value[k]
      const label=k==="voltage"?"mV":k==="low"?t("硬件低电信号"):t("设备确认充满")
      return <div key={k} className="flex flex-col gap-2">
        <div className="flex justify-between items-center gap-2 text-sm">{label}
          <Button size="sm" aria-label={(f?t("删除"):"+")+" "+label} variant="secondary" onPress={()=>change({[k]:f?undefined:k==="voltage"?{offset:1}:{offset:1,mask:1}})}>{f?t("删除"):"＋"}</Button>
        </div>
        {f && <div className="grid grid-cols-2 gap-2">
          {!single && <Field label={t("电量报告")+" · #"} value={f.report} min={0} max={7} set={report=>change({[k]:{...f,report}})}/>}
          <Field label={t("字节位置")} value={f.offset||undefined} min={1} max={255} set={offset=>change({[k]:{...f,offset:offset??0}})}/>
          {"mask" in f ? <>
            <Choice label={t("掩码")} value={String(f.mask)} options={Array.from({length:8},(_,i)=>[String(1<<i),(1<<i).toString(16).toUpperCase().padStart(2,"0")])}
              change={mask=>change({[k]:{...f,mask:+mask}})}/>
            <Choice label={label} value={f.inverted?"0":"1"} options={[["1","1"],["0","0"]]} change={v=>change({[k]:{...f,inverted:v==="0"}})}/>
          </>:<Choice label="mV" value={f.bigEndian?"BE":"LE"} options={[["LE","u16 LE"],["BE","u16 BE"]]} change={v=>change({voltage:{...f,bigEndian:v==="BE"}})}/>}
        </div>}
      </div>
    })}
  </div>
}
export function CalibrationEditor({value,change,base,children,disabled}:{value?:Calibration;change:(v?:Calibration)=>void;base?:number[];children?:React.ReactNode;disabled?:boolean}){
  const c=value??{}
  const set=(patch:Calibration)=>change({...c,...patch})
  const curve=c.curve??(Array.isArray(base)&&base.length===21?base:undefined)
  const adjustable=curve && (c.preferredSource??"auto")==="auto" && !["voltageOnly","coarsePercentage","fuelGauge"].includes(c.reportedLevel??"") && (c.resolution??1)<=2
  const invalid=curve?.some((n,i)=>!Number.isInteger(n)||n<500||n>20000||(i>0 && n<=curve[i-1]))
  return <details className="cal-editor rounded-2xl bg-surface-secondary p-4 min-w-0 [overflow-wrap:anywhere]">
    <summary className="cursor-pointer text-sm font-semibold">{t("电压校准")} · {t("校准学习")}</summary>
    <fieldset disabled={disabled} className="flex flex-col gap-4 min-w-0 pt-4">
      <div className="grid grid-cols-[repeat(auto-fit,minmax(min(155px,100%),1fr))] gap-3">
        <Choice label={t("上报类型")} options={gauges()} value={c.reportedLevel??"unknown"} change={reportedLevel=>set({reportedLevel})}/>
        <Choice label={t("优先来源")} options={sources()} value={c.preferredSource??"auto"} change={preferredSource=>set({preferredSource})}/>
        <Choice label={t("曲线来源")} options={origins()} value={c.curveSource??"unknown"} change={curveSource=>set({curveSource})}/>
        <Choice label={t("校准学习")} options={[["1",t("已启用")],["0",t("已停用")]]} value={c.learning===false?"0":"1"} change={v=>set({learning:v==="1"})}/>
        <Field label={t("电量步长")+" (%)"} min={1} max={50} value={c.resolution} set={resolution=>set({resolution})}/>
        <Field label={t("硬件低电信号")+" (%)"} min={0} max={50} value={c.lowAt} set={lowAt=>set({lowAt})}/>
      </div>
      <p className="text-xs text-muted leading-5">{t("只填设备触发低电信号的已知电量，未知请留空。")}</p>
      {c.learning!==false && !["bars","statusOnly","voltageOnly"].includes(c.reportedLevel??"") && <div className="flex flex-col gap-2">
        <strong className="text-sm">{t("分段学习")}</strong>
        <div className="grid grid-cols-[repeat(auto-fit,minmax(min(155px,100%),1fr))] gap-3">
          {c.reportedLevel!=="voltageOnly" && <Choice label={t("学习充放电端点")} options={[["1",t("已启用")],["0",t("已停用")]]} value={c.learnEndpoints===false?"0":"1"} change={v=>set({learnEndpoints:v==="1"})}/>}
          {adjustable && <>
            <Choice label={t("修正上限")+" (pp)"} options={["0","1","2","3"].map(v=>[v,v])} value={String(c.maxCorrection??2)} change={v=>set({maxCorrection:+v})}/>
            <Choice label={t("后续验证次数")} options={Array.from({length:10},(_,i)=>[String(i+3),String(i+3)])} value={String(c.validationRuns??3)} change={v=>set({validationRuns:+v})}/>
          </>}
        </div>
        <p className="text-xs text-muted leading-5">{t("按耗时回测，不能证明实际容量")}</p>
        {adjustable && <p className="text-xs text-muted leading-5">{t("设为 0 仅观察，不调整曲线")}</p>}
      </div>}
      {children}
      <div className="flex flex-wrap items-center gap-2">
        <strong className="text-sm me-auto">0–100% · mV</strong>
        {!curve && <Button variant="secondary" size="sm" onPress={()=>set({curve:Array(21).fill(0)})}>+ mV</Button>}
        {c.curve && <Button variant="secondary" size="sm" onPress={()=>set({curve:undefined,curveSource:undefined})}>{t("恢复默认")} · mV</Button>}
      </div>
      {curve && <>
        <div className="grid grid-cols-[repeat(auto-fit,minmax(82px,1fr))] gap-2" dir="ltr">
          {curve.map((v,i)=><Field key={i} label={i*5+"%"} min={500} max={20000} value={v||undefined} set={n=>{
            const next=[...curve];next[i]=n??0;set({curve:next,curveSource:c.curveSource==="manufacturerReference"||c.curveSource==="manufacturer"?"unknown":c.curveSource})
          }}/>)}
        </div>
        {invalid && <p className="text-xs font-medium" role="alert">500 ≤ V₀ &lt; V₅ &lt; … &lt; V₁₀₀ ≤ 20000 mV</p>}
      </>}
      {value && <Button variant="tertiary" size="sm" onPress={()=>change(undefined)}>{t("恢复默认")} · {t("电压校准")}</Button>}
    </fieldset>
  </details>
}
