import { playParticles } from "./particleTransition"

const surfaces = [
  ".modal__dialog", ".alert-dialog__dialog", ".bh-context", ".popover",
  ".select__popover", ".dropdown__popover", ".combo-box__popover", ".tooltip", ".toast",
  "[role=listbox]", "[role=menu]",
].join(",")
const kindOf = (surface: HTMLElement) => surface.dataset.slot ?? surface.role ?? "menu"
const exitDuration = (surface: HTMLElement) => surface.matches(".tooltip") ? .16 : .27

export function installPortalEffects() {
  const live = new Map<HTMLElement, { watch: MutationObserver; stop: () => void }>()
  const tails = new Map<string, () => void>()
  const regions = new Map<HTMLElement, MutationObserver>()

  function open(surface: HTMLElement) {
    if (!surface.isConnected || live.has(surface)) return
    tails.get(kindOf(surface))?.()
    const state = surface.matches(".modal__dialog,.alert-dialog__dialog") ? surface.parentElement ?? surface : surface
    const entry = { watch: new MutationObserver(update), stop: () => {} }
    live.set(surface, entry)
    function update(records: MutationRecord[]) {
      if (!surface.isConnected) return
      if (records.some(record => record.type === "childList")) changed(records)
      if (records.length && !records.some(record => record.attributeName === "data-exiting")) return
      const closing = state.dataset.exiting === "true"
      entry.stop = playParticles(surface, closing ? "exit" : "enter", {
        duration: closing ? exitDuration(surface) : surface.matches(".tooltip") ? .2 : .31, rememberPortal: true,
        onComplete: () => { entry.stop = () => {} },
      })
    }
    entry.watch.observe(state, { attributes: true, attributeFilter: ["data-exiting"] })
    // Context menus for text fields are portalled directly into this dialog.
    if (state !== surface) entry.watch.observe(surface, { childList: true })
    update([])
  }

  function watchToasts(region: HTMLElement) {
    if (regions.has(region)) return
    const watch = new MutationObserver(changed)
    watch.observe(region, { childList: true, subtree: true })
    regions.set(region, watch)
    region.querySelectorAll<HTMLElement>(".toast").forEach(open)
  }
  function visit(node: HTMLElement) {
    if (!node.isConnected || node.hasAttribute("data-particles")) return
    if (node.matches(".toast-region")) return watchToasts(node)
    const surface = node.matches(surfaces) ? node : node.querySelector<HTMLElement>(surfaces)
    if (surface) open(surface)
  }
  function changed(records: MutationRecord[]) {
    for (const [region, watch] of regions) if (!region.isConnected) {
      watch.disconnect()
      regions.delete(region)
    }
    for (const [surface, entry] of live) {
      if (surface.isConnected) continue
      entry.watch.disconnect()
      live.delete(surface)
      const kind = kindOf(surface)
      tails.get(kind)?.()
      // Continue at the last painted frame even if React unmounted the
      // dialog immediately. No hidden control, ID or copied value survives.
      const release = () => tails.delete(kind)
      let stop = () => {}
      tails.set(kind, () => { stop(); release() })
      stop = playParticles(surface, "exit", {
        duration: exitDuration(surface), rememberPortal: true, onComplete: release,
      })
    }
    for (const record of records) for (const node of record.addedNodes) {
      if (node instanceof HTMLElement) visit(node)
    }
  }
  // Keep the device list and high-volume packet stream outside the observer.
  const observer = new MutationObserver(changed)
  observer.observe(document.body, { childList: true })
  document.querySelectorAll<HTMLElement>(".toast-region").forEach(watchToasts)
  return () => {
    observer.disconnect()
    for (const watch of regions.values()) watch.disconnect()
    regions.clear()
    for (const { watch, stop } of live.values()) {
      watch.disconnect()
      stop()
    }
    live.clear()
    for (const stop of tails.values()) stop()
  }
}
