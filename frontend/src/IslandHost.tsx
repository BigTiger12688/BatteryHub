import { useLayoutEffect, useRef, useState } from "react"
import { listen } from "@tauri-apps/api/event"
import { invoke } from "@tauri-apps/api/core"
import { MotionContext, useAppMotion } from "./useMotion"
import { playParticles } from "./particleTransition"
import "./styles.css"
import { IslandVisual, type IslandFrame } from "./IslandVisual"

type Packet = {ticket:number; frame:IslandFrame|null; exit?:boolean; reposition?:boolean}
const send=(action:string,ticket:number,key?:string)=>invoke("island_input",{action,ticket,key})

export function IslandHost() {
  const [packet, set] = useState<Packet>({ticket:0,frame:null})
  const {ticket,frame}=packet
  const active = useRef(0)
  const mode=useAppMotion(frame?.motion ?? "off")
  useLayoutEffect(()=>{
    let alive=true, cancel:(()=>void)|undefined
    let collapsing:Packet|undefined
    const sub=listen<Packet>("island-frame",({payload:p})=>{
      if(!alive) return
      active.current=p.ticket
      const el=document.querySelector<HTMLElement>(".island-viewport")
      const stage=el?.querySelector<HTMLElement>(".island-glass")?.dataset.stage
      const collapse=!p.reposition && p.frame?.stage==="compact" && (stage==="expanded" || stage==="event")
        && (p.frame.motion==="full" || p.frame.motion==="auto")
      // Coalesce telemetry during the exit. Only the most recent layout
      // can resize the host, and reopening cancels a pending collapse.
      if(collapse && collapsing) { collapsing=p; return }
      collapsing=undefined
      cancel?.()
      cancel=undefined
      if(!el || (!collapse && (p.frame || !p.exit))) {
        set(p)
        if(!el && !p.frame && p.exit) void send("hidden",p.ticket)
        return
      }
      if(collapse) collapsing=p
      const finish=()=>{
        const next=collapsing ?? p
        if(!alive||active.current!==next.ticket) return
        collapsing=undefined
        el.style.opacity="0"
        set(next)
        if(!next.frame) void send("hidden",next.ticket)
      }
      try {
        cancel=playParticles(el,"exit",{duration:.72,variant:"island",onComplete:finish})
      } catch { finish() }
    })
    void sub.then(()=>{ if(alive) return send("ready",0) })
    return ()=>{alive=false;cancel?.();void sub.then(remove=>remove())}
  },[])
  useLayoutEffect(()=>{
    // requestAnimationFrame is paused on hidden windows. Acknowledge at commit,
    // so that the native host can show without a visible placeholder window.
    if(frame && active.current===ticket) {
      document.documentElement.lang=frame.locale
      const el=document.querySelector<HTMLElement>(".island-viewport")
      if(el) el.style.opacity=String(frame.opacity/100)
      void send("painted",ticket)
    }
  },[frame,ticket])
  if(!frame) return null
  return <MotionContext value={mode}>
    <IslandVisual frame={frame} action={(action,key)=>void send(action,ticket,key)} />
  </MotionContext>
}
