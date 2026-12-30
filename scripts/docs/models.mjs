import fs from "node:fs"

const unique = a => [...new Set(a.filter(Boolean))]
const idPattern = /^[0-9A-F]{4}:[0-9A-F]{4}$/
const hex = n => n.toString(16).toUpperCase().padStart(4, "0")
const key = s => s.normalize("NFKC").toLowerCase().trim().replace(/\s+/g, " ")
const slug = s => key(s).replaceAll("+", " plus ").replace(/[^\x00-\x7f]/gu, c => " u" + c.codePointAt(0).toString(16))
  .replace(/[^a-z0-9]+/g, "-").replace(/^-|-$/g, "")

// Mirror the specific name sources in scripts/library_files.rs. Never join
// vendor-wide product dictionaries to every receiver in the same family.
function namesForFlow(f, pid) {
  const names = [f.name, f.requireName, f.nameIf?.[1]]
  for (const row of f.aliases || []) names.push(row[1])
  for (const rows of [f.models, f.directory?.entries]) for (const row of rows || []) names.push(row[2])
  for (const rows of [f.signature?.names, f.slotTable?.models, f.identityNames])
    for (const row of rows || []) names.push(row[1])
  for (const [n, label] of f.models16 || []) if (f.identify || n === pid) names.push(label)
  for (const [n, label] of f.bus?.models || []) if (n === 0 || n === pid) names.push(label)
  const {transport, audio, names: filters = []} = f.system || {}
  if (audio) {
    const exact = audio.exact || audio.codec === "addressedGatt"
    const labels = Object.keys(audio.modelIds || {})
    if (exact) labels.push(...filters)
    if (audio.codec === "scaled" && !audio.prefixMatch && filters.includes(key(f.name)))
      labels.push(...filters.filter(n => /\d/.test(n) && !n.includes(key(f.name))).map(n => f.name + " " + n))
    for (const label of labels) {
      if (!label.includes(audio.mustContain || "") || audio.excludeNames?.some(n => label.includes(n))) continue
      if (labels.some(n => key(n).endsWith(" " + key(label)) && /^(beyerdynamic|huawei) /i.test(n))) continue
      names.push(label.replace(/^beyerdynamic /i, "beyerdynamic ").replace(/^huawei /i, "HUAWEI ").replace(/^jbl /i, "JBL "))
    }
  } else if (transport === "gatt") names.push(...filters)
  return names
}

// A protocol, a brand or an unqualified USB name is not a model.
// Keep those records in the hardware lookup, including wildcard rules.
function specific(label) {
  if (/^wireless gaming (keyboard|mouse)$/i.test(label)) return false
  if (/^(?:[A-Z]+\d+ wireless mouse|[A-Z]+-[IVX]+|\S+ [A-Z]+\d+ .+ \d+K dongle|\S+ (?!Mouse |Wireless |Pro )\w+ \d+K Receiver)$/i.test(label)) return true
  if (/^2\.4|^Keychron USB$|^(?:.*? )(?:2\.4 ?g(?:hz)?|\dK)(?: nano| wireless| dock)? (mouse|receiver|keyboard|dongle)$|(?:^| \/ )\w+ (?:NK |wireless |nano )?mouse$|^BIGBIG WON Controller$|^GameSir controller$/i.test(label)) return false
  if (/^[0-9]+$|[\da-f]{4}:[\da-f]{4}|\bHID\+\+|^windows |^mouse usb |^ajazz usb |^ATK Serial$|^Phone Link$|^XInput$|^Jabra GNP$|^HID Battery Strength$|^Logitech (?:Gaming )?Device$/i.test(label)) return false
  if (/^(?:8BitDo controller|A4Tech wireless device|MCHOSE 2.4G Wireless|.* gamepad|\S+ (?:2\.4g )?(?:有线|无线)?(?:键盘|鼠标))$/i.test(label)) return false
  if (/^(?:\S+ ){1,2}(?:wireless |sle |nk |nearlink )?(?:device|receiver|dongle|mouse|keyboard|headset)$/i.test(label) &&
      !/\d|\b(?:Pro|Elite|Silent|VAIYA|Gaming)\b/i.test(label)) return false
  return /\d| |^AirPods$|^Xbox$|^DualSense$|^Joy-Con$|[^\x00-\x7F]/i.test(label)
}

function modelLabel(s) {
  if (typeof s !== "string" || s.length > 192 || /[\x00-\x1f]/.test(s)) return ""
  return s.trim().replace(/ · (SONiX|Space Station)$/i, "").replace(/\s+/g, " ")
    .replace(/ \((Wired|Wireless|Receiver|USB cable)\)$/i, "").replace(/, USB cable\)$/i, ")")
    .replace(/\s+\+/g, "+").replace(/\(2nd generation\)/gi, "(2nd gen.)")
}

