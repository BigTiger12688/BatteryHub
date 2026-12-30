import { readFileSync, appendFileSync } from "node:fs"
import { setTimeout as sleep } from "node:timers/promises"
import { gzipSync, gunzipSync } from "node:zlib"

const base = "https://bigtiger12688.github.io/BatteryHub/"
const valid = url => url.startsWith(base) && /^(?:(?:en|zh)\/(?:[a-z0-9-]+\.html)?)?$/.test(url.slice(base.length))
const request = (url, options = {}) => fetch(url, { redirect: "error", signal: AbortSignal.timeout(15000), ...options })

if (process.argv[2] === "changes") {
  const current = JSON.parse(readFileSync("target/docs-site/page-hashes.json", "utf8"))
  const response = await request(base + "page-hashes.json?before=" + process.env.GITHUB_RUN_ID)
  if (!response.ok && response.status !== 404) throw Error("Cannot check prior deployment: " + response.status)
  const prior = response.ok ? await response.json() : {}
  const changed = [...new Set([...Object.keys(current), ...Object.keys(prior)])]
    .filter(url => valid(url) && current[url] !== prior[url])
  // Thousands of full URLs exceed the per-environment-variable size on Linux.
  if (changed.length) {
    const encoded = gzipSync(JSON.stringify(changed)).toString("base64")
    if (encoded.length > 120000) throw Error("IndexNow change list too large for a single job output")
    appendFileSync(process.env.GITHUB_OUTPUT, "urls=" + encoded + "\n")
  }
  console.log(changed.length, "changed canonical URLs")
} else if (process.argv[2] === "submit") {
  const key = process.env.INDEXNOW_KEY?.trim()
  const urlList = JSON.parse(gunzipSync(Buffer.from(process.env.CHANGED_URLS, "base64")))
  if (!key || !/^[A-Za-z0-9-]{8,128}$/.test(key) || !Array.isArray(urlList)
    || !urlList.length || !urlList.every(valid)) throw Error("Invalid submission scope")
  const keyLocation = base + key + ".txt"
  for (let attempt = 0; attempt < 6; attempt++) {
    const result = await request(keyLocation)
    if (result.ok && (await result.text()).trim() === key) break
    if (attempt === 5) throw Error("Key is not live on Pages")
    await sleep(5000)
  }
  for (let i = 0; i < urlList.length; i += 10000) {
    const batch = urlList.slice(i, i + 10000)
    const response = await request("https://api.indexnow.org/indexnow", {
      method:"POST", headers:{"Content-Type":"application/json; charset=utf-8"},
      body: JSON.stringify({host: new URL(base).hostname, key, keyLocation, urlList: batch}),
    })
    console.log("IndexNow HTTP", response.status, "for", batch.length, "URLs")
    if (![200,202].includes(response.status)) throw Error("IndexNow rejected the notification")
  }
} else throw Error("Expected changes or submit")
