import { useEffect, useState } from "react"
import { listen } from "@tauri-apps/api/event"
import { BatteryLow, BatteryMedium } from "lucide-react"
import { call } from "./model"
import "./battery-overlay.css"

type Card = {
  opacity: number
  rows: { name: string; value: string; low: boolean }[]
}

export function BatteryOverlay() {
  const [card, setCard] = useState<Card>()
  useEffect(() => {
    let revision = 0
    let closed = false
    async function refresh() {
      const token = ++revision
      const data = await call<Card>("overlay_data")
      if (!closed && revision === token) setCard(data)
    }
    const release = listen("overlay-refresh", refresh)
    void release.then(refresh)
    return () => {
      closed = true
      void release.then(off => off())
    }
  }, [])
  if (!card?.rows.length) return null
  return (
    <div className="overlay-levels" style={{ opacity: card.opacity / 100 }}>
      {card.rows.map(({ name, value, low }, i) => {
        const Icon = low ? BatteryLow : BatteryMedium
        return <div key={i} className={low ? "warning" : undefined}>
          <Icon size={21} aria-hidden /><span>{name}</span><strong>{value}</strong>
        </div>
      })}
    </div>
  )
}
