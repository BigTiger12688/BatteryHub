import assert from "node:assert/strict"
import test from "node:test"
import { readFileSync, readdirSync } from "node:fs"
import { projectRule } from "./models.mjs"

test("product IDs scope model tables, without dropping unknown hardware", () => {
  const rule = {id:"1234:000A", name:"Wireless Mouse", config:{icon:"mouse", flows:[
    {models16:[[10,"Test Pro+"],[11,"Different model"]]},
  ]}}
  assert.deepEqual(projectRule(rule).map(r=>r.name), ["Test Pro+"])
  rule.id = "1234:FFFF"
  assert.equal(projectRule(rule)[0].name, undefined)
  const [hint] = projectRule(rule, ["Lookup name"])
  assert.equal(hint.direct, false)
  assert.equal(hint.id, "1234:FFFF")
})

test("one shared interface can have different connection requirements", () => {
  const rows = projectRule({id:"0001:0002",name:"Wireless mouse",config:{icon:"mouse",flows:[
    {name:"First model",wired:true,release:0x101},
    {name:"Second model",wired:false,release:0x102},
  ]}})
  assert.deepEqual(rows.map(r=>r.paths), [["USB cable"],["Wireless adapter"]])
  assert.deepEqual(rows.map(r=>r.releases), [["0101"],["0102"]])
  assert(rows.every(r=>r.shared))
})

const read = path => readFileSync("target/docs-site/" + path,"utf8")
const base = "https://bigtiger12688.github.io/BatteryHub/"
const rules = new Set(readdirSync("device-library/rules").filter(name=>name.endsWith(".json")))
const urls = new Set(Object.keys(JSON.parse(read("page-hashes.json"))))
const listed = new Set(Array.from(read("sitemap.xml").matchAll(/<loc>([^<]+)<\/loc>/g), m=>m[1]))
const isGuide = path => /^(model-|hardware-)[a-z0-9-]+\.html$/.test(path)

for (const lang of ["zh","en"]) test(lang + " guide coverage, discoverability and language pairs", () => {
  assert.deepEqual(urls, listed)
  const prefix = base + lang + "/"
  const hub = read(lang + "/models.html")
  const links = new Set(Array.from(hub.matchAll(/<a href="([^"]+)"/g), m=>m[1]).filter(isGuide))
  const guides = new Set([...urls].filter(u=>u.startsWith(prefix)).map(u=>u.slice(prefix.length)).filter(isGuide))
  assert.deepEqual(links,guides)
  const titles = new Set(), descriptions = new Set(), reached = new Set()
  for (const page of ["models.html", ...guides]) {
    const html = read(lang + "/" + page)
    const title = html.match(/<title>(.+?)<\/title>/)?.[1]
    const desc = html.match(/<meta name="description" content="([^"]+)"/)?.[1]
    assert(title && !titles.has(title) && desc && !descriptions.has(desc), page)
    titles.add(title)
    descriptions.add(desc)
    assert.equal(html.match(/<h1>/g)?.length,1,page)
    for (const alt of ["zh","en"]) {
      const url = base + alt + "/" + page
      assert(urls.has(url) && html.includes('hreflang="' + alt + '" href="' + url + '"'), url)
    }
    const data = Array.from(html.matchAll(/<script type="application\/ld\+json">(.+?)<\/script>/g), m=>JSON.parse(m[1]))
    assert(data.some(item=>item.url===prefix+page), page)
    for (const [,href] of html.matchAll(/<a href="([^"]+\.html)"/g)) {
      const url = new URL(href,prefix).href
      if (url.startsWith(base)) assert(urls.has(url),page + " links to " + url)
    }
    for (const [,file] of html.matchAll(/\/blob\/main\/device-library\/rules\/([^"]+\.json)"/g)) reached.add(file)
  }
  assert.deepEqual(reached,rules)
})
