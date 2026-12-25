// Partner Center rejects redirects. Mirror only published, pinned installers.
// Append versions to store-packages.json. Never reuse a URL for a different build.
import { execFileSync } from "node:child_process"
import { createHash } from "node:crypto"
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs"
import { resolve } from "node:path"

const packages = JSON.parse(readFileSync(new URL("./store-packages.json", import.meta.url), "utf8"))
for (const [version, expected] of Object.entries(packages)) {
  if (!/^\d+\.\d+\.\d+$/.test(version) || !/^[a-f0-9]{64}$/.test(expected))
    throw new Error("Invalid Store package version or SHA-256")
  const name = `BatteryHub-${version}-windows-x64-Setup.exe`
  const url = `https://github.com/BigTiger12688/BatteryHub/releases/download/v${version}/${name}`
  const cache = resolve(import.meta.dirname, "../../target/docs-installers")
  const file = resolve(cache, expected)
  const hit = existsSync(file)
  const bytes = hit ? readFileSync(file) : execFileSync("curl", [
    "--fail", "--silent", "--show-error", "--location", "--proto", "=https",
    "--retry", "3", "--max-time", "120", url,
  ], { maxBuffer: 128 * 1024 * 1024 })
  if (createHash("sha256").update(bytes).digest("hex") !== expected)
    throw new Error(`Store package checksum mismatch for ${name}`)
  const dir = resolve(import.meta.dirname, "../../target/docs-site/store", version)
  mkdirSync(dir, { recursive: true })
  writeFileSync(resolve(dir, name), bytes)
  // download-checks.mjs subtracts only actual GitHub downloads from public totals.
  if (hit) console.log(`Verified cached installer for ${version}`)
  else {
    mkdirSync(cache, { recursive: true })
    writeFileSync(file, bytes)
    console.log(`Verified store/${version}/${name}`)
  }
}
