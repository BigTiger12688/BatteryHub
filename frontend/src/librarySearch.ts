import { modelText, normalizeName } from "./libraryNames.ts"

// Keep text search and hardware lookup separate. A product in a rule's
// display name does not make that rule a binding for that product.
export type VendorScope = {
  vid: string
  except?: string[]
  layout?: {
    interface?: number
    page?: number
    usage?: number
    sizes?: [number, number, number][]
  }
}

type Entry = {
  id: string
  product: string
  name: string
  baseName?: string
  engine: string
  release?: string
  issue?: number
  serialModels?: string[]
  hardwareModels?: string[]
  searchNames?: string[]
  vendorScope?: VendorScope
}

function productId(input: string) {
  const text = input.toUpperCase()
  const pair = /^(?:0X)?([\dA-F]{4})[\s:\-]*(?:0X)?([\dA-F]{4})$/.exec(text)
    ?? /^(?:[^\s]*[\\/#])?VID[_:\s]*(?:0X)?([\dA-F]{4})[&\s,]+PID[_:\s]*(?:0X)?([\dA-F]{4})(?:[&#\\][^\s]*)?$/.exec(text)
  return pair && pair[1] + ":" + pair[2]
}

// Keep the label and ID for each product together, even when the
// provider can read several unrelated devices.
function productEntry(model: string) {
  const id = model.split(" ", 1)[0].toLowerCase()
  return { model, id, name: modelText(model.slice(id.length)), fields: id + " " + id.replace(":", "") }
}

function indexEntry(rule: Entry) {
  return {
    fields: [rule.id, rule.product, rule.product.replace(":", ""), rule.engine, rule.release,
      rule.issue ? "#" + rule.issue : undefined, rule.vendorScope?.vid].filter(Boolean).join(" ").toLowerCase(),
    primary: [rule.name, rule.baseName === rule.name ? undefined : rule.baseName].map(s => s && modelText(s)),
    models: rule.searchNames?.map(modelText),
    products: (rule.hardwareModels || rule.serialModels)
      ? [...new Set([...(rule.serialModels ?? []), ...(rule.hardwareModels ?? [])])].map(productEntry)
      : undefined,
  }
}

// Rows are replaced on refresh. Reuse normalized strings between keystrokes
// without keeping previous device libraries alive.
const indexes = new WeakMap<Entry, ReturnType<typeof indexEntry>>()
function index(rule: Entry) {
  let value = indexes.get(rule)
  if (!value) {
    value = indexEntry(rule)
    indexes.set(rule, value)
  }
  return value
}

export function librarySearch(query: string) {
  const term = query.normalize("NFKC").trim().toLowerCase()
  const product = productId(term)
  const text = term.replace(/\bvid[_:\s]*(?:0x)?([\da-f]{4})[&\s,]+pid[_:\s]*(?:0x)?([\da-f]{4})\b/g, "$1:$2")
    .replace(/\b(?:0x)?([\da-f]{4})\s*[:-]\s*(?:0x)?([\da-f]{4})\b/g, "$1:$2")
  const words = normalizeName(text).split(/\s+/).filter(Boolean)
    .map(w => w.replace(/^([\da-f]{4})([\da-f]{4})$/, "$1:$2"))
  const pairs = words.filter(w => /^[\da-f]{4}:[\da-f]{4}$/.test(w))
  // Don't let a digit in the receiver ID complete a model like "Arctis 7".
  // Still allow partial ID lookups on their own and explicit IDs with names.
  const filters = new Set(words.filter(w => words.length === 1
    || /^(?:[\da-f]{4}(?::[\da-f]{4})?|#\d+)$/.test(w)))
  const matches = (name: string, fields = ""): boolean => {
    if (!words.length) return false
    if (name.includes("\n")) {
      if (term.includes("/") && modelText(term) === name) return true
      return name.split("\n").some(part => matches(part, fields))
    }
    return words.every(w => name.includes(w) || (filters.has(w) && fields.includes(w)))
  }
  const terms = words.filter(w => !pairs.includes(w) && !w.startsWith("#"))
  const compact = terms.join("")
  const numeric = terms.filter(w => /\d$/.test(w))
  // Keep prefix matching while typing, but show VT1 ahead of VT10 and
  // VT11. Score complete names, never a brand from one alias and a model
  // from another. Exact ID searches keep their original ordering.
  function score(name: string): number {
    if (name.includes("\n")) return Math.min(...name.split("\n").map(score))
    if (name.split(" ").includes(compact)) return 0
    if (!terms.every(w => name.includes(w))) return 4
    if (numeric.some(w => {
      for (let i = name.indexOf(w); i >= 0; i = name.indexOf(w, i + 1)) {
        if (!/\d/.test(name.charAt(i + w.length))) return false
      }
      return true
    })) return 3
    return name.includes(compact) ? 1 : 2
  }
  const scores = new WeakMap<Entry, number>()
  function rank(rule: Entry, known?: string) {
    if (!compact || product) return 0
    // A connected name can change independently of the catalog entry.
    let best = scores.get(rule)
    if (best === undefined) {
      const { primary, models } = index(rule)
      best = 4
      for (const name of primary) if (name) best = Math.min(best, score(name))
      for (const name of models ?? []) best = Math.min(best, score(name))
      for (const item of index(rule).products ?? []) best = Math.min(best, score(item.name))
      scores.set(rule, best)
    }
    return known ? Math.min(best, score(modelText(known))) : best
  }
  function matchesProduct({ id, name, fields }: ReturnType<typeof productEntry>) {
    if (product) return id.toUpperCase() === product
    return pairs.every(p => p === id) && matches(name, fields)
  }
  function serial(model: string) { return matchesProduct(productEntry(model)) }
  function matchingModels(rule: Entry) {
    return index(rule).products?.filter(matchesProduct).map(p => p.model)
  }
  function personal(name: string, id: string, origin?: Entry) {
    if (!term) return true
    if (product) return id === product
    return (pairs.every(p => p === id.toLowerCase())
      && matches(modelText(name), (id + " " + id.replace(":", "")).toLowerCase()))
      || (!!origin && origin.product === id && direct(origin))
  }
  function direct(rule: Entry, known?: string) {
    if (!term) return true
    if (product && rule.product === product) return true
    if ((rule.hardwareModels || rule.serialModels) && index(rule).products?.some(matchesProduct)) return true
    if (product) return false
    if (!words.length || !pairs.every(p => p === rule.product.toLowerCase())) return false
    const { primary, fields, models } = index(rule)
    return primary.some(s => !!s && matches(s, fields))
      || (!!known && matches(modelText(known), fields))
      || !!models?.some(s => matches(s, fields))
  }
  function labels(rule: Entry, displayed: string) {
    const { fields, models, primary } = index(rule)
    const title = modelText(displayed)
    const show = (name: string) => !title.includes(name) && (!term || !!product || matches(name, fields))
    const labels = rule.searchNames?.filter((_, i) => show(models![i])) ?? []
    // When an alias or a connected device replaces the title, keep the
    // matching catalog name visible so the search result makes sense.
    if (term && !product) {
      for (const [i, label] of [rule.name, rule.baseName].entries()) {
        const name = primary[i]
        if (label && name && show(name) && !labels.includes(label)) labels.push(label)
      }
    }
    return compact && !product ? labels.sort((a, b) => score(modelText(a)) - score(modelText(b))) : labels
  }
  function related(rule: Entry) {
    const scope = rule.vendorScope
    return !!product && !!scope && product.startsWith(scope.vid + ":")
      && !product.endsWith(":0000") && !product.endsWith(":FFFF")
      && !scope.except?.includes(product)
  }
  return { term, product, personal, direct, serial, matchingModels, related, labels, rank }
}

export function layoutHint(scope?: VendorScope) {
  const layout = scope?.layout
  if (!layout) return ""
  const hex = (value: number) => value.toString(16).toUpperCase().padStart(4, "0")
  const parts: string[] = []
  if (layout.interface != null) parts.push("IF " + layout.interface)
  if (layout.page != null && layout.usage != null) parts.push(hex(layout.page) + ":" + hex(layout.usage))
  for (const [index, low, high] of layout.sizes ?? []) {
    const label = ["Input", "Output", "Feature"][index]
    if (label) parts.push(label + " " + (low === high ? low : low + "–" + high) + " B")
  }
  return parts.join(" · ")
}
