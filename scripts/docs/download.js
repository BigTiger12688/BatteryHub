const repository = "BigTiger12688/BatteryHub"
const packages = { installer: "-Setup.exe", portable: ".zip" }

// Only construct links for Windows packages under the exact stable
// release tag. Ignore checksums, signatures, source archives and other hosts.
export function downloads(release, { includeZstd = false } = {}) {
  const links = {}
  if (release?.draft !== false || release.prerelease !== false || !Array.isArray(release.assets)) return links
  const tag = release.tag_name
  if (typeof tag !== "string" || !/^[vV]?(?:0|[1-9]\d*)(?:\.(?:0|[1-9]\d*)){2}$/.test(tag)) return links
  const version = tag.replace(/^[vV]/, "")
  const variants = includeZstd ? { ...packages, zstd: ".zstd.zip" } : packages
  for (const [id, suffix] of Object.entries(variants)) {
    const name = "BatteryHub-" + version + "-windows-x64" + suffix
    const url = "https://github.com/" + repository + "/releases/download/" + tag + "/" + name
    const matches = release.assets.filter(file => file?.name === name)
    const [asset] = matches
    if (matches.length === 1 && asset.browser_download_url === url && asset.state === "uploaded"
      && Number.isSafeInteger(asset.size) && asset.size > 0) links[id] = url
  }
  return links
}

async function load() {
  const response = await fetch("https://api.github.com/repos/" + repository + "/releases/latest", {
    credentials: "omit", redirect: "error", signal: AbortSignal.timeout(8000),
  })
  if (!response.ok) return
  const links = downloads(await response.json())
  for (const [id, url] of Object.entries(links)) {
    const button = document.querySelector("#" + id + " [data-download]")
    button.href = url
    button.textContent = button.dataset.download
  }
  if (links.installer && links.portable) document.querySelector("#download-note").hidden = true
}

// Static links and instructions remain usable on network errors or rate limits.
if (typeof document !== "undefined") load().catch(() => {})
