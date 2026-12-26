// The Windows renderer uses LOGFONTW (including a trailing NUL). Keep the
// editing limits identical for GDI and WebView2, which both count UTF-16 units.
export const fontLength = 31
export const defaultIconFont = "Segoe UI"
const basics = [defaultIconFont, "Microsoft YaHei UI", "Arial", "Consolas", "Georgia", "Verdana"]
export type Typeface = { name: string; family: string; weight: number; italic: boolean; stretch: number }
const stretches = ["normal", "ultra-condensed", "extra-condensed", "condensed", "semi-condensed",
  "normal", "semi-expanded", "expanded", "extra-expanded", "ultra-expanded"]

export function needsFontInfo(name?: string) {
  return !!name && !basics.includes(name)
}

export function fontName(value: unknown) {
  if (typeof value !== "string" || value.length > fontLength || /[\p{Cc}\p{Cs}"\\,;{}()]/u.test(value)) return
  const name = value.trim()
  if (name && !name.startsWith("@")) return name
}

export function cssFamily(value?: string) {
  const name = fontName(value)
  return name && '"' + name + '"'
}

export function fontStyle(faces: Map<string, Typeface>, name?: string, bold = false) {
  const face = name && faces.get(name.toLowerCase())
  if (!face) return { fontFamily: cssFamily(name), fontWeight: bold ? 600 : 400 }
  return {
    // The native family is metadata, never a CSS font stack or a URL.
    fontFamily: JSON.stringify(face.family),
    fontWeight: bold ? Math.max(600, face.weight) : face.weight,
    fontStretch: stretches[face.stretch] || "normal",
    fontStyle: face.italic ? "italic" : "normal",
  }
}

// Saved designs may travel to a PC without the same fonts. Keep their
// family names intact independently of the local suggestions.
export function fontChoices(installed: unknown) {
  const names = new Set(basics.map(s => s.toLowerCase()))
  const extra: string[] = []
  for (const raw of Array.isArray(installed) ? installed : []) {
    const name = fontName(raw)
    if (!name || names.has(name.toLowerCase())) continue
    names.add(name.toLowerCase())
    extra.push(name)
  }
  return [...basics, ...extra.sort((a,b) => a.localeCompare(b))].map(name => ({ name }))
}
