import { createContext, useContext, useLayoutEffect, useRef } from "react"

type Guard = (to: string, proceed: () => void) => void

// A tray/menu command can replace the current page even while a modal owns
// focus. Ask the innermost editor first, then its parent. A cancelled step
// drops this request without changing the page, selection or USB target.
export class NativeNavigation {
  private readonly editors = new Set<Guard>()

  register(editor: Guard) {
    this.editors.add(editor)
    return () => { this.editors.delete(editor) }
  }

  request(to: string, route: (to: string) => void) {
    const steps = [...this.editors]
    const proceed = () => {
      const editor = steps.pop()
      if (editor) editor(to, proceed)
      else route(to)
    }
    proceed()
  }
}

export const NavigationContext = createContext<NativeNavigation | null>(null)

export function useNavigationGuard(check: Guard) {
  const navigation = useContext(NavigationContext)
  const latest = useRef(check)
  useLayoutEffect(() => { latest.current = check })
  // Keep stack order stable when a new reading re-renders the outer dialog.
  useLayoutEffect(() => navigation?.register((to, next) => latest.current(to, next)), [navigation])
}
