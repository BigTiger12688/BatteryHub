import { useEffect, useState } from "react"
import { call } from "./model"
import { fontChoices, type Typeface } from "./StudioFonts"

function catalog(raw: Typeface[]) {
  const faces = new Map(raw.map(face => [face.name.toLowerCase(), face]))
  return { faces, choices: fontChoices(raw.map(face => face.name)) }
}

const basic = catalog([])
let available = basic
let fetching: Promise<typeof basic> | undefined

function loadFonts() {
  // Share a single enumeration across the designers and any visible cards.
  return fetching ??= call<Typeface[]>("installed_fonts").then(raw => {
    available = catalog(raw)
    return available
  }).catch(() => {
    fetching = undefined
    return basic
  })
}

export function useStudioFonts(needed: boolean) {
  const [fonts, setFonts] = useState(available)
  useEffect(() => {
    if (!needed) return
    let active = true
    void loadFonts().then(result => { if (active) setFonts(result) })
    return () => { active = false }
  }, [needed])
  return fonts
}
