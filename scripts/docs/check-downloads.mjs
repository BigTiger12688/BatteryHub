import assert from "node:assert/strict"
import { downloads } from "./download.js"

// Check both ends of the links, including the static fallback for each package.
// This runs as part of the site build without making any network requests.
export function checkDownloads(docs, base, repo) {
  const pages = Array.from(docs.values()).filter(page => page.id === "download")
  assert.deepEqual(pages.map(page => page.lang).sort(), ["en", "zh"])
  for (const page of pages) {
    const home = docs.get(page.lang === "zh" ? "README.zh-CN.md" : "README.md")
    const url = base + page.url
    for (const doc of [home, page]) {
      const badge = doc.html.match(/<ms-store-badge\b[^>]*>/g) || []
      assert.equal(badge.length, 1, doc.source + " needs one Store badge")
      const locale = page.lang === "zh" ? "zh-cn" : "en-us"
      assert(badge[0].includes('productid="9nznk4hhv1z3"') && badge[0].includes('language="' + locale + '"'))
      assert.equal(doc.html.split('src="https://get.microsoft.com/badge/ms-store-badge.bundled.js"').length, 2)
      assert(doc.html.includes('href="https://apps.microsoft.com/detail/9nznk4hhv1z3?hl='))
    }
    assert(home.html.includes("<picture>"), home.source + " missing static GitHub Store badge")
    assert(home.html.split("<h2")[0].includes('href="' + url + '"'), home.source + " missing download button")
    for (const id of ["installer", "portable"]) {
      assert(home.html.includes('href="' + url + '#' + id + '"'), home.source + " missing " + id + " link")
      const anchor = 'id="' + id + '"'
      assert.equal(page.html.split(anchor).length, 2, page.source + " missing or duplicate " + anchor)
      const section = page.html.split('<section ' + anchor + '>')[1]?.split("</section>")[0]
      assert(section, page.source + " missing section " + id)
      assert(section.includes('href="' + repo + '/releases/latest"') && section.includes("data-download="),
        page.source + " missing GitHub fallback for " + id)
    }
  }

  // Synthetic fixtures intentionally use an unrelated tag so that no current
  // application version or release URL needs to be stored in site content.
  const version = [37, 8, 42].join(".")
  const tag = "V" + version
  const asset = suffix => {
    const name = "BatteryHub-" + version + "-windows-x64" + suffix
    return { name, browser_download_url: repo + "/releases/download/" + tag + "/" + name, size: 512, state: "uploaded" }
  }
  const exe = asset("-Setup.exe")
  const zip = asset(".zip")
  const release = { tag_name: tag, draft: false, prerelease: false, assets: [zip, exe, asset(".zip.sha256")] }
  assert.deepEqual(downloads(release), { installer: exe.browser_download_url, portable: zip.browser_download_url })
  for (const invalid of [{ draft:true }, { prerelease:true }, { tag_name:tag+"-rc" }, { tag_name:"../"+tag }, { assets:null }])
    assert.deepEqual(downloads({ ...release, ...invalid }), {})
  assert.deepEqual(downloads({ ...release, assets:[zip, exe, exe] }), { portable:zip.browser_download_url })
  for (const invalid of [
    {size:0}, {state:"new"}, {name:exe.name+".sig"},
    {browser_download_url:exe.browser_download_url.replace("github.com","github.com.invalid")},
    {browser_download_url:exe.browser_download_url.replace(tag,"different-tag")},
    {browser_download_url:exe.browser_download_url+"?redirect"},
  ]) {
    const partial = { ...release, assets:[zip, { ...exe, ...invalid }] }
    assert.deepEqual(downloads(partial), { portable:zip.browser_download_url })
  }
}
