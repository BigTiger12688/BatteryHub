import { Button, Card, Chip } from "@heroui/react"
import { motion, MotionConfig } from "motion/react"
import { Battery, BatteryCharging, ChevronDown, ChevronLeft, ChevronRight, ChevronUp, Gamepad2,
  Headphones, Keyboard, Laptop, LayoutGrid, Mic, Mouse, Settings2, Smartphone, Speaker, Tablet, Zap } from "lucide-react"
import { useContext, useLayoutEffect, useRef, useState, type CSSProperties } from "react"
import { MotionContext } from "./useMotion"
import type { DeviceSymbol } from "./deviceSymbols"
import type { MotionPreference } from "./motionPolicy"
import { playParticles } from "./particleTransition"
import "./islandVisual.css"

export type IslandStage = "compact" | "event" | "expanded"
type Reading = {
  key:string; name:string; icon:DeviceSymbol; live:boolean; charging:boolean
  value:string; gauge:number | null; subtitle:string; severity:"Normal" | "Low" | "Critical" | "Emergency"
}
export interface IslandFrame {
  stage:IslandStage; edge:"top"|"bottom"|"left"|"right"; notch:boolean; tab:boolean
  width:number; height:number; opacity:number; light:boolean; locale:string; motion: MotionPreference
  accent:number[]; paper:number[]; ink:number[]; total:number; page:number; pages:number
  rows:Reading[]; hero:Reading | null; empty:string; welcome:string
  labels:Record<"overview"|"settings"|"collapse"|"expand"|"next"|"previous", string>
}
export type IslandAction = (name:string, key?:string) => void
const icons = { mouse:Mouse, keyboard:Keyboard, headset:Headphones, gamepad:Gamepad2, microphone:Mic,
  speaker:Speaker, phone:Smartphone, laptop:Laptop, tablet:Tablet, battery:Battery }
const Press = motion.create(Button)
const Shell = motion.create(Card)
const spring = {type:"spring", stiffness:345, damping:26, mass:.66} as const
const rgb = (color:number[]) => "rgb("+color.join(" ")+")"
const describe = (r:Reading) => [r.name,r.value,r.subtitle].filter(Boolean).join(" · ")

// One edge-relative silhouette, mirrored around the physical screen edge.
// Leave the full button hit area available at the two curved shoulders.
const notchTransform = {
  top: undefined, bottom: "translate(0 100) scale(1 -1)",
  left: "matrix(0 1 1 0 0 0)", right: "matrix(0 1 -1 0 100 0)",
}
function EdgeNotch({edge}:{edge:IslandFrame["edge"]}) {
  // Bleed only the screen-facing edge past the viewBox so that fractional
  // scaling (e.g. 6 CSS px at 125%) cannot leave a seam against the desktop.
  return <svg className="island-notch" viewBox="0 0 100 100" preserveAspectRatio="none" aria-hidden>
    <path fill="currentColor" transform={notchTransform[edge]}
      d="M0 -10H100V0 C91 0 92 100 80 100 H20 C8 100 9 0 0 0Z"/>
  </svg>
}

function Orb({ row }: {row:Reading | null}) {
  const full = useContext(MotionContext) === "full"
  const Icon = row ? icons[row.icon] ?? Battery : BatteryCharging
  const level = row?.gauge
  return <motion.span className="orb" aria-hidden initial={full ? {scale:.58, rotate:-22}:false}
    animate={{scale:1,rotate:0}} transition={spring}>
    {level != null && <svg viewBox="0 0 40 40" className="orbit" fill="none" stroke="currentColor" strokeWidth="2.7">
      <circle cx="20" cy="20" r="18" opacity=".18"/>
      <motion.circle cx="20" cy="20" r="18" transform="rotate(-90 20 20)" strokeLinecap="round"
        initial={full ? {pathLength:0}:false} animate={{pathLength:level/100}} opacity={level ? 1 : 0}
        transition={{duration:full ? .56 : 0,ease:[.17,.72,.2,1]}}/>
    </svg>}
    {/* Laptop's outline spans y=5…20. Centre its path in the ring, not the artboard. */}
    <Icon className="island-glyph" strokeWidth={1.8} viewBox={row?.icon==="laptop" ? "0 .5 24 24" : "0 0 24 24"}/>
    {row?.charging && <motion.i initial={full?{y:4}:false} animate={{y:0}}><Zap fill="currentColor"/></motion.i>}
  </motion.span>
}