// Expand unambiguous shorthand only. A slash may also describe a single
// receiver, a polling rate or two names for a product.
const expansions = new Map([
  ["Sony INZONE H9 / H7", ["Sony INZONE H9", "Sony INZONE H7"]],
  ["AULA F87S / WEIKAV NUT75 / NUT87 / VEGA108", ["AULA F87S", "WEIKAV NUT75", "WEIKAV NUT87", "WEIKAV VEGA108"]],
  ["AUSDOM G03 V2 / G06 GT / EWEADN Z7 / S9Ultra V2", ["AUSDOM G03 V2", "AUSDOM G06 GT", "EWEADN Z7", "EWEADN S9Ultra V2"]],
  ["AULA wireless mouse (X9 / V9)", ["AULA X9", "AULA V9"]],
  ["EWEADN A5 / Pro / Ultra", ["EWEADN A5", "EWEADN A5 Pro", "EWEADN A5 Ultra"]],
  ["AULA HERO 68 HE / XS", ["AULA HERO 68 HE", "AULA HERO 68 XS"]],
  ["MCHOSE A5 Pro / Pro Max", ["MCHOSE A5 Pro", "MCHOSE A5 Pro Max"]],
  ["Keychron Receiver / B6 Pro", ["Keychron B6 Pro"]],
  ["SAVAGE SG5/SG6/SG7 Pro", ["SAVAGE SG5", "SAVAGE SG6", "SAVAGE SG7 Pro"]],
])
function labelsFor(name) {
  if (expansions.has(name)) return expansions.get(name)
  if (/^beyerdynamic .*,|^Akko \/ Wobkey|^ATK \/ VXE /i.test(name)) return [] // Service tables or shared brands.
  const parts = name.split(" / ")
  if (parts.length !== 2 || !parts[0].includes(" ") || /[()]/.test(name)) return [name]
  const [left, right] = parts
  if (/^(?:ROG|AJAZZ|Machenike|Kysona|Dark Project|NuPhy|DaiLing|VXE|VARO) /i.test(right)) return parts
  const brand = left.startsWith("Attack Shark ") ? "Attack Shark" : left.split(" ")[0]
  return [left, brand + " " + right]
}

function describe(rule, flows) {
  const {config: c, templates = {}, driver = {}, pair} = rule
  const frames = [...Object.values(templates).flatMap(t => t.frames || []), ...flows.flatMap(f => f.fields || [])]
  const protocols = unique(flows.map(f => f.system?.transport))
  const paths = unique([
    ...flows.flatMap(f => {
      if (f.via) return f.via
      if (f.bluetooth || ["accessory", "bluetooth", "rfcomm", "gatt", "batteryService"].includes(f.system?.transport)) return "Bluetooth"
      if (f.system) return f.system.transport
      if (f.wired === true) return "USB cable"
      if (f.wired === false) return "Wireless adapter"
      return "HID"
    }),
    ...(c.wireless?.routes || []).map(r => r.via),
    ...(pair ? [rule.id?.endsWith(":" + pair.cable) ? "USB cable" : "Wireless adapter"] : []),
  ])
  if (!paths.length) paths.push(driver.wired === true ? "USB cable" : driver.receiver ? "Wireless adapter" : "HID")
  const interfaces = unique([
    ...Object.values(templates).map(t => t.collection),
    ...(c.endpoints || []).map(e => e.collection?.map(hex).join(":")),
    ...flows.flatMap(f => Number.isInteger(f.page) ? (f.usages || []).map(n => hex(f.page) + ":" + hex(n)) : []),
  ]).filter(i => i !== "0000:0000")
  return {
    paths, protocols, interfaces,
    releases: unique(flows.filter(f => Number.isInteger(f.release)).map(f => hex(f.release))),
    ports: unique(flows.filter(f => Number.isInteger(f.interface)).map(f => "IF " + f.interface)),
    labels: unique(frames.map(f => f.label)),
    charging: frames.some(f => f.charging?.length), voltage: frames.some(f => f.voltage != null),
    curve: !!c.calibration, stepped: frames.some(f => f.levels?.length || f.labels?.length || f.scale === 0),
    push: !!c.notification || flows.some(f => f.listen),
  }
}

export function projectRule(rule, aliases = []) {
  const id = rule.id ?? rule.product
  const pid = idPattern.test(id) ? Number.parseInt(id.slice(5), 16) : null
  const c = rule.config
  const candidates = new Map()
  function add(label, flow) {
    for (const name of labelsFor(modelLabel(label))) include(name, flow)
  }
  function include(name, flow) {
    if (!name || !specific(name)) return
    const k = key(name)
    if (!candidates.has(k)) candidates.set(k, {name, flows: new Set()})
    if (flow) candidates.get(k).flows.add(flow)
  }
  if (!id.startsWith("auto:")) {
    add(rule.name)
    for (const f of c.flows || []) for (const n of namesForFlow(f, pid)) add(n, f)
    if (pid !== null) {
      add(c.radio?.names?.[id.slice(5)])
      for (const e of c.endpoints || []) for (const [n, label] of e.names || []) if (n === pid) add(label)
    }
    for (const group of [c.radio?.channels, c.wireless?.routes, c.wireless?.slots?.parts, c.endpoints])
      for (const part of group || []) add(part.name)
  }
  for (const label of aliases) add(label)
  const base = {id, file: rule.file, ruleName: rule.name, kind: c.icon, shared: candidates.size > 1 || id.includes("*") || !!rule.shared}
  if (!candidates.size) return [{...base, ...describe(rule, c.flows || [])}]
  return Array.from(candidates.values(), ({name, flows}) => {
    const selected = flows.size ? [...flows] : c.flows || []
    const kinds = unique(selected.map(f => f.kind))
    const kind = flows.size && kinds.length === 1 && kinds[0] !== "other" ? kinds[0] : c.icon
    const direct = key(name) === key(modelLabel(rule.name)) || flows.size > 0
    return {...base, name, kind, direct, ...describe(rule, selected)}
  })
}

