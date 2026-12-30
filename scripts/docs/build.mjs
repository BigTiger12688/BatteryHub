import { createHash } from "node:crypto"
import fs from "node:fs"
import path from "node:path"
import { marked } from "marked"
import Slugger from "github-slugger"
import { canonical, entrySummary, metadata, preview, route, sitemap, trail, tutorials } from "./seo.mjs"
import { checkDownloads } from "./check-downloads.mjs"
import { checkTutorials } from "./check-tutorials.mjs"
import { addModelPages } from "./model-pages.mjs"
import { writeDrafts } from "./share.mjs"
import { buildSponsor } from "./sponsor/build.mjs"

const repo = "https://github.com/BigTiger12688/BatteryHub"
const base = "https://bigtiger12688.github.io/BatteryHub/"
// GitHub strips custom elements. Render the linked SVG there and enhance
// only the two requested Pages surfaces, keeping a real link if JS is blocked.
function storeBadge(lang, fallback) {
  const locale = lang === "zh" ? "zh-cn" : "en-us"
  if (!fallback.includes('href="https://apps.microsoft.com/detail/9nznk4hhv1z3?hl=' + (lang === "zh" ? "zh-CN" : "en-US") + '"'))
    throw Error("Invalid Store listing for " + lang)
  if (fallback.includes("<picture>") && !["light", "dark"].every(theme =>
    fallback.includes("https://get.microsoft.com/images/" + locale + "%20" + theme + ".svg")))
    throw Error("Missing localized Store badge for " + lang)
  return `<div class="store-badge">
<script type="module" src="https://get.microsoft.com/badge/ms-store-badge.bundled.js"></script>
<ms-store-badge productid="9nznk4hhv1z3" window-mode="full" theme="auto" size="large" language="${locale}" animation="on"></ms-store-badge>
${fallback.trim()}
</div>`
}

const output = "target/docs-site"

