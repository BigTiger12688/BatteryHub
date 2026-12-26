import { Button, Label, ListBox, Select } from "@heroui/react"
import { Split } from "lucide-react"
import { cellKey, splitCells, type Layer } from "./CardStudioLayout"
import { t } from "./i18n"
import { cellName } from "./reading"
import { hasCellReadings } from "./StudioCells"
import type { Device } from "./model"

const views = [["auto","名称和读数"],["name","仅名称"],["value","仅读数"],["state","仅状态"]] as const

export function CellTools({item,d,edit,split,capacity}:{
  item:Layer; d:Device; edit:(patch:Partial<Layer>)=>void; split:(layers:Layer[])=>void; capacity:number
}) {
  const names = d.batteries?.map(c=>c.name) ?? []
  const parts = [...new Set([...names,item.cell].filter(cellKey))]
  const layers = splitCells(item,names)
  const missing = item.cell && !names.includes(item.cell)
  return <div className="studio-cell-tools">
    {parts.length>0 && <Select aria-label={t("电池部件")} value={item.cell ? "#"+item.cell : "*"}
      onChange={key=>{if (key!=null) edit({cell:key === "*" ? undefined : String(key).slice(1)})}}>
      <Label>{t("电池部件")}</Label>
      <Select.Trigger><Select.Value /><Select.Indicator /></Select.Trigger>
      <Select.Popover><ListBox>
        {[undefined,...parts].map(part=>{
          const id = part ? "#"+part : "*"
          const label = part ? cellName(part,d.kind) : t("全部部件")
          return <ListBox.Item key={id} id={id} textValue={label}>
            <Label className="wrap-anywhere">{label}</Label><ListBox.ItemIndicator />
          </ListBox.Item>
        })}
      </ListBox></Select.Popover>
    </Select>}
    <Select aria-label={t("显示内容")} value={item.cellView ?? "auto"}
      onChange={key=>{
        const view = views.find(([id])=>id===key)?.[0]
        if (view) edit({cellView:view === "auto" ? undefined : view})
      }}>
      <Label>{t("显示内容")}</Label>
      <Select.Trigger><Select.Value /><Select.Indicator /></Select.Trigger>
      <Select.Popover><ListBox>
        {views.map(([id,label])=><ListBox.Item key={id} id={id} textValue={t(label)}>
          <Label>{t(label)}</Label><ListBox.ItemIndicator />
        </ListBox.Item>)}
      </ListBox></Select.Popover>
    </Select>
    {layers && <Button size="sm" variant="secondary" onPress={()=>split(layers)} isDisabled={layers.length>capacity}>
      <Split size={14} aria-hidden />{t("按部件拆分")}
    </Button>}
    {layers && layers.length>capacity && <p>{t("图层数量已达上限，请先删除一些图层。")}</p>}
    {missing ? <p>{t("当前设备未上报这个部件。可切换部件或等待它重新连接。")}</p> :
      !hasCellReadings(d) && <p>{t("设备暂未提供分电池数据。收到读数后会在这里显示。")}</p>}
  </div>
}
