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
  vendorScope?: VendorScope
}

function productId(input: string) {
  const text = input.toUpperCase()
  const pair = /^(?:0X)?([\dA-F]{4})[\s:\-]*(?:0X)?([\dA-F]{4})$/.exec(text)
    ?? /(?:^|[\\/#\s])VID[_:\s]*(?:0X)?([\dA-F]{4})[&\s,]+PID[_:\s]*(?:0X)?([\dA-F]{4})(?=$|[&#\\\s])/.exec(text)
  return pair && pair[1] + ":" + pair[2]
}

export function librarySearch(query: string) {
  const term = query.normalize("NFKC").trim().toLowerCase()
  const product = productId(term)
  const matches = (...fields: (string | undefined)[]) =>
    !term || fields.some((field) => field?.toLowerCase().includes(term))
  const serial = (model: string) => product
    ? model.split(" ", 1)[0].toUpperCase() === product
    : matches(model, model.replace(":", ""))
  function personal(name: string, id: string) {
    return product ? id === product : matches(name, id, id.replace(":", ""))
  }
  function direct(rule: Entry, known?: string) {
    if (product) return rule.product === product || !!rule.serialModels?.some(serial)
    return matches(known, rule.id, rule.name, rule.baseName, rule.product,
      rule.product.replace(":", ""), rule.engine, rule.release,
      rule.issue ? "#" + rule.issue : undefined, rule.vendorScope?.vid)
      || !!rule.serialModels?.some(serial)
  }
  function related(rule: Entry) {
    const scope = rule.vendorScope
    return !!product && !!scope && product.startsWith(scope.vid + ":")
      && !product.endsWith(":0000") && !product.endsWith(":FFFF")
      && !scope.except?.includes(product)
  }
  return { term, product, personal, direct, serial, related }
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