// The avatar walls are generated, but the bilingual descriptions are written
// by hand. Check both before stripping the remote avatars from the Pages site.
function checkCredits() {
  const { contributors, contributorsPerLine } = JSON.parse(fs.readFileSync(".all-contributorsrc", "utf8"))
  const names = contributors.map(c => c.login.toLowerCase())
  if (new Set(names).size !== names.length) throw Error("Duplicate All Contributors login")
  const full = fs.readFileSync("CONTRIBUTORS.md", "utf8")
  const records = (full.split("<!-- ALL-CONTRIBUTORS-LIST:END -->")[1] ?? "").split("\n")
  for (const {login} of contributors) {
    const row = records.find(line => line.startsWith(`| [${login}](https://github.com/${login})`))
    if (!row || !/^\|[^|]+\|\s*[^|\s][^|]*\|\s*[^|\s][^|]*\|\s*$/.test(row))
      throw Error("Missing bilingual contribution record for " + login)
  }
  for (const file of ["README.md", "README.zh-CN.md", "CONTRIBUTORS.md"]) {
    const text = fs.readFileSync(file, "utf8")
    const block = text.match(/<!-- ALL-CONTRIBUTORS-(BADGE|LIST):START -->([\s\S]*?)<!-- ALL-CONTRIBUTORS-\1:END -->/)?.[2] ?? ""
    const avatars = [...block.matchAll(/<a href="https:\/\/github\.com\/([\w-]+)"[^>]*>\s*<img\b/g)].map(m => m[1].toLowerCase())
    const expected = file === "CONTRIBUTORS.md" ? names : names.slice(-100 * contributorsPerLine)
    if (avatars.join(",") !== expected.join(",")) throw Error("Regenerate All Contributors in " + file)
  }
}
checkCredits()
process.chdir(path.resolve(import.meta.dirname, "../.."))
const pages = [
  ["index", "README", "首页", "Home"],
  ["download", "scripts/docs/download", "下载", "Download"],
  ["help", "docs/help", "使用帮助", "User guide"],
  ["guides", "docs/guides/index", "分步教程", "Tutorials"],
  ...Object.entries(tutorials).map(([id, {zh, en}]) => [id, "docs/guides/" + id, zh[0], en[0]]),
  ["devices", "docs/devices", "设备索引", "Device index"],
  ["custom-devices", "docs/custom-devices", "自定义设备", "Custom devices"],
  ["privacy", "docs/privacy", "隐私政策", "Privacy policy"],
  ["faq", "docs/faq", "常见问题", "FAQ"],
  ["ai", "docs/ai", "AI 自动识别", "AI-assisted setup"],
  ["skill", "skills/batteryhub/SKILL", "客户端工具指南", "Client tool guide"],
  ["lark-a2", "docs/lark-a2", "LARK A2", "LARK A2"],
  ["update", "docs/update", "更新与签名", "Updates"],
  ["development", "docs/development", "开发与诊断", "Development"],
  ["drivers", "src/hid/README", "HID 驱动", "HID drivers"],
  ["languages", "src/lang/README", "语言包", "Language packs"],
]
// Documentation should stay current when a release is published. Check local
// help bundled with Windows as well as both languages served on GitHub Pages.
function evergreen(source, markdown = fs.readFileSync(source, "utf8").replace(/\r/g, "")) {
  const version = /(?<![\d.])\bv?\d+\.\d+\.\d+\b(?!\.\d)|\/releases\/download\/v?\d|\b(?:beta|preview|pre-release|prerelease|release candidate)\b|预览|預覽|预发布|預釋出|测试版|測試版/iu
  const line = markdown.split("\n").findIndex(s => version.test(s))
  if (line >= 0) throw Error(source + ":" + (line + 1) + " — use evergreen wording and /releases/latest")
  return markdown
}
for (const source of ["docs/help.zh-TW.md", "docs/faq.zh-TW.md"]) evergreen(source)
const locales = ["zh", "en"]
const docs = new Map()
const styleHash = createHash("sha256").update(fs.readFileSync("scripts/docs/style.css")).digest("hex").slice(0, 12)
const write = (name, content) => {
  if (name.endsWith(".html")) content = content.replace(/href="((?:\.\.\/)*style\.css)"/, `href="$1?v=${styleHash}"`)
  if (name.endsWith("download.html")) evergreen(name, content)
  const file = path.join(output, name)
  fs.mkdirSync(path.dirname(file), { recursive: true })
  fs.writeFileSync(file, content)
}
const text = s => s.replace(/<[^>]*>/g, "").replaceAll("&amp;", "&").replaceAll("&#39;", "'").replaceAll("&quot;", '"')

