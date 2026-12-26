import type { Device } from "./model"

// These labels identify editor targets only. Device aliases, live artwork,
// and saved design keys must stay unchanged. Number duplicates by stable key
// so a battery update or a list reorder never swaps #1 and #2.
export function designNames(devices: Pick<Device, "title" | "key" | "via">[]) {
  const labels = new Map(devices.map(d => [d.key, d.title]))
  const groups = new Map<string, typeof devices>()
  for (const d of devices) {
    const title = d.title.trim().normalize("NFKC").toLowerCase()
    const group = groups.get(title)
    if (group) group.push(d)
    else groups.set(title, [d])
  }
  for (const group of groups.values()) {
    if (group.length < 2) continue
    const showConnection = new Set(group.map(d => d.via)).size > 1
    group.sort((a,b) => a.key < b.key ? -1 : a.key === b.key ? 0 : 1)
    group.forEach((d, i) => {
      const connection = showConnection && d.via ? " · " + d.via : ""
      labels.set(d.key, "#" + (i+1) + connection + " · " + d.title)
    })
  }
  return labels
}
