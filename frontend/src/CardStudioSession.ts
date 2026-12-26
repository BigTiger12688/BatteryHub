import { useCallback, useLayoutEffect, useRef, useState } from "react"
import { devicePair, readLayouts, type Design, type Layer, type Pair, type Target } from "./CardStudioLayout"
import { sameDesignData } from "./StudioLayers"
import type { Settings } from "./model"

export const targets = ["overview", "tray", "hover"] as const
export type Revision = Design | undefined
export type History = { before: Revision[]; now: Revision; after: Revision[] }
const history = (now?: Design): History => ({ before: [], now, after: [] })
// Drafts may omit default fields or acquire properties in a different order
// from the parser. Compare their values without serializing each drag frame.
function normalized(layer: Layer) {
  return { ...layer, font: layer.font || "", track: layer.track || "", trackOpacity: layer.trackOpacity ?? 16,
    showLabel: layer.showLabel !== false, showIcon: layer.showIcon !== false }
}

export function equal(a: Revision, b: Revision) {
  if (a === b) return true
  if (!a || !b || a.width !== b.width || a.height !== b.height || a.radius !== b.radius || a.background !== b.background ||
    a.gradient !== b.gradient || a.ink !== b.ink || a.items.length !== b.items.length ||
    !sameDesignData(a.mask, b.mask) || !sameDesignData(a.backgroundImage, b.backgroundImage) ||
    !sameDesignData(a.outline, b.outline)) return false
  if (a.rules !== b.rules && (a.rules?.length !== b.rules?.length || a.rules?.some((r, i) => {
    const other = b.rules?.[i]
    return !other || !sameDesignData(r.condition, other.condition) || !equal(r.design, other.design)
  }))) return false
  return a.items.every((l, i) => {
    const r = b.items[i]
    return l === r || sameDesignData(normalized(l), normalized(r))
  })
}
export const histories = (pair?: Pair) => ({
  overview: history(pair?.overview), tray: history(pair?.tray), hover: history(pair?.hover),
})
export type Draft = Record<Target, History>
export const designs = (draft: Draft): Pair => ({ overview: draft.overview.now, tray: draft.tray.now, hover: draft.hover.now })
export const hasEdits = (pair: Pair | undefined, draft: Draft) => targets.some(key => !equal(pair?.[key], draft[key].now))

type Workspace = {
  target: Target
  global: Draft
  drafts: Map<string, Draft>
  device: string
  scope: string | null
  variant: number
  index: number
  scale: boolean
}

// A tab switch, taskbar shortcut or locale change can unmount the editor.
// Keep committed edits in this window only, never a live pointer preview.
// Only the dirty flag needs to render the shell, not every slider tick.
export function useCardSession(serialized: string | undefined, save: (patch: Partial<Settings>) => Promise<void>) {
  const workspace = useRef<Workspace | null>(null)
  const [dirty, mark] = useState(false)
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState("")
  const retain = useCallback((next: Workspace | null) => {
    if (!!workspace.current !== !!next) mark(!!next)
    workspace.current = next
    if (!next) setError("")
  }, [])

  // Applying and immediately navigating away may unmount the editor before
  // the snapshot arrives. Release only the revision that was actually saved.
  useLayoutEffect(() => {
    const pending = workspace.current
    if (!pending) return
    const saved = readLayouts(serialized)
    if (hasEdits(saved, pending.global)) return
    for (const [key, draft] of pending.drafts) {
      if (hasEdits(devicePair(saved, key), draft)) return
    }
    retain(null)
  }, [serialized, retain])

  async function apply(card_layouts: string) {
    if (saving) return
    setSaving(true)
    setError("")
    try {
      await save({ card_layouts })
    } catch (e) {
      setError(String(e))
    } finally {
      setSaving(false)
    }
  }

  return { dirty, saving, error, retain, apply, resume: () => workspace.current }
}
export type CardSession = ReturnType<typeof useCardSession>
