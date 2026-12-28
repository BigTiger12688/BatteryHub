import assert from "node:assert/strict"
import { test } from "node:test"
import { iconArtwork, iconDraftFile, iconFile } from "../src/iconFile.ts"
import { fresh, meterFaces, starter, symbolFaces } from "../src/IconPresets.ts"
import { baseShape, changeShape } from "../src/StudioLayers.ts"
import { decodeStyle, encodeStyle } from "../src/styleDocument.ts"

const color = "#0138aC"
const artwork = "c4efffff" + "00000000".repeat(4095)
const imageRule = "dd5544ab".repeat(4096)
const roundTrip = data => JSON.parse(JSON.stringify(data))

function drawing(kind, dock = false) {
  const frame = { version: 1, width: dock ? 96 : 64, height: dock ? 34 : 64, items: [] }
  frame.items.push(fresh(frame, kind, dock, color))
  return frame
}

test("tray and dock presets round-trip with all layer styles", () => {
  for (const dock of [false, true]) {
    for (const [face] of [...symbolFaces, ...meterFaces]) {
      const layout = roundTrip(starter({ pref: { dock_label: "name" } }, {}, dock, color, null, face))
      assert.deepEqual(iconFile(layout), layout)
    }
    for (const kind of ["icon", "history", "bar", "ring", "name", "reading", "text", "shape", "image"]) {
      const layout = drawing(kind, dock)
      if (kind === "shape") layout.items[0].geometry = changeShape("line", baseShape)
      const data = { layout, image: kind === "image" ? artwork : null }
      assert.deepEqual(iconDraftFile(roundTrip(data), dock), data)
    }
  }
})

test("each reading keeps its own percent sign across export, import and surface conversion", () => {
  for (const dock of [true, false]) {
    const layout = drawing("reading", dock)
    layout.items.push(fresh(layout, "reading", dock, color, { percent: !dock }))
    layout.rules = [{ condition: { kind: "range", min: 0, max: 10 }, design: drawing("reading", dock) }]
    layout.rules[0].design.items[0].percent = !dock
    const file = encodeStyle("icon", {layout, image:null}, iconDraftFile)
    for (const target of [true, false]) {
      const { data } = decodeStyle("icon", file.json, value => iconDraftFile(value, target, 32))
      assert.deepEqual(data.layout.items.map(item => item.percent), [dock, !dock])
      assert.equal(data.layout.rules[0].design.items[0].percent, !dock)
    }
  }
})

test("base artwork and conditional canvases remain independent when copied to another surface", () => {
  const data = { layout: drawing("image"), image: artwork }
  data.layout.rules = [
    { condition: { kind: "offline" }, design: drawing("image"), image: imageRule },
    { condition: { kind: "range", min: 0, max: 12 }, design: drawing("history") },
  ]
  const saved = roundTrip(data)
  const file = encodeStyle("icon", data, iconDraftFile)
  const dock = decodeStyle("icon", file.json, value => iconDraftFile(value, true, 42)).data
  assert.deepEqual(data, saved)
  assert.deepEqual(iconDraftFile(roundTrip(dock), true), dock)
  const fromDock = encodeStyle("icon", dock, iconDraftFile)
  const tray = decodeStyle("icon", fromDock.json, value => iconDraftFile(value, false)).data
  for (const [draft, size] of [[dock, 42], [tray, 64]]) {
    assert.equal(draft.image, artwork)
    assert.equal(draft.layout.rules[0].image, imageRule)
    assert.equal(draft.layout.rules[1].image, undefined)
    assert.deepEqual(draft.layout.rules.map(r => r.condition), saved.layout.rules.map(r => r.condition))
    for (const l of [draft.layout, ...draft.layout.rules.map(r => r.design)]) {
      assert.equal(l.height, size)
      assert.equal(l.width, size)
    }
  }
})

test("reject unsafe artwork and missing or unused images, including within rules", () => {
  assert.equal(iconArtwork(null), null)
  assert.equal(iconArtwork(artwork.toUpperCase()), artwork)
  for (const malformed of [[], "", "a", "file:///icon.png", "gg".repeat(16384), "ffffff00".repeat(4096)]) {
    assert.throws(() => iconArtwork(malformed))
  }
  const icon = drawing("icon")
  assert.throws(() => iconDraftFile({ layout: icon, image: artwork }))
  assert.throws(() => iconDraftFile({ layout: drawing("image") }))
  for (const [design, image] of [[drawing("image"), null], [icon, artwork], [drawing("image"), "abcd"]]) {
    assert.throws(() => iconFile({ ...icon, rules: [{ design, image, condition: { kind: "sleep" } }] }))
  }
})

test("bad variants and mismatched channels fail as one file", () => {
  const root = drawing("bar")
  const low = { condition: { kind: "range", min: 0, max: 20 }, design: drawing("name") }
  const sleepy = { condition: { kind: "sleep" }, design: drawing("ring") }
  for (const rules of [
    null, [null], [sleepy, sleepy], [low, { ...low, condition: { kind: "range", min: 20, max: 65 } }],
    [{ ...low, condition: { kind: "range", min: 20, max: 120 } }], [{ ...low, condition: { kind: "invalid" } }],
    [{ ...low, design: drawing("bar", true) }], [{ ...low, design: { ...root, rules: [sleepy] } }],
  ]) assert.throws(() => iconFile({ ...root, rules }))
})

test("reject invalid bounds and layer data instead of repairing a shared design", () => {
  const root = drawing("icon")
  const item = root.items[0]
  for (const patch of [
    { version: 2 }, { width: 0 }, { height: 100 }, { width: 320 }, { width: 321, height: 20 },
    { items: [item, item] }, { items: [] }, { items: Array.from({ length: 25 }, (_, i) => ({ ...item, id: String(i) })) },
  ]) assert.throws(() => iconFile({ ...root, ...patch }))
  for (const patch of [
    { id: "" }, { id: "图".repeat(22) }, { kind: "constructor" }, { w: 65 }, { x: -1 }, { y: 0.5 }, { h: 0 },
    { opacity: 0 }, { text: "x\n" }, { font: "X".repeat(32) }, { text: "😀".repeat(65) },
    { color: "red" }, { track: "#fff" }, { icon: "unknown" }, { pixel: "yes" }, { size: 129 }, { radius: 161 },
    { gauge: {} }, { kind: "history" }, { kind: "shape", geometry: { ...baseShape, type: "line", width: 0 } },
    { kind: "text", text: " " }, { iconFit: "cover" }, { fitText: false }, { tone: "manual" }, { uri: "foo" },
  ]) assert.throws(() => iconFile({ ...root, items: [{ ...item, ...patch }] }))
})