// Reuse the localized share links without loading third-party badge images.
const sharePlatforms = new Map()
const badgeBlock = /<!-- github-badges:start -->([\s\S]*?)<!-- github-badges:end -->\r?\n/g
const shareBlock = /<p align="center" class="share-links">[\s\S]*?<\/p>/
function homeShares(source, markdown, lang) {
  if (!markdown.includes('<h1 align="center">BatteryHub</h1>') ||
      [...markdown.matchAll(badgeBlock)].length !== 2)
    throw Error(source + " expected a text heading, primary badges and more badges")
  const block = markdown.match(shareBlock)?.[0]
  if (!block) throw Error(source + " missing share links")
  const [intro, ...rows] = block.slice(0, -4).split("<br>")
  const groups = rows.map(row => {
    // Use the short label printed on the badge, regardless of action or locale.
    const items = row.replace(/<img src="https:\/\/img\.shields\.io\/badge\/([^"]+)-[\da-f]{6}\?[^>]*>/gi,
      (_, name) => decodeURIComponent(name).replaceAll("&", "&amp;").replaceAll("<", "&lt;"))
      .replace(/ title="([^"]*?) · [^"]*"/g, ' title="$1"')
    if (items.includes("<img") || !items.includes("<a ")) throw Error(source + " invalid share links")
    return '<span class="share-row">' + items + '</span>'
  })
  if (!groups.length || /<b>/.test(block)) throw Error(source + " expected unlabelled share rows")
  const links = intro + groups.join("\n") + "</p>"
  const destinations = new Set()
  for (const [tag, href] of links.matchAll(/<a href="([^"]+)"[^>]*>/g)) {
    if (!tag.includes('target="_blank" rel="noopener noreferrer"')) throw Error(source + " check share target")
    const url = new URL(href.replaceAll("&amp;", "&"))
    // A project thread is not a share action. URLs embedded in a share
    // payload (e.g. the GitHub repository submitted to HN) are still valid.
    if (url.hostname === "github.com" || /\/(?:discussions|t\/topic|comments)\//.test(url.pathname))
      throw Error(source + " share badge links to an existing page: " + url.href)
    if (destinations.has(url.href)) throw Error(source + " duplicate share destination " + url.href)
    destinations.add(url.href)
    if (url.protocol !== "https:") throw Error(source + " invalid share protocol")
    if (url.href.startsWith(base) && !draftPages.get(lang).delete(url.href))
      throw Error(source + " unknown share draft " + url.href)
    if (url.hostname === "service.weibo.com") {
      const title = url.searchParams.get("title")
      const page = url.searchParams.get("url")
      // Leave room for the URL and punctuation even when counted without shortening.
      if (!title || !page || Buffer.byteLength(title + " " + page) > 135) throw Error(source + " check Weibo copy")
    }
  }
  if (draftPages.get(lang).size) throw Error(source + " unused share drafts: " + [...draftPages.get(lang)].join(", "))
  const platforms = [...destinations].map(href => {
    const url = new URL(href)
    return url.hostname + url.pathname.replace(`/${lang}/share/`, "/share/")
  }).sort()
  sharePlatforms.set(lang, platforms.join("\n"))
  return links
}

// GitHub removes target attributes. Offer the same destinations on Pages,
// using local text badges so the links also work when Shields is unavailable.
function writeBadgePage(lang, markdown, shares) {
  const zh = lang === "zh"
  const other = zh ? "en" : "zh"
  const title = zh ? "徽章导航" : "Badge links"
  const project = [...markdown.matchAll(badgeBlock)].map(match => match[1]).join("<br>")
  const rows = project.split("<br>").map(row => {
    const badges = [...row.matchAll(/<a href="([^"]+)"[^>]*><img [^>]*alt="([^"]+)"><\/a>/g)]
    if (!badges.length) throw Error("Missing project badges in " + lang)
    const links = badges.map(([, href, label]) => {
      const url = new URL(href, href.startsWith("#") ? base + lang + "/" : repo + "/blob/main/")
      if (url.protocol !== "https:") throw Error("Invalid badge link: " + href)
      if (href === repo + "/tree/download-stats") label = zh ? "下载统计" : "Download stats"
      return `<a href="${url.href}" target="_blank" rel="noopener noreferrer">${label}</a>`
    })
    return '<span class="share-row">' + links.join("\n") + "</span>"
  })
  write(lang + "/badges.html", `<!doctype html>
<html lang="${zh ? "zh-Hans" : "en"}"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1"><meta name="robots" content="noindex">
<title>${title} · BatteryHub</title><link rel="stylesheet" href="../style.css">
<link rel="icon" href="../icons/128x128.png"></head>
<body><header><div class="top"><a class="brand" href="./"><img src="../icons/128x128.png" width="30" height="30" alt="">BatteryHub</a>
<a class="github" href="${repo}" target="_blank" rel="noopener noreferrer">GitHub ↗</a>
<a id="language" href="../${other}/badges.html" hreflang="${other}">${zh ? "English" : "简体中文"}</a></div></header>
<main class="badge-page"><h1>${title}</h1><p>${zh ? "点击任意徽章，在新标签页打开。" : "Each badge opens in a new tab."}</p>
<div class="share-links">${rows.join("\n")}</div>${shares}</main></body></html>`)
}

