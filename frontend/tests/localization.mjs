// Exercise the real UI catalog and its locale switching code, including dynamic keys.
// npm run check:languages -- --report <path> lists any missing translations.
import assert from "node:assert/strict"
import { readFileSync, readdirSync, writeFileSync } from "node:fs"
import { fileURLToPath } from "node:url"
import { createServer } from "vite"
import ts from "typescript"

const root = fileURLToPath(new URL("../", import.meta.url))
const read = file => readFileSync(new URL(file, import.meta.url), "utf8")
const parse = file => read(file).trimEnd().split(/\r?\n/).map(row => row.split("\t"))
const [header, ...rows] = parse("../../src/lang/labels.tsv")
const tw = new Map(parse("../../src/lang/zh-TW.tsv"))
const codes = ["zh-CN", "en", ...header.slice(1).map(cell => cell.split("=")[0])]
assert.equal(codes.length, 26)
assert.equal(new Set(codes).size, 26)
const en = new Map(rows.map(row => [row[0], row]))
assert.equal(en.size, rows.length, "Duplicate English key")
const fields = value => (value.match(/\{[^{}]*\}|%s/g) ?? []).sort()
for (const row of rows) {
  assert.equal(row.length, header.length, row[0])
  for (const text of row.slice(1)) {
    assert(text.trim() && text === text.trim(), row[0])
    assert.deepEqual(fields(text), fields(row[0]), row[0])
  }
}

const server = await createServer({
  root, configFile: false, server: { middlewareMode: true, fs: { allow: [root + ".."] } },
  optimizeDeps: { noDiscovery: true },
})
try {
  let entries
  const lookup = (locale, cn, english) => {
    if (locale === "zh-CN") return cn
    if (locale === "en") return english
    return en.get(english)?.[codes.indexOf(locale) - 1] ?? (locale === "zh-TW" ? tw.get(cn) : undefined)
  }
  globalThis.document = { documentElement: {} }
  globalThis.window = { __TAURI_INTERNALS__: { invoke: async (cmd, { locale, labels }) => {
    assert.equal(cmd, "phrases")
    entries = labels
    return labels.map(([cn, english]) => lookup(locale,cn,english) ?? english)
  } } }
  const { prepare, t, localeCode } = await server.ssrLoadModule("/src/i18n.ts")
  await prepare("en")
  const catalog = new Map(entries)
  const direct = new Set()
  for (const file of readdirSync(root + "src").filter(name => /\.tsx?$/.test(name))) {
    const tree = ts.createSourceFile(file, read("../src/" + file), ts.ScriptTarget.Latest, true)
    function visit(node) {
      if (ts.isCallExpression(node) && ts.isIdentifier(node.expression) && node.expression.text === "t") {
        const first = node.arguments[0]
        if (first && ts.isStringLiteralLike(first)) {
          assert(catalog.has(first.text), file + ": " + first.text + " has no English key")
          direct.add(first.text)
        }
      }
      ts.forEachChild(node, visit)
    }
    visit(tree)
  }

  const { guidePages } = await server.ssrLoadModule("/src/helpLabels.ts")
  const { runtimeLabels } = await server.ssrLoadModule("/src/runtimeLabels.ts")
  const { deviceEditorLabels } = await server.ssrLoadModule("/src/deviceEditorLabels.ts")
  const source = guidePages("zh-CN", t)
  const englishPages = guidePages("en", t)
  const shape = pages => pages.map(page => page.map(line => line.match(/^(### |(?:-|\d+\.) )/)?.[0] ?? ""))
  assert.deepEqual(shape(source), shape(englishPages), "English help structure differs from Chinese")
  const help = new Set(source.flat().map(s => s.replace(/^(### |(?:-|\d+\.) )/, "")))
  const targets = pages => pages.flat().flatMap(line => [...line.matchAll(/\]\(([^)]+)\)/g)].map(m => m[1]))
  const group = cn => Object.hasOwn(deviceEditorLabels, cn) ? "device" : direct.has(cn) ? "controls" :
    cn in runtimeLabels ? "messages" : help.has(cn) ? "help" : "other"
  const outstanding = new Map()
  for (const locale of [...codes, "zh-CN"]) {
    await prepare(locale)
    assert.equal(localeCode(),locale)
    assert.equal(document.documentElement.lang,locale)
    // A receiver waiting for its first connection has no previous link to restore.
    assert.notEqual(t("等待设备连接"), t("等待重连"), locale)
    assert.notEqual(t("等待设备连接"), t("等待重新连接"), locale)
    const guide = guidePages(locale, t)
    assert.deepEqual(shape(guide), shape(englishPages), locale + " help headings, lists or paragraphs")
    if (!locale.startsWith("zh")) {
      assert.deepEqual(targets(guide), targets(englishPages), locale + " help links")
    }
    for (const [cn,english] of catalog) {
      const value = lookup(locale,cn,english)
      assert.equal(t(cn), value ?? english, locale + " " + cn)
      if (value || (locale === "zh-TW" && help.has(cn) && !direct.has(cn))) continue
      if (!outstanding.has(cn)) outstanding.set(cn,new Set())
      outstanding.get(cn).add(locale)
    }
  }
  const missing = [...outstanding].map(([cn,langs])=>[group(cn),cn,catalog.get(cn),[...langs].join(",")])
  const reportIndex = process.argv.indexOf("--report")
  if (reportIndex > 0) {
    writeFileSync(process.argv[reportIndex + 1], "\uFEFF" + [["Group","中文","English","Missing locales"], ...missing]
      .map(row => row.map(s => s.replace(/[\r\n\t]/g," ")).join("\t")).join("\n") + "\n")
  }
  console.log(codes.length, "locales,", catalog.size, "source labels,", direct.size, "literal controls")
  for (const section of ["controls","device","messages","help","other"]) {
    console.log(section,missing.filter(row=>row[0]===section).length, "incomplete")
  }
  console.log("Missing dictionary rows:", new Set(missing.map(row => row[2])).size)
  const { palettes } = await server.ssrLoadModule("/src/palettes.ts")
  assert(![...outstanding.values()].some(langs => langs.has("zh-TW")), "Missing Traditional Chinese UI translation")
  assert.equal(missing.length, 0, "Missing translations. Run check:languages -- --report missing.tsv")
  for (const [a, b] of [
    ["完整", "已充满"], ["离线试算", "测试反馈"], ["仅状态", "仅收到状态"], ["电量档位", "电量"],
    ["请求序号位置", "请求位置"], ["不校验", "不限"], ["进度条", "电量条"],
    ["等待设备连接", "等待无线信号"], ["上次电量", "推迟查询"], ["等待读数", "设备未响应"],
  ]) {
    assert(catalog.has(a) && catalog.has(b), a + " / " + b)
    assert.notEqual(catalog.get(a), catalog.get(b), a + " / " + b)
    assert(!outstanding.has(a), a)
  }
  for (const cn of [...palettes.map(p => p.zh), "完整", "模拟电量变化", "最低电量", "最高电量", "图标样式", "仅彩色图标", "电量来源", "颜色", "彩色电池", "直接读取", "自由组合", "设备状态", "启用监测", "版本与更新"]) {
    assert(catalog.has(cn) && !outstanding.has(cn), cn)
  }
} finally {
  await server.close()
}
