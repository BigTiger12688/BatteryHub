import assert from "node:assert/strict"
import { readFileSync } from "node:fs"
import { join } from "node:path"
import { tutorials } from "./seo.mjs"

// Check rendered HTML so links can be followed without running language.js.
export function checkTutorials(output, base, fingerprints) {
  const read = file => readFileSync(join(output, file), "utf8")
  const sitemap = read("sitemap.xml")
  const titles = new Set()
  const descriptions = new Set()
  const links = (html, url) => Array.from(html.split("<main>")[1].split("<footer>")[0]
    .matchAll(/<a href="([^"]+)"/g), m => new URL(m[1], url).href)
  for (const lang of ["zh", "en"]) {
    const hub = lang + "/guides.html"
    const home = lang === "zh" ? "zh/index.html" : "index.html"
    assert(links(read(home), base + home).includes(base + hub), home + " needs a tutorial link")
    const entries = links(read(hub), base + hub)
    for (const id of ["guides", ...Object.keys(tutorials)]) {
      const file = lang + "/" + id + ".html"
      const url = base + file
      const html = read(file)
      if (file !== hub) assert(entries.includes(url), "Missing tutorial link to " + file)
      assert(fingerprints[url] && sitemap.includes("<loc>" + url + "</loc>"), file)
      assert.equal(html.match(/<h1\b/g)?.length, 1, file)
      for (const alt of ["en", "zh"]) {
        assert(html.includes(`hreflang="${alt}" href="${base}${alt}/${id}.html"`), file)
      }
      const title = html.match(/<title>(.+?)<\/title>/)?.[1]
      const summary = html.match(/<meta name="description" content="([^"]+)"/)?.[1]
      assert(title && !titles.has(title) && summary && !descriptions.has(summary), file)
      titles.add(title)
      descriptions.add(summary)
      const data = Array.from(html.matchAll(/<script type="application\/ld\+json">(.+?)<\/script>/g), m => JSON.parse(m[1]))
      const items = data.find(item => item["@type"] === "BreadcrumbList")?.itemListElement
      const expected = [base + (lang === "zh" ? "zh/" : ""), base + hub]
      if (file !== hub) expected.push(url)
      assert.deepEqual(items?.map(item => item.item), expected, file)
      assert(html.includes('aria-current="page">' + items.at(-1).name + '</span>'), file)
    }
  }
}