function Value({row}:{row:Reading}) {
  const full=useContext(MotionContext)==="full"
  const percentage = /^\d+%$/.test(row.value)
  return <motion.span className="island-value" key={row.value} initial={full?{opacity:.1,y:6}:false}
    animate={{opacity:1,y:0}} transition={spring} data-text={!percentage}>
    {percentage ? <>{row.value.slice(0,-1)}<small>%</small></> : row.value || "–"}
  </motion.span>
}

export function IslandVisual({frame:f,action,preview=false}:{frame:IslandFrame;action?:IslandAction;preview?:boolean}) {
  const mode = useContext(MotionContext)
  const full = mode === "full"
  const [selected,select] = useState("")
  const root = useRef<HTMLDivElement>(null)
  const stage=f.stage, open=stage==="expanded", compact=stage==="compact", tab=compact&&f.tab
  const vertical=f.edge==="left" || f.edge==="right"
  const row = tab || f.welcome ? null : f.hero
  const focus=f.rows.find(r=>r.key===selected)
  const change = [stage,f.page,tab,stage==="event" ? f.welcome || row?.key + ":" + row?.subtitle : ""].join("/")
  // Replacing the slots (a notification, display change or pagination)
  // may unmount the hovered button without a pointerleave event.
  useLayoutEffect(()=>{ select("") },[change,f.edge,f.notch])
  const base = open ? (f.total>=5 ? 356:330) : compact ? (vertical?54:f.notch?142:122) : 286
  const style = {
    "--unit": "calc(100cqw / "+base+")","--paper":rgb(f.paper),"--ink":rgb(f.ink),"--signal":rgb(f.accent),
    opacity: f.opacity/100,
    ...(preview && {width:f.width,aspectRatio:f.width+" / "+f.height}),
  } as CSSProperties
  const labels=f.labels
  const feedback = full && !preview ? {whileTap:{scale:.91},whileHover:{y:-1},transition:spring} : {}
  const Collapse = f.edge==="bottom"?ChevronDown:f.edge==="left"?ChevronLeft:f.edge==="right"?ChevronRight:ChevronUp
  useLayoutEffect(()=>{
    const el=root.current
    if (!el) return
    // A hidden WebView commits before Windows can place it. Keep that first
    // frame clear until visibilitychange lets useAppMotion resolve the mode.
    if (!preview && document.hidden) {
      el.toggleAttribute("data-fitting",true)
      const reveal=()=>el.removeAttribute("data-fitting")
      document.addEventListener("visibilitychange", reveal, {once:true})
      return ()=>{document.removeEventListener("visibilitychange",reveal); reveal()}
    }
    if (!full) return
    let cancelled=false, started=false, stop:(()=>void)|undefined
    let observer:ResizeObserver|undefined, deadline:number|undefined
    const clear=()=>{
      observer?.disconnect()
      window.clearTimeout(deadline)
      el.removeAttribute("data-fitting")
    }
    const start=()=>{
      if (cancelled || started) return
      started=true
      clear()
      stop=playParticles(el,"enter",{variant:"island",duration:tab ? .27 : .58})
    }
    const ready=()=>{
      const r=el.getBoundingClientRect()
      return Math.abs(r.width*devicePixelRatio-f.width)<=1.5 && Math.abs(r.height*devicePixelRatio-f.height)<=1.5
    }
    // The DOM commit is acknowledged before SetWindowPos. Sampling now
    // would build the entire panel's mask from the old six-pixel handle.
    if (preview || ready()) queueMicrotask(start)
    else {
      el.toggleAttribute("data-fitting",true)
      observer=new ResizeObserver(()=>{ if(ready()) start() })
      observer.observe(el)
      deadline=window.setTimeout(start,180)
    }
    return ()=>{cancelled=true; clear(); stop?.()}
  },[full,change,tab,preview,f.width,f.height])
  const control=(name:keyof typeof labels,Icon:typeof Mouse,disabled=false)=>
    <Press isIconOnly variant="ghost" className="island-control" aria-label={labels[name]} isDisabled={disabled}
      {...feedback} onPress={()=>action?.(name==="collapse" ? "toggle":name)}><Icon aria-hidden/></Press>
  return <div className="island-viewport" ref={root} style={style} lang={f.locale} inert={preview}
    onPointerEnter={()=>action?.("enter")} onPointerLeave={()=>{select(""); action?.("leave")}}
    onWheel={e=>{if(open&&f.pages>1&&e.deltaY)action?.(e.deltaY>0?"down":"up")}}>
    <MotionConfig reducedMotion={full?"never":"always"} skipAnimations={!full}>
      <Shell key={change} className="island-glass" data-stage={stage} data-edge={f.edge} data-tab={tab}
        data-vertical={vertical} data-notch={tab || f.notch} data-light={f.light}
        initial={full&&!tab?{scaleX:vertical ? .93 : .96,scaleY:vertical ? .96 : .93,opacity:.9}:false}
        animate={{scaleX:1,scaleY:1,opacity:1}} transition={spring}>
        {full && !tab && <motion.span className="island-flare" aria-hidden initial={{x:"-110%"}} animate={{x:"230%"}}
          transition={{duration:.86,ease:[.22,.56,.32,1]}}/>}
        {!open ?
          <Press className="island-face" variant="ghost" data-severity={row?.severity} data-live={row?.live}
            aria-label={tab?labels.expand:(row?describe(row):f.welcome||f.empty)+" · "+labels.expand}
            whileTap={full?{scale:.955}:undefined}
            whileHover={full ? tab ? (vertical?{scaleY:.94}:{scaleX:.94}) : {opacity:[.78,1]} : undefined}
            onPress={()=>action?.("toggle")}>
            {tab && <EdgeNotch edge={f.edge}/>}
            {!tab && <>
              <Orb row={row} key={row?.key}/>
              {(!compact || !row) && <motion.span className="island-copy" initial={full?{x:-12,opacity:.1}:false}
                animate={{x:0,opacity:1}} transition={spring}>
                <strong dir="auto">{f.welcome || row?.name || f.empty}</strong>
                {row && <span dir="auto">{row.subtitle}</span>}
              </motion.span>}
              {row && (row.value || compact) && <Value row={row}/>}
              {compact && row && !vertical && <span aria-hidden className="island-meter">
                {[5,11,7].map((height,index)=><motion.i key={height} initial={false}
                  animate={{scaleY:full?[.5,1.28,.72,1]:1}} style={{height:"calc(var(--unit) * "+height+")"}}
                  transition={{duration:.62,delay:index*.07}}/>)}
              </span>}
            </>}
          </Press> :
          <>
            <div className="island-toolbar">
              {control("overview",LayoutGrid)}
              <motion.strong dir="auto" key={focus?.key} initial={full?{opacity:.4,y:3}:false}
                animate={{opacity:1,y:0}}>{focus?.name || "BatteryHub"}</motion.strong>
              {f.pages>1 && control("previous",ChevronLeft,!f.page)}
              <Chip className="island-count" size="sm">{f.pages>1?(f.page+1)+" / "+f.pages:f.total}</Chip>
              {f.pages>1 && control("next",ChevronRight,f.page===f.pages-1)}
              {control("settings",Settings2)}
              {control("collapse",Collapse)}
            </div>
            <div className="island-slots" data-single={f.total<2} onPointerLeave={()=>select("")}>
              {!f.rows.length && <span className="island-empty">{f.empty}</span>}
              {f.rows.map((r,i)=><Press className="island-slot" key={r.key} variant="ghost" {...feedback}
                initial={full?{opacity:.05,y:15}:false} animate={{opacity:1,y:0}} transition={{...spring,delay:full?i*.035:0}}
                data-live={r.live} data-severity={r.severity} aria-label={describe(r)}
                onHoverStart={()=>select(r.key)} onFocus={()=>select(r.key)} onPress={()=>action?.("device",r.key)}>
                <Orb row={r}/>
                <span className="island-copy">
                  <strong dir="auto">{r.name}</strong>
                  {f.total<2 && <span dir="auto">{r.subtitle}</span>}
                </span>
                <Value row={r}/>
              </Press>)}
            </div>
            {f.total>1 && <motion.div className="island-foot" key={focus?.key}
              initial={full?{opacity:.3}:false} animate={{opacity:1}}>
              {focus ? focus.subtitle : <span className="island-handle"/>}
            </motion.div>}
          </>}
      </Shell>
    </MotionConfig>
  </div>
}
