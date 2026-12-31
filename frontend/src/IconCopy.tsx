import { useContext } from "react"
import { PixelContext } from "./PixelMark"
import { DesignCopy, type CopySource } from "./DesignCopy"
import { transferIcon } from "./DesignTransfer"
import { IconPreview, type IconLayout, type IconReading } from "./IconLayout"
import { defaultDeviceTrayStyle, iconExample, readIconDesign } from "./IconPresets"
import { sameDesignData } from "./StudioLayers"
import { designNames } from "./designNames"
import { defaultDockAppearance, followSharedTray, hasDockDesign, hasTrayDesign, type Device, type Settings } from "./model"
import { t } from "./i18n"

type Scope = "device" | "single" | "shared"
type Surface = "dock" | "single" | "tray"
type Draft = {layout:IconLayout; image:string|null}
type Props = {
  d:Device; settings:Settings; devices?:Device[]; names?:Map<string,string>; dock:boolean; scope:Scope
  draft:Draft; saved:Draft; variant:number; height:number; percent:number; light:boolean
  reading:IconReading
  apply:(design:Draft,all:boolean)=>void
}
const titles = {dock:"任务栏图标", single:"合并图标", tray:"独立托盘图标"}
const surfaces:Surface[] = ["tray","single","dock"]

// Decompose native presets into editable layers. Resolve inherited artwork
// before copying so another device never supplies the destination's readings.
function common(d:Device, s:Settings, surface:Surface, builtin = false, pixel = false):Draft {
  if (surface === "dock") {
    const defaults = builtin ? { ...s, dock_default_style:null, dock_default_color:null, dock_default_symbol_color:null, dock_default_digit_color:null, dock_default_label:null, dock_halo:false } : s
    return readIconDesign({...d,pref:{...d.pref,...defaultDockAppearance}},defaults,true,pixel)
  }
  const single = surface === "single"
  const preset = {
    tray_style: single ? s.tray_style : s.device_tray_style,
    tray_symbol_color: single ? s.tray_symbol_color : s.device_tray_symbol_color,
    tray_digit_color: single ? s.tray_digit_color : s.device_tray_digit_color,
    tray_color: single ? s.tray_color : s.device_tray_color,
    tray_layout: single ? s.single_tray_layout : s.device_tray_layout,
    tray_image: single ? s.single_tray_image : s.device_tray_image,
  }
  const factory = single ? {tray_style:"classic" as const,tray_color:"#22c55e"} :
    {tray_style:defaultDeviceTrayStyle,tray_color:"#58a6ff"} as const
  return readIconDesign({...d,pref:{...d.pref,...followSharedTray,...(builtin ? factory : preset)}},{...s,device_tray_symbol_color:null,device_tray_digit_color:null},false)
}

export function IconCopy({d,settings,devices=[],names,dock,scope,draft,saved,variant,height,percent,light,reading,apply}:Props) {
  const target:Surface = dock ? "dock" : scope === "single" ? "single" : "tray"
  const pixel = useContext(PixelContext)
  const destination = scope === "single" ? t("单个图标") : scope === "shared" ? t("通用样式") : names?.get(d.key) ?? d.title
  const condition = draft.layout.rules?.[variant]?.condition
  function areas() {
    const labels = names ?? designNames(devices)
    return [target,...surfaces.filter(area=>area!==target)].map(from=>{
      const sources:CopySource<IconLayout>[] = []
      const here = from === target
      const current:CopySource<IconLayout> = {kind:"current",title:t("当前设计"),...draft,omit:variant}
      if (here && condition) sources.push(current)
      if (here && !sameDesignData(draft,saved)) sources.push({kind:"saved",title:t("已保存的设计"),...saved})
      const other:CopySource<IconLayout>[] = []
      const following:CopySource<IconLayout>[] = []
      if (from !== "single") {
        const taskbar = from === "dock"
        for (const device of devices) {
          const own = scope === "device" && device.key === d.key
          if (device.pref.hidden || (own && here)) continue
          const custom = taskbar ? hasDockDesign(device.pref) : hasTrayDesign(device.pref)
          const design = custom ? readIconDesign(device,settings,taskbar,pixel) : common(device,settings,from,false,pixel)
          const row:CopySource<IconLayout> = {kind:"device",device,title:labels.get(device.key) ?? device.title,
            detail:own ? t("当前设备") : !custom ? t("跟随默认") : undefined,...design}
          if (own) sources.push(row)
          else (custom ? other : following).push(row)
        }
      }
      const builtin = common(d,settings,from,true,pixel)
      if (!here || scope === "device") {
        const shared = common(d,settings,from,false,pixel)
        if (!sameDesignData(builtin,shared)) {
          sources.push({kind:"shared",title:t(from === "single" ? "合并图标" : "通用设计"),...shared})
        }
      }
      sources.push({kind:"builtin",title:t("内置默认设计"),...builtin})
      if (here && !condition && draft.layout.rules?.length) sources.push(current)
      sources.push(...other,...following)
      return {title:t(titles[from]),sources,convert:(base:IconLayout)=>transferIcon(base,from==="dock",dock,height)}
    })
  }
  return <DesignCopy<IconLayout> areas={areas} destination={destination} condition={condition} width={64}
    render={(copy,condition)=>{
      const {pct,level} = condition ? iconExample(condition) : {pct:percent,level:reading}
      return <span className="copy-icon" data-light={light}><IconPreview d={d} settings={settings} layout={copy.layout}
        image={copy.image} dock={dock} percent={pct} light={light} reading={level} /></span>
    }}
    apply={(value,all)=>apply({layout:value.layout,image:value.image ?? null},all)} />
}
