import { useContext, useEffect, useRef, useState } from "react"
import { Button, ListBox, Select } from "@heroui/react"
import { ImageOff, ImagePlus } from "lucide-react"
import { call } from "./model"
import { MotionContext } from "./useMotion"
import { isMedia, validMedia, type CardMedia, type Layer, type MediaKind } from "./CardStudioLayout"
import { t } from "./i18n"

const errors: Record<string,string> = {
  media_invalid:"不支持的图片格式或图片已损坏。",
  media_size:"图片和动图最大 8 MB，SVG 最大 1 MB。",
  media_missing:"图片不可用，请重新选择。",
  media_write:"无法保存图片，请检查应用数据目录。",
  media_picker:"无法打开文件选择窗口，请重试。",
}
export const mediaMessage = (reason:unknown) => t(errors[String(reason)] || errors.media_invalid)

// Only use local, typed images. Never insert SVG markup into the app DOM.
// One object URL per asset per window, including duplicated device cards.
type Resource = { url:string; width:number; height:number }
async function load(media:CardMedia, freeze:boolean): Promise<Resource> {
  const bytes = await call<ArrayBuffer>("card_media_bytes",{id:media.id})
  const image = new Image()
  let url = URL.createObjectURL(new Blob([bytes],{type:media.mime}))
  try {
    image.src = url
    await image.decode()
    const {naturalWidth:width,naturalHeight:height} = image
    if (!width || !height) throw "media_invalid"
    if (freeze && media.mime!=="image/jpeg" && media.mime!=="image/svg+xml") {
      // Respect reduced motion for GIF, animated WebP and APNG.
      const canvas=document.createElement("canvas")
      const ratio=Math.min(1,2048/Math.max(width,height))
      canvas.width=Math.max(1,Math.round(width*ratio))
      canvas.height=Math.max(1,Math.round(height*ratio))
      const ctx=canvas.getContext("2d")
      if(!ctx) throw "media_invalid"
      ctx.drawImage(image,0,0,canvas.width,canvas.height)
      const still=await new Promise<Blob>((resolve,reject)=>canvas.toBlob(b=>b ? resolve(b) : reject("media_invalid")))
      URL.revokeObjectURL(url)
      url=URL.createObjectURL(still)
    }
    return {url,width,height}
  } catch (e) {
    URL.revokeObjectURL(url)
    throw e
  }
}
type Entry = {
  users:number; promise:Promise<Resource>; cleanup?:number
  state:"loading"|"restored"|"ready"|"failed"
  listeners:Set<() => void>
}
const cache = new Map<string,Entry>()
const cacheKey = (media:CardMedia, freeze:boolean) => media.id+"/"+media.mime+"/"+freeze

function retryFailed(key:string, entry:Entry) {
  if (cache.get(key)!==entry) return
  clearTimeout(entry.cleanup)
  cache.delete(key)
  // All visible copies subscribe to the same replacement load. Hidden
  // layers will acquire it when they become visible again.
  for (const retry of [...entry.listeners]) retry()
}

// Importing a missing image restores its bytes under the same ID, so even
// a mounted layer whose props haven't changed must get another chance.
export function refreshStudioMedia(media:CardMedia[]) {
  for (const asset of media) for (const freeze of [false,true]) {
    const key=cacheKey(asset,freeze)
    const entry=cache.get(key)
    if (entry?.state==="failed") retryFailed(key,entry)
    else if (entry?.state==="loading") entry.state="restored"
  }
}

function acquire(media:CardMedia, freeze:boolean, retry?:() => void) {
  const key=cacheKey(media,freeze)
  let entry=cache.get(key)
  if (!entry) {
    const next:Entry={users:0,promise:load(media,freeze),state:"loading",listeners:new Set()}
    cache.set(key,next)
    entry=next
    void next.promise.then(()=>{next.state="ready"},()=>{
      // A read started before an import may finish after it. Coalesce
      // overlapping imports and only retry if that read actually failed.
      if (next.state==="restored") retryFailed(key,next)
      else next.state="failed"
    })
  }
  const resource=entry
  clearTimeout(resource.cleanup)
  if (retry) resource.listeners.add(retry)
  resource.users++
  return {
    promise:resource.promise,
    release(){
      if (retry) resource.listeners.delete(retry)
      if (--resource.users || cache.get(key)!==resource) return
      resource.cleanup=window.setTimeout(()=>{
        if (resource.users || cache.get(key)!==resource) return
        cache.delete(key)
        void resource.promise.then(r=>URL.revokeObjectURL(r.url),()=>{})
      },500)
    },
  }
}

export async function chooseMedia(kind:MediaKind) {
  const media=await call<CardMedia|null>("pick_card_media",{kind})
  if (!media) return
  if (!validMedia(kind,media)) throw "media_invalid"
  refreshStudioMedia([media])
  const lease=acquire(media,false)
  try {
    const {width,height}=await lease.promise
    return {media,width,height}
  } finally {lease.release()}
}

export function StudioMedia({item,editing}:{item:Layer;editing?:boolean}) {
  const host=useRef<HTMLSpanElement>(null)
  const [src,setSrc]=useState<string>()
  const freeze=useContext(MotionContext)!=="full"
  const id=item.media?.id, mime=item.media?.mime
  useEffect(()=>{
    const el=host.current!
    const media={id,mime}
    setSrc(undefined)
    if (!validMedia(item.kind,media)) {setSrc("");return}
    let lease:ReturnType<typeof acquire>|undefined
    let visible=false
    const retry=()=>{
      lease?.release()
      lease=undefined
      refresh()
    }
    const refresh=()=>{
      if (visible && !document.hidden) {
        if (lease) return
        const pending=lease=acquire(media,freeze,retry)
        void pending.promise.then(result=>{
          if (lease===pending) setSrc(result.url)
        },()=>{if(lease===pending) setSrc("")})
      } else {
        lease?.release()
        lease=undefined
        setSrc(undefined)
      }
    }
    const observer=new IntersectionObserver(([entry])=>{visible=entry.isIntersecting;refresh()})
    observer.observe(el)
    document.addEventListener("visibilitychange",refresh)
    return ()=>{
      observer.disconnect()
      document.removeEventListener("visibilitychange",refresh)
      lease?.release()
      lease=undefined
    }
  },[id,mime,item.kind,freeze])
  return <span className="studio-media" ref={host} aria-hidden>
    {src ? <img src={src} alt="" draggable={false} style={{objectFit:item.mediaFit??"contain"}} /> :
      editing && src==="" && <ImageOff size={16} />}
  </span>
}

export function MediaTools({item,patch,replace}:{item:Layer;patch:(p:Partial<Layer>)=>void;replace:()=>void}) {
  if (!isMedia(item.kind)) return null
  return <>
    <Button size="sm" variant="secondary" onPress={replace}>
      <ImagePlus size={15} aria-hidden/>{t(item.media?"更换图片":"选择图片")}
    </Button>
    <Select aria-label={t("适应方式")} value={item.mediaFit??"contain"} onChange={value=>{
      if (value==="contain" || value==="cover" || value==="fill") patch({mediaFit:value})
    }}>
      <Select.Trigger><Select.Value/><Select.Indicator/></Select.Trigger>
      <Select.Popover><ListBox>
        <ListBox.Item id="contain">{t("完整显示")}</ListBox.Item>
        <ListBox.Item id="cover">{t("裁剪填充")}</ListBox.Item>
        <ListBox.Item id="fill">{t("拉伸")}</ListBox.Item>
      </ListBox></Select.Popover>
    </Select>
  </>
}