const draftPages = new Map()
const assets = new Set(["icons/128x128.png", ...locales.map(preview)])
// Keep GitHub's attachment player in the README. Pages serves both encodes
// from our media prefix, without depending on expiring GitHub video URLs.
const intros = {
  en: ["208effe7-3f70-43ad-a39c-bbf205f6f6c8", "en", "ba2deb871a8a", "eef6e320ca86"],
  zh: ["e32ddace-d324-4802-a5a6-3bf0122f728e", "zh-CN", "e21164c6d703", "a112f7c59897"],
}
function embedIntro(markdown, lang) {
  const [attachment, locale, hd, uhd] = intros[lang]
  const block = /<!-- intro:start -->([\s\S]*?)<!-- intro:end -->/g
  const matches = [...markdown.matchAll(block)]
  if (matches.length !== 1 || !matches[0][1].includes("\nhttps://github.com/user-attachments/assets/" + attachment + "\n")
    || !matches[0][1].includes(base + lang + "/?quality=4k#intro"))
    throw Error("Missing or mismatched video for " + lang)
  const title = lang === "zh" ? "72 秒了解 BatteryHub" : "See BatteryHub in 72 seconds"
  const media = "https://update.tiger007.com/media/intro/BatteryHub-"
  const standard = media + "intro-" + locale + "-" + hd + ".mp4"
  const original = media + "4K60-" + locale + "-" + uhd + ".mp4"
  const poster = "docs/intro-" + locale + ".png"
  const posterHash = createHash("sha256").update(fs.readFileSync(poster)).digest("hex").slice(0, 12)
  assets.add(poster)
  return markdown.replace(block, `<figure id="intro">
<figcaption><strong>${title}</strong>
<span role="group" aria-label="${lang === "zh" ? "视频清晰度" : "Video quality"}">
<a href="${standard}" data-quality="1080p" aria-current="true">1080p</a>
<a href="${original}" data-quality="4k">4K 60fps</a>
</span></figcaption>
<video aria-label="${title}" controls playsinline preload="none" width="1600" height="900" poster="../${poster}?v=${posterHash}" src="${standard}"><a href="${standard}">${title}</a></video>
</figure>`)
}
for (const lang of locales) {
  const pages = new Set()
  writeDrafts((path, content) => {
    pages.add(base + path)
    write(path, content)
  }, lang, base, repo)
  draftPages.set(lang, pages)
}
for (const item of pages) {
  for (const lang of locales) {
    const [id, stem] = item
    const source = id === "index"
      ? (lang === "zh" ? "README.zh-CN.md" : "README.md")
      : stem + (lang === "zh" ? ".md" : ".en.md")
    const original = evergreen(source)
    const shares = id === "index" ? homeShares(source, original, lang) : ""
    if (id === "index") writeBadgePage(lang, original, shares)
    const markdown = (id === "index" ? embedIntro(original, lang) : original)
      // The site has its own baseline styling and supports selectable text.
      // Keep project status badges on GitHub.
      .replace(badgeBlock, "")
      .replace(/<!-- microsoft-store:start -->([\s\S]*?)<!-- microsoft-store:end -->/g,
        (_, fallback) => storeBadge(lang, fallback))
      // The full contributor list stays linked on Pages without loading remote avatars.
      .replace(/<!-- ALL-CONTRIBUTORS-BADGE:START -->[\s\S]*?<!-- ALL-CONTRIBUTORS-BADGE:END -->/g, "")
      .replace(shareBlock, () => shares)
      .replace(/^---\n[\s\S]+?\n---\n/, "")
      .replace(/^<p align="center">.*bigtiger12688\.github\.io\/BatteryHub\/(?![^"]*download\.html).*<\/p>$/m, "")
      .replace(/^> \[!(NOTE|TIP|IMPORTANT|WARNING|CAUTION)\]\n/gm, "")
    const slugger = new Slugger()
    const headings = []
    const html = marked.parse(markdown).replace(/<h([1-6])[^>]*>(.*?)<\/h\1>/gs, (_, level, label) => {
      const slug = slugger.slug(text(label))
      headings.push({slug, level, label:label.replace(/<[^>]*>/g, "")})
      return `<h${level} id="${slug}" data-index="${headings.length-1}">${label}</h${level}>`
    })
    docs.set(source, { source, lang, id, html, headings, url:lang+"/"+id+".html" })
  }
}
if (sharePlatforms.get("zh") !== sharePlatforms.get("en")) throw Error("Share platforms differ across languages")
checkDownloads(docs, base, repo)
addModelPages(docs, repo)
pages.splice(pages.findIndex(([id]) => id === "devices"), 0, ["models", null, "型号教程", "Model guides"])

// Use the same page inventory for visitor navigation and crawler sitemaps.
for (const lang of locales) {
  const zh = lang === "zh"
  const groups = [
    [zh ? "开始使用" : "Get started", ["index", "download", "help", "faq", "privacy"]],
    [zh ? "分步教程" : "Tutorials", ["guides", ...Object.keys(tutorials)]],
    [zh ? "设备支持" : "Device support", ["models", "devices", "custom-devices", "ai", "skill", "lark-a2"]],
    [zh ? "项目资料" : "Project resources", ["update", "development", "drivers", "languages"]],
  ]
  const remaining = new Map(pages.map(([id,,cn,en]) => [id, zh ? cn : en]))
  const html = '<h1>' + (zh ? "站点地图" : "Sitemap") + '</h1>' + groups.map(([title, ids]) =>
    `<h2>${title}</h2><ul class="directory">` + ids.map(id => {
      const title = remaining.get(id)
      if (!remaining.delete(id)) throw Error("Duplicate or missing directory entry: " + id)
      return `<li><a href="${route("", id) || "./"}">${title}<span aria-hidden="true">→</span></a></li>`
    }).join("") + "</ul>").join("") +
    '<p><a href="../sitemap.xml">XML</a> · <a href="../sitemap.txt">TXT</a></p>'
  if (remaining.size) throw Error("Unlisted pages: " + [...remaining.keys()].join(", "))
  docs.set("directory-"+lang, {source:"scripts/docs/build.mjs", lang, id:"sitemap", html, headings:[], url:lang+"/sitemap.html"})
}
pages.push(["sitemap", null, "站点地图", "Sitemap"])

function helpContents(doc, content) {
  // The source keeps these topics at H2 for the in-app reader. Use the same
  // bilingual heading order as the language switcher, without changing IDs.
  const sections = doc.headings.filter(h => h.level === "2")
  const source = docs.get("docs/help.md").headings.filter(h => h.level === "2")
  const parent = source.findIndex(h => h.slug === "自定义设备")
  const last = source.findIndex(h => h.slug === "编译固件")
  if (parent < 0 || last <= parent) throw Error("Missing custom device topics in " + doc.source)
  const tree = []
  const seen = new Set()
  for (const [index, { slug, label }] of sections.entries()) {
    if (seen.has(label)) continue
    seen.add(label)
    const item = { slug, label, children:[] }
    if (index > parent && index <= last) tree.at(-1).children.push(item)
    else tree.push(item)
  }
  const list = items => "<ul>" + items.map(({slug, label, children}) =>
    `<li><a href="#${slug}">${label}</a>${children.length ? list(children) : ""}</li>`
  ).join("") + "</ul>"
  const title = doc.lang === "zh" ? "本页目录" : "On this page"
  const outline = `<nav class="help-outline" aria-label="${title}"><details open><summary>${title}</summary>${list(tree)}</details></nav>`
  return content.replace("</h1>", `</h1>\n${outline}\n<div class="help-text">`) + "</div>"
}

function link(doc, href) {
  if (href === base + doc.lang + "/models.html") return "models.html"
  if (href === "mailto:qq331607639@gmail.com") return href
  // Keep GitHub README links absolute in Markdown and local on the docs site.
  if (href.startsWith(base) && href.includes("download.html")) {
    const url = base + route(doc.lang, "download")
    if (![url, url + "#installer", url + "#portable"].includes(href))
      throw Error(doc.source + " invalid download link " + href)
    return "download.html" + href.slice(url.length)
  }
  if (/^https:\/\//.test(href)) return href
  const [file, anchor] = href.split("#")
  const local = file ? path.posix.join(path.posix.dirname(doc.source), file) : doc.source
  if (local.startsWith("../") || !fs.existsSync(local)) throw Error(doc.source + " missing " + href)
  const target = docs.get(local)
  if (target) {
    if (anchor && !target.headings.some(h => h.slug === decodeURIComponent(anchor)))
      throw Error(doc.source + " missing heading " + href)
    return (file ? "../"+route(target.lang,target.id) : "") + (anchor ? "#"+anchor : "")
  }
  if (/^(icons|docs)\/.*\.(png|svg)$/.test(local)) {
    assets.add(local)
    return "../"+local
  }
  return repo + (fs.statSync(local).isDirectory() ? "/tree/main/" : "/blob/main/") + local + (anchor ? "#"+anchor : "")
}
const meta = '<meta charset="utf-8"><meta name="viewport" content="width=device-width,initial-scale=1">'
// Reserve space for local Markdown screenshots before the browser fetches them.
// Leave the hero, video poster, badges and manually sized images alone.
function screenshot(tag, asset) {
  if (!assets.has(asset)) throw Error("Unknown screenshot " + asset)
  const header = fs.readFileSync(asset).subarray(0, 24)
  if (header.toString("ascii", 1, 4) !== "PNG" || header.toString("ascii", 12, 16) !== "IHDR")
    throw Error("Invalid PNG header in " + asset)
  return tag.slice(0, -1) + ` width="${header.readUInt32BE(16)}" height="${header.readUInt32BE(20)}" loading="lazy" decoding="async">`
}
const verification = process.env.GOOGLE_SITE_VERIFICATION?.trim()
if (verification && !/^[A-Za-z0-9_-]{16,128}$/.test(verification)) throw Error("Invalid verification tag")
const verifyTag = verification ? `<meta name="google-site-verification" content="${verification}">` : ""
const key = process.env.INDEXNOW_KEY?.trim()
if (key) {
  if (!/^[A-Za-z0-9-]{8,128}$/.test(key)) throw Error("Invalid IndexNow key")
  write(key + ".txt", key)
}
write("sitemap.xml", sitemap(base, docs.values()))
for (const [id] of pages) {
  if (id === "index" || id === "models") continue
  const file = id+".html"
  write(file, `<!doctype html><html lang="en"><head>${meta}${metadata(base, repo, id, "en", true)}
<link rel="stylesheet" href="style.css"><script src="language.js" data-page="${file}"></script></head>
<body><main class="choose">${entrySummary(id)}<a href="${route("en", id)}">English</a> · <a lang="zh-Hans" href="${route("zh", id)}">简体中文</a> · <a href="${id === "download" ? repo + "/releases/latest" : repo}">GitHub</a></main></body></html>`)
}
const byUrl = new Map(Array.from(docs.values(), d => [d.url, d]))
if (byUrl.size !== docs.size) throw Error("Duplicate document URL")
for (const doc of docs.values()) {
  const {lang, id} = doc
  const zh = lang === "zh"
  const other = zh ? "en" : "zh"
  const alt = byUrl.get(other + "/" + id + ".html")
  if (doc.headings.map(h=>h.level).join() !== alt.headings.map(h=>h.level).join())
    throw Error("Section order differs in " + doc.source)
  const content = id === "sitemap" || doc.generated ? doc.html : doc.html.replace(/\b(href|src)="([^"]+)"/g, (_, attr, value) =>
    attr+'="'+link(doc,value)+'"')
    .replace(/<img src="\.\.\/(docs\/[\w./-]+\.png)" alt="[^"]*">/g, screenshot)
    .replace(/<p align="center">\s*<a href="download\.html">[\s\S]*?<\/p>/, group => group.replaceAll(" ·", ""))
    .replace(/<table>/g,'<div class="scroll"><table>').replaceAll("</table>","</table></div>")
  const nav = pages.filter(([key]) => !Object.hasOwn(tutorials, key)).map(([page,,cn,en])=>`<a href="${route("", page) || "./"}"${page===id?' aria-current="page"':''}>${zh?cn:en}</a>`).join("")
  const home = id === "index"
  const guide = zh ? "文档目录" : "All guides"
  const locale = zh ? "zh-Hans" : "en"
  const page = `<!doctype html>
<html lang="${locale}">
<head>${meta}${home ? verifyTag : ""}
${metadata(base, repo, id, lang, false, doc.summary)}
<link rel="icon" href="../icons/128x128.png">
<link rel="stylesheet" href="../style.css">
<script defer src="../language.js"></script>${id === "download" ? '<script type="module" src="../download.js"></script>' : ""}
${home ? '<script type="module" src="../intro.js"></script>' : ""}
${id === "models" ? '<script defer src="../model-search.js"></script>' : ""}
</head>
<body id="top">
<header><div class="top"><a class="brand" href="./"><img src="../icons/128x128.png" width="30" height="30" alt="">BatteryHub</a>
<details><summary>${guide}</summary><nav>${nav}</nav></details>
<a class="github" href="${repo}">GitHub ↗</a>
<a id="language" lang="${other}" hreflang="${other}" href="../${route(other,id)}" data-anchors='${JSON.stringify(alt.headings.map(h=>h.slug))}'>${zh?"English":"简体中文"}</a>
</div></header>
<div class="layout ${home?"home":id==="help"?"help":""}">
${home?"":`<aside><nav aria-label="${guide}">${nav}</nav></aside>`}
<main>${trail(base, lang, id, doc.summary)}${id === "help" ? helpContents(doc, content) : content}
<footer><a href="${repo}">BigTiger12688/BatteryHub ↗</a><a href="${repo}/${id==="models"?"tree":"blob"}/main/${doc.source}">${zh?"查看源文件":"View source"}</a><a href="privacy.html">${zh?"隐私政策":"Privacy policy"}</a><a href="sitemap.html">${zh?"站点地图":"Sitemap"}</a><a href="#top">${zh?"返回顶部":"Back to top"} ↑</a></footer></main>
</div></body></html>`
  write(doc.url, page)
  if (home && !zh) {
    // Render the full English home at the property root, including when JS is off.
    const root = page.replace(/\b(href|src|poster)="([^"]+)"/g, (match, attr, path) => {
      if (/^(?:[a-z]+:|#|\/)/i.test(path) || path === "./") return match
      return `${attr}="${path.startsWith("../") ? path.slice(3) : "en/" + path}"`
    }).replace('<script defer src="language.js"', '<script defer data-home="true" src="language.js"')
    write("index.html", root)
  }
}
const fingerprints = {}
for (const {lang, id} of docs.values()) {
  const url = canonical(lang, id)
  const content = fs.readFileSync(path.join(output, url.endsWith(".html") ? url : url+"index.html"), "utf8")
  if (!content.includes(`<link rel="canonical" href="${base + url}">`) || !content.includes('BigTiger12688/BatteryHub ↗'))
    throw Error("Missing canonical or repository link on " + url)
  fingerprints[base + url] = createHash("sha256").update(content).digest("hex")
}
checkTutorials(output, base, fingerprints)
write("page-hashes.json", JSON.stringify(fingerprints))
// Plain-text equivalent for consumers that cannot process the multilingual XML.
write("sitemap.txt", Object.keys(fingerprints).join("\n")+"\n")
for (const name of assets) write(name, fs.readFileSync(name))
// The desktop window and GitHub Pages share the same self-contained page.
buildSponsor(new URL("../../target/docs-site/sponsor/", import.meta.url))
for (const file of ["batteryhub.svg", "bigtiger.webp"]) write(file, fs.readFileSync("frontend/public/" + file))
for (const name of ["style.css","sitemap.css","language.js","model-search.js","download.js","share.js","intro.js"]) write(name, fs.readFileSync("scripts/docs/"+name))
console.log("Built",docs.size,"localized pages")
