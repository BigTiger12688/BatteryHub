import { test } from "node:test"
import assert from "node:assert/strict"
import {
  devicePair, fit, heights, kinds, layer, layoutByteLimit, maxLayers, position, readLayouts,
  resolveDesign, template, width, writeLayouts,
} from "../src/CardStudioLayout.ts"

test("overview and tray have independent templates and reversible built-in defaults", () => {
  const overview = template("overview")
  const tray = template("tray")
  overview.items.push(layer("text", 14, 35, { text: "自定义 · 100%", bold: true, color: "#c2ddab" }))
  overview.outline = [[8, 6], [90, 0], [100, 85], [0, 100]]
  tray.items = []
  const both = readLayouts(writeLayouts({ overview, tray }))
  assert.deepEqual(both, { overview, tray })
  assert.deepEqual(readLayouts(writeLayouts({ tray })), { overview: undefined, tray })
  assert.equal(writeLayouts({}), "")
  assert.equal(readLayouts("").overview, undefined)
})

test("every layer stays in its logical box and scales with any WebView DPR", () => {
  for (const target of ["overview", "tray"]) {
    const design = template(target)
    for (const l of design.items) assert.deepEqual(fit(l, target, design.height), l)
    for (const kind of kinds) {
      for (const height of heights[target]) {
        const l = fit(layer(kind, -100, 1000, { h: 650, w: -1 }), target, height)
        assert.deepEqual([l.x, l.y, l.w, l.h], [0, 0, 8, height])
        const pct = position(l, target, height)
        assert.equal(pct.height, "100%")
        for (const dpr of [1, 1.25, 1.5, 1.75, 2, 3]) {
          const scaled = parseFloat(pct.width) * (width[target] * dpr) / 100
          assert.ok(Math.abs(scaled - 8 * dpr) < 1e-6)
        }
      }
    }
  }
})

test("invalid settings never turn into arbitrary CSS, URLs or unbounded layouts", () => {
  for (const bad of [undefined, "{", "null", "[]", '{"version":42}', " ".repeat(layoutByteLimit + 1)])
    assert.deepEqual(readLayouts(bad), {})
  const tray = {
    height: 1000, radius: -8, background: "url(file://a)", ink: "var(--bad)",
    gradient: "#ff2244", outline: [[0, 0], [50, 80], ["bad", 13]],
    items: Array(120).fill({ kind: "text", x: 9999, color: "red", opacity: -25, text: "x".repeat(256) }),
  }
  const data = readLayouts(JSON.stringify({ version: 1, overview: { items: [{kind: "script"}] }, tray }))
  assert.equal(data.overview, undefined)
  assert.equal(data.tray.height, 220)
  assert.equal(data.tray.radius, 0)
  assert.equal(data.tray.background, "")
  assert.equal(data.tray.ink, "")
  assert.equal(data.tray.gradient, "#ff2244")
  assert.equal(data.tray.outline, undefined)
  assert.equal(data.tray.items.length, maxLayers)
  for (const item of data.tray.items) {
    assert.equal(item.color, "")
    assert.equal(item.opacity, 5)
    assert.equal(item.text.length, 96)
    assert.equal(item.x + item.w, width.tray)
  }
})

test("device overrides are independent by surface, including inheritance and clearing the last override", () => {
  const overview = template("overview")
  const tray = template("tray")
  const keyboard = { ...overview, height: 213, background: "#ffeedd" }
  const mouse = { ...tray, height: 98, ink: "#112233" }
  const byDevice = { keyboard: { overview: keyboard }, mouse: { tray: mouse } }
  const data = readLayouts(writeLayouts({ overview, tray, byDevice }))
  assert.deepEqual(resolveDesign(data, "overview", "keyboard"), keyboard)
  assert.deepEqual(resolveDesign(data, "tray", "keyboard"), tray)
  assert.deepEqual(resolveDesign(data, "overview", "mouse"), overview)
  assert.deepEqual(resolveDesign(data, "tray", "mouse"), mouse)
  assert.deepEqual(resolveDesign(data, "tray", "other"), tray)
  const restored = readLayouts(writeLayouts({ ...data, byDevice: { ...data.byDevice, keyboard: {} } }))
  assert.deepEqual(resolveDesign(restored, "overview", "keyboard"), overview)
  assert.deepEqual(resolveDesign(restored, "tray", "mouse"), mouse)
  assert.equal(devicePair(restored, "keyboard"), undefined)
  assert.equal(writeLayouts({ byDevice: { mouse: { tray: undefined } } }), "")
  const onlyDevice = readLayouts(writeLayouts({ byDevice }))
  assert.equal(resolveDesign(onlyDevice, "tray", "keyboard"), undefined)
  assert.deepEqual(resolveDesign(onlyDevice, "tray", "mouse"), mouse)
})

test("special device identifiers remain data properties and malformed overrides fall back independently", () => {
  const tray = template("tray")
  const data = readLayouts(writeLayouts({
    tray, byDevice: Object.fromEntries(["__proto__", "constructor", "toString"].map((key, i) =>
      [key, { tray: { ...tray, height: 80 + i }, overview: { items: [{ kind: "bad" }] } }],
    )),
  }))
  assert.equal(resolveDesign(data, "tray", "__proto__").height, 80)
  assert.equal(resolveDesign(data, "tray", "constructor").height, 81)
  assert.equal(resolveDesign(data, "tray", "toString").height, 82)
  assert.equal(resolveDesign(data, "overview", "__proto__"), undefined)
  assert.equal(devicePair(data, "valueOf"), undefined)
  assert.equal(Object.getPrototypeOf(data.byDevice), Object.prototype)
  assert.equal({}.tray, undefined)
})

test("old version 1 layouts remain valid up to the UTF-8 byte limit", () => {
  const tray = template("tray")
  const serialized = JSON.stringify({ version: 1, tray, extra: "汉".repeat(50000) })
  assert.deepEqual(readLayouts(serialized).tray, tray)
  const oversized = JSON.stringify({ version: 1, tray, extra: "汉".repeat(700000) })
  assert.ok(oversized.length < layoutByteLimit)
  assert.deepEqual(readLayouts(oversized), {})
})
