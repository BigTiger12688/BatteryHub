import { useMemo, useState, type ReactNode } from "react"
import { Button, Label, ListBox, Modal, SearchField, Select, Switch, Tooltip } from "@heroui/react"
import { ArrowRight, Check, Copy, FileClock, Layers, LayoutTemplate, Monitor, PencilLine, Users } from "lucide-react"
import { type Condition, type Rule } from "./batteryRules"
import { ruleTitle } from "./BatteryRuleEditor"
import { type Canvas, type Conversion, drawing, transfer } from "./DesignTransfer"
import { deviceMatcher } from "./deviceMatcher"
import { deviceIcon } from "./Devices"
import { t } from "./i18n"
import type { Device } from "./model"
import "./DesignCopy.css"

const marks = { current:PencilLine, saved:FileClock, shared:Users, builtin:LayoutTemplate, device:Monitor }
export type CopySource<T> = Canvas<T> & {
  title:string
  kind:keyof typeof marks
  device?:Device
  dirty?:boolean
  detail?:string
  canvasTitle?:string
  // Exclude just the canvas that is being edited. Sibling designs remain available.
  omit?:number
}
type Root<T> = { width?:number; height:number; items:unknown[]; rules?:Rule<T>[] }
type Area<T> = { title:string; sources:CopySource<T>[]; convert:(base:T)=>Conversion<T> }
type Props<T extends Root<T>> = {
  destination:string
  condition?:Condition
  width:number
  areas:()=>Area<T>[]
  render:(drawing:Canvas<T>, previewCondition?:Condition)=>ReactNode
  apply:(copy:Canvas<T>,all:boolean)=>void
  disabled?:boolean
}

export function DesignCopy<T extends Root<T>>(props: Props<T>) {
  const [areas, open] = useState<Area<T>[]>()
  return <>
    <Tooltip delay={320}>
      <Button className="copy-trigger" variant="secondary" size="sm" aria-label={t("从…复制")}
        isDisabled={props.disabled} onPress={() => open(props.areas())}>
        <Copy size={14} aria-hidden /><span>{t("从…复制")}</span>
      </Button>
      <Tooltip.Content>{t("选择复制来源")}</Tooltip.Content>
    </Tooltip>
    {areas && <CopyPicker {...props} areas={areas} close={()=>open(undefined)} />}
  </>
}

