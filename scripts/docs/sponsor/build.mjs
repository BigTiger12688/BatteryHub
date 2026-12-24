// Generate the same HTML for WebView2 and GitHub Pages. The original payment
// images are data URLs so "Save original" never needs a second network request.
import { readFileSync, mkdirSync, writeFileSync } from "node:fs"
import { pathToFileURL } from "node:url"

const read = (file, encoding) => readFileSync(new URL(file, import.meta.url), encoding)
const assets = ["sponsor.css", "sponsor.js", "charge.png"]

export function buildSponsor(directory, standalone = false) {
  mkdirSync(directory, { recursive: true })
  let html = read("index.html", "utf8")
  function embed(file, type, path = file) {
    if (!html.includes(file)) throw Error("Missing sponsor asset reference " + file)
    html = html.replaceAll(file, "data:image/" + type + ";base64," + read(path, "base64"))
  }
  embed("./wechat.png", "png")
  embed("./alipay.jpg", "jpeg")
  if (standalone) {
    embed("../batteryhub.svg", "svg+xml", "../../../frontend/public/batteryhub.svg")
    embed("../bigtiger.webp", "webp", "../../../frontend/public/bigtiger.webp")
    embed("./charge.png", "png")
    html = html.replace('<link rel="stylesheet" href="./sponsor.css">', () => "<style>\n" + read("sponsor.css", "utf8") + "\n</style>")
    html = html.replace('<script src="./sponsor.js"></script>', () => "<script>\n" + read("sponsor.js", "utf8") + "\n</script>")
  } else {
    for (const file of assets) writeFileSync(new URL(file, directory), read(file))
  }
  writeFileSync(new URL("index.html", directory), html)
}

if (import.meta.url === pathToFileURL(process.argv[1]).href) {
  const app = process.argv.includes("--app")
  const dest = app ? "frontend/public/sponsor/" : "target/sponsor-preview/"
  buildSponsor(new URL("../../../" + dest, import.meta.url), !app)
  console.log("Built " + dest + "index.html")
}