export function catalog() {
  const aliases = new Map()
  for (const line of fs.readFileSync("device-library/legacy-model-names.tsv", "utf8").trim().split(/\r?\n/)) {
    const [id, name] = line.split("\t")
    if (!aliases.has(id)) aliases.set(id, [])
    aliases.get(id).push(name)
  }
  const groups = new Map()
  const dir = "device-library/rules"
  const files = fs.readdirSync(dir).filter(f => f.endsWith(".json")).sort()
  for (const file of files) {
    if (!/^[A-Za-z0-9_-]+\.json$/.test(file)) throw Error("Unexpected rule path " + file)
    const rule = JSON.parse(fs.readFileSync(dir + "/" + file, "utf8"))
    rule.file = file
    for (const row of projectRule(rule, rule.compat?.aliases ?? aliases.get(rule.id ?? rule.product))) {
      const group = row.name ? "model-" + slug(row.name) : "hardware-" + (idPattern.test(row.id) ? row.id[0].toLowerCase() : "system")
      if (!groups.has(group)) groups.set(group, {id:group, name:row.name, rows:[]})
      const page = groups.get(group)
      const index = page.rows.findIndex(item => item.file === row.file)
      if (index === -1) page.rows.push(row)
      else if (row.direct && !page.rows[index].direct) page.rows[index] = row
    }
  }
  // Collapse a short name only when exactly one branded spelling accounts
  // for every rule. Never merge two models merely because they share an ID.
  const longer = new Map()
  for (const page of groups.values()) {
    if (!/^(ASUS|AUSDOM|HyperX|Machenike|Thunderobot|银雕|VGN|Xiaomi) /i.test(page.name)) continue
    const short = groups.get("model-" + slug(page.name.slice(page.name.indexOf(" ") + 1)))
    if (!short || !short.rows.every(r => page.rows.some(b => b.file === r.file))) continue
    longer.set(short, longer.has(short) ? null : page)
  }
  for (const [short, full] of longer) {
    if (!full) continue
    for (const row of short.rows) {
      const i = full.rows.findIndex(r => r.file === row.file)
      if (row.direct && !full.rows[i].direct) full.rows[i] = {...row, name:full.name}
    }
    groups.delete(short.id)
  }
  const pages = Array.from(groups.values()).sort((a,b) => a.id.localeCompare(b.id, "en"))
  const byId = new Map()
  for (const page of pages) {
    page.rows.sort((a,b) => Number(!!b.direct) - Number(!!a.direct))
    if (!page.name) continue
    const words = page.name.split(" ")
    const n = words.length > 2 && spellings.has(key(words[0] + words[1])) ? 2 : 1
    page.aliases = spellings.get(key(words.slice(0,n).join(""))) || []
    const family = spellings.get(key(words[n] || "")) || []
    page.searchNames = unique([
      ...page.aliases.map(a => a + words.slice(n).join(" ")),
      ...family.flatMap(a => ["",words.slice(0,n).join(" "),...page.aliases].map(b => b + a + words.slice(n+1).join(" "))),
    ])
    for (const r of page.rows) if (idPattern.test(r.id)) {
      if (!byId.has(r.id)) byId.set(r.id, [])
      byId.get(r.id).push(page)
    }
  }
  for (const page of pages) {
    if (!page.name) continue
    const sameBrand = other => key(other.name).split(" ")[0] === key(page.name).split(" ")[0]
    page.related = unique(page.rows.flatMap(r => byId.get(r.id) || []))
      .filter(other => other !== page)
      .sort((a,b) => Number(sameBrand(b)) - Number(sameBrand(a)))
      .slice(0, 6).map(({id,name}) => ({id,name}))
  }
  if (!files.length || new Set(pages.flatMap(p => p.rows.map(r => r.file))).size !== files.length) throw Error("Incomplete rule directory")
  return {pages, count:files.length}
}

// Read just the static vocabulary, without importing or evaluating UI code.
const vocabulary = fs.readFileSync("frontend/src/libraryNames.ts", "utf8").split("const spellings")[0]
const spellings = new Map(Array.from(vocabulary.matchAll(/"?([a-z0-9]+)"?: (\["[^\]\n]+\])/g),
  ([, brand, words]) => [brand, JSON.parse(words)]))