function CopyPicker<T extends Root<T>>({ areas, destination, condition, width, apply, render, close }:
  Omit<Props<T>,"areas"> & { areas:Area<T>[]; close:()=>void }) {
  const [tab, setTab] = useState(0)
  const [query, search] = useState("")
  const [selection, select] = useState<{ row:CopySource<T>; index?:number }>()
  const [family, setFamily] = useState(false)
  const area = areas[tab]
  // Keep the current design's default and each sibling visible by name.
  // Other devices stay grouped so a long list of conditions stays searchable.
  const sources = useMemo(() => area.sources.flatMap<CopySource<T>>(row => {
    if (row.omit == null) return [row]
    const siblings = row.layout.rules ?? []
    return [undefined,...siblings.map(r=>r.condition)].flatMap((c,i) => {
      if (i - 1 === row.omit) return []
      const title = ruleTitle(c)
      return [{ ...drawing(row,i-1),kind:row.kind,title,detail:row.title,canvasTitle:title }]
    })
  }),[area])
  const matches = deviceMatcher(query, t)
  const rows = sources.filter(r => r.device ? matches(r.device, r.title)
    : [r.title,r.detail].join(" ").normalize("NFKC").toLowerCase().includes(query.trim().normalize("NFKC").toLowerCase()))
  const source = selection && rows.includes(selection.row) ? selection.row : rows[0]
  const list = source?.layout.rules ?? []
  const options = [undefined,...list.map(r=>r.condition)].map((c,i)=>({id:i-1,title:ruleTitle(c)}))
  const index = (selection?.row === source ? selection?.index : undefined) ?? options[0]?.id ?? -1
  const offerAll = !condition && !!list.length && source?.kind !== "current"
  const all = offerAll && family
  const result = useMemo(() => source && transfer(source,index,all,area.convert),[source,index,all,area])
  // Browsing an individual condition in whole-design mode must only affect
  // the example. The full set, including its default, remains the payload.
  const preview = useMemo(() => result && (all ? drawing(result,index) : result), [all,result,index])
  const previewCondition = all ? result?.layout.rules?.[index]?.condition : undefined
  const w = preview?.layout.width ?? width
  const h = preview?.layout.height ?? 1
  const ratio = w / h
  const eligible = !!result && !result.overflow && !result.controlsOnly
  const where = [destination, areas[0].title, all ? t("整套设计") : ruleTitle(condition)].join(" · ")
  function replace() {
    if (!result || !eligible) return
    // Commit exactly what was shown, even if a background refresh rewrote the original.
    apply(structuredClone({layout:result.layout, image:result.image}),all)
    close()
  }
  return <Modal>
    <Modal.Backdrop isOpen onOpenChange={v=>{ if (!v) close() }}>
      <Modal.Container placement="center" size="lg" scroll="inside" className="copy-container">
        <Modal.Dialog className="design-copy">
          <Modal.CloseTrigger aria-label={t("关闭")} />
          <Modal.Header>
            <Modal.Heading>{t("选择复制来源")}</Modal.Heading>
            <div className="copy-to"><ArrowRight size={14} aria-hidden />{t("复制到")} <strong title={where}>{where}</strong></div>
          </Modal.Header>
          <Modal.Body>
            <div className="copy-surfaces" role="group" aria-label={t("来源界面")}>
              {areas.map((a,i) => <Button key={a.title} size="sm" variant={i===tab?"secondary":"ghost"}
                aria-pressed={i===tab} onPress={() => {
                  setTab(i); select(undefined); setFamily(false); search("")
                }}>{a.title}</Button>)}
            </div>
            <div className="copy-grid">
              <div className="copy-browser">
                <SearchField aria-label={t("搜索来源")} value={query} onChange={v=>{search(v);select(undefined);setFamily(false)}}>
                  <SearchField.Group>
                    <SearchField.SearchIcon />
                    <SearchField.Input placeholder={t("搜索来源")} />
                    <SearchField.ClearButton />
                  </SearchField.Group>
                </SearchField>
                <div className="copy-rows" role="group" aria-label={t("复制来源")} key={tab+":"+query}>
                  {rows.map((row,i)=>{
                    const Mark = row.device ? deviceIcon(row.device) : marks[row.kind]
                    const count = row.layout.rules?.length ?? 0
                    return <Button size="sm" key={i} variant={source===row?"secondary":"ghost"}
                      className="copy-row" data-source={row.kind} aria-pressed={source===row}
                      onPress={()=>{ select({row});setFamily(false) }}>
                      <Mark size={17} aria-hidden />
                      <span title={row.title}><strong>{row.title}</strong><small>
                        {[row.dirty && t("草稿"),row.detail,t("{n} 个图层").replace("{n}",String(row.layout.items.length)),
                          count && t("{n} 个条件").replace("{n}",String(count))].filter(Boolean).join(" · ")}
                      </small></span>
                      {source===row && <Check size={15} aria-hidden />}
                    </Button>
                  })}
                  {!rows.length && <p>{t("没有匹配的来源")}</p>}
                </div>
              </div>
              {source && result && preview && <div className="copy-result">
                <div className="copy-variant">
                  <strong>{t(all ? "预览条件" : "来源设计")}</strong>
                  {options.length > 1 ? <Select aria-label={t(all ? "预览条件" : "来源设计")} value={String(index)}
                    onChange={value=>{if (value!=null) select({row:source,index:Number(value)})}}>
                    <Select.Trigger><Select.Value /><Select.Indicator /></Select.Trigger>
                    <Select.Popover><ListBox>
                      {options.map(o=><ListBox.Item id={String(o.id)} key={o.id} textValue={o.title}>
                        <Label>{o.title}</Label><ListBox.ItemIndicator />
                      </ListBox.Item>)}
                    </ListBox></Select.Popover>
                  </Select> : <span>{source.canvasTitle ?? options[0]?.title}</span>}
                </div>
                <div className="copy-stage" inert>
                  <div className="copy-art" style={{aspectRatio:w+"/"+h,
                    width:"min(94%, "+(90*ratio)+"cqh, "+Math.max(w*1.6,164)+"px)"}}>
                    {render(preview,previewCondition)}
                  </div>
                </div>
                <div className="copy-caption"><Layers size={13} aria-hidden />
                  {t("目标效果")} · {t("{n} 个图层").replace("{n}",String(preview.layout.items.length))} · {w} × {h}
                  {result.scaled && " · " + t("已适配目标尺寸")}
                </div>
                {offerAll && <Switch size="sm" isSelected={all} onChange={setFamily} className="copy-switch" aria-label={t("同时复制全部条件")}>
                  <Switch.Content><Switch.Control><Switch.Thumb /></Switch.Control>
                    <span>{t("同时复制全部条件")}</span>
                  </Switch.Content>
                </Switch>}
                {result.controlsOnly ? <p role="alert">{t("画布里只有悬停标题或按钮，无法复制到这里。")}</p> :
                  result.skippedControls && <p className="copy-hint">{t("目标界面不支持悬停标题和按钮，复制时将省略。")}</p>}
                {result.overflow && <p role="alert" className="text-danger">{t("图层数超过目标上限，请选择其他设计。")}</p>}
              </div>}
            </div>
          </Modal.Body>
          <Modal.Footer>
            <p className={all ? "copy-warning" : ""}>
              {all ? t("将替换默认设计和全部条件。可撤销。") : t("只替换当前画布，保留其他条件。可撤销。")}
            </p>
            <Button size="sm" variant="ghost" onPress={close}>{t("取消")}</Button>
            <Button size="sm" isDisabled={!eligible} onPress={replace}><Copy size={14} aria-hidden />
              {t(all?"复制整套设计":"复制到当前画布")}</Button>
          </Modal.Footer>
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  </Modal>
}
