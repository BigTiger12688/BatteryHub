import { useContext, useEffect, useRef, useState, type RefObject } from "react"
import { Button, ListBox, Select } from "@heroui/react"
import { ImageOff, ImagePlus } from "lucide-react"
import { call } from "./model"
import { MotionContext } from "./useMotion"
import { contourBounds } from "./ContourImage"
import { isMedia, validMedia, validContourMedia, type Design, type CardMedia, type Layer, type MediaKind } from "./CardStudioLayout"
import { t } from "./i18n"

const errors: Record<string,string> = {
  media_invalid:"不支持的图片格式或图片已损坏。",
  media_size:"图片和动图最大 8 MB，SVG 最大 1 MB。",
  media_missing:"图片不可用，请重新选择。",
  media_write:"无法保存图片，请检查应用数据目录。",
  mask_empty:"图片完全透明，请换一张图片。",
  mask_matte:"无法识别纯色底，请使用透明背景图片。",
  media_picker:"无法打开文件选择窗口，请重试。",
}
export const mediaMessage = (reason:unknown) => t(errors[String(reason)] || errors.media_invalid)

// Only use local, typed images. Never insert SVG markup into the app DOM.
// Each rendering of an asset shares one object URL across cards in a window.
type Resource = { url:string; width:number; height:number }
type RenderMode = boolean | "alpha" | "matte"
async function load(media:CardMedia, freeze:RenderMode): Promise<Resource> {
  const bytes = await call<ArrayBuffer>("card_media_bytes",{id:media.id})
  const image = new Image()
  let url = URL.createObjectURL(new Blob([bytes],{type:media.mime}))
  try {
    image.src = url
    await image.decode()
    const {naturalWidth:width,naturalHeight:height} = image
    if (!width || !height) throw "media_invalid"
    const mask=typeof freeze==="string"
    if (mask || (freeze && media.mime!=="image/jpeg" && media.mime!=="image/svg+xml")) {
      // Respect reduced motion for GIF, animated WebP and APNG.
      const canvas=document.createElement("canvas")
      // Rasterise small SVGs above their intrinsic size to keep the cutout crisp.
      const edge=Math.max(width,height)
      const ratio=mask && media.mime==="image/svg+xml" ? 1536/edge : Math.min(1,2048/edge)
      canvas.width=Math.max(1,Math.round(width*ratio))
      canvas.height=Math.max(1,Math.round(height*ratio))
      const ctx=canvas.getContext("2d")
      if(!ctx) throw "media_invalid"
      ctx.drawImage(image,0,0,canvas.width,canvas.height)
      if (mask) {
        const rgba=ctx.getImageData(0,0,canvas.width,canvas.height)
        const bounds=contourBounds(rgba.data,canvas.width,canvas.height,freeze==="matte")
        canvas.width=bounds.width
        canvas.height=bounds.height
        ctx.putImageData(rgba,-bounds.x,-bounds.y)
      }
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
const cacheKey = (media:CardMedia, freeze:RenderMode) => media.id+"/"+media.mime+"/"+freeze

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
  for (const asset of media) for (const freeze of [false,true,"alpha","matte"] as const) {
    const key=cacheKey(asset,freeze)
    const entry=cache.get(key)
    if (entry?.state==="failed") retryFailed(key,entry)
    else if (entry?.state==="loading") entry.state="restored"
  }
}

function acquire(media:CardMedia, freeze:RenderMode, retry?:() => void) {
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

// Both images remain local. The cropped mask is shared between all cards
// using it, including the editor. A background toggle never reruns extraction.
export async function chooseSurfaceImage(outline:boolean, existing?:CardMedia, matte=false) {
  const media=existing ?? await call<CardMedia|null>("pick_card_media",{kind:"mask"})
  if (!media) return
  if (!validContourMedia(media)) throw "media_invalid"
  refreshStudioMedia([media])
  const lease=acquire(media,outline ? (matte ? "matte" : "alpha") : false)
  try { await lease.promise; return media }
  finally { lease.release() }
}

// Check all variants before replacing the draft, even those that are not
// visible at the current battery level. Decode sequentially to bound memory.
export async function validateSurfaceImages(design:Design) {
  const seen=new Set<string>()
  for (const face of [design,...(design.rules??[]).map(rule=>rule.design)]) {
    const {mask,backgroundImage}=face
    const images:[CardMedia|undefined,RenderMode][]=[
      [mask?.media,mask?.removeMatte ? "matte" : "alpha"],[backgroundImage,false],
    ]
    for (const [media,mode] of images) {
      if (!media) continue
      const key=cacheKey(media,mode)
      if (seen.has(key)) continue
      seen.add(key)
      const lease=acquire(media,mode)
      try { await lease.promise }
      finally { lease.release() }
    }
  }
}

// No URL while loading, empty string on error. Watch only the visible
// part of long device lists and release images when the window is hidden.
export function useSurfaceImage(media?:CardMedia, mode:RenderMode=false, host?:RefObject<HTMLElement|null>) {
  const [src,setSrc]=useState<{key:string;url:string}>()
  const id=media?.id, mime=media?.mime
  const key=media && cacheKey(media,mode)
  useEffect(()=>{
    if (!id || !mime || !key) { setSrc(undefined); return }
    const element=host?.current
    let visible=!element
    let lease:ReturnType<typeof acquire>|undefined
    const retry=()=>{
      lease?.release()
      lease=undefined
      watch()
    }
    const watch=()=>{
      if (!visible || document.hidden) {
        lease?.release()
        lease=undefined
        setSrc(undefined)
      } else if (!lease) {
        const pending=lease=acquire({id,mime},mode,retry)
        void pending.promise.then(({url})=>{
          if (lease===pending) setSrc({key,url})
        },()=>{if (lease===pending) setSrc({key,url:""})})
      }
    }
    const observer=element ? new IntersectionObserver(([entry])=>{
      visible=entry.isIntersecting
      watch()
    },{rootMargin:"96px"}) : undefined
    if (element) observer?.observe(element)
    else watch()
    document.addEventListener("visibilitychange",watch)
    return ()=>{
      observer?.disconnect()
      document.removeEventListener("visibilitychange",watch)
      lease?.release()
      lease=undefined
    }
  },[key,id,mime,mode,host])
  return src && src.key===key ? src.url : undefined
}

export function StudioMedia({item,editing}:{item:Layer;editing?:boolean}) {
  const host=useRef<HTMLSpanElement>(null)
  const freeze=useContext(MotionContext)!=="full"
  const media=validMedia(item.kind,item.media) ? item.media : undefined
  const url=useSurfaceImage(media,freeze,host)
  const src=media ? url : ""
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
