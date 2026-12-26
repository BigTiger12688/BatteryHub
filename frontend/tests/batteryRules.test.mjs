import assert from "node:assert/strict"
import test from "node:test"
import { builtInCard, displayDesign, editablePopup, hoverTemplate, readLayouts, template, writeLayouts } from "../src/CardStudioLayout.ts"
import { accepts, activeRule, baseOnly, editVariant, example, nextBand, withRules, batteryStates } from "../src/batteryRules.ts"

const band = (min, max) => ({ kind: "range", min, max })
const rule = condition => ({ condition, design: { height: 90 } })
const d = { connected: true, live: true, percent: 18, level: "" }
const rules = [band(0, 10), band(11, 30), ...batteryStates.map(kind => ({ kind }))].map(rule)
const match = changes => activeRule(rules, { ...d, ...changes })?.condition

test("default hover artwork matches the editor without restyling custom icons", () => {
  const row = { ...d, key: "plain" }
  const icon = design => design.items.find(item => item.kind === "icon")
  for (const pixel of [false, true]) {
    for (const hover_percent of [false, true]) {
      const settings = { hover_percent, record: true, hover_runtime: true }
      const live = displayDesign({}, "hover", row, settings, pixel)
      assert.deepEqual(editablePopup(live), builtInCard("hover", settings, row, pixel))
      assert.equal(!!icon(live).pixel, pixel)
      const tray = template("tray")
      if (!pixel) icon(tray).pixel = true
      for (const pair of [{ tray }, { hover: editablePopup(hoverTemplate(tray)) }]) {
        const saved = readLayouts(writeLayouts({ byDevice: { plain: pair } }))
        assert.equal(!!icon(displayDesign(saved, "hover", row, settings, pixel)).pixel, !pixel)
      }
    }
  }
})

test("conditional cards survive serialization, legacy hover adaptation, and broken siblings", () => {
  const low = { ...template("tray"), height: 90, items: [] }
  const tray = { ...template("tray"), rules: [
    { condition: band(0, 10), design: low },
    { condition: band(10, 20), design: low },
    { condition: { kind: "other" }, design: low },
    { condition: { kind: "charging" }, design: { ...low, height: 100, rules } },
  ] }
  const hover = { ...editablePopup(hoverTemplate()), width: 444, items: [] }
  const layouts = readLayouts(writeLayouts({ tray, byDevice: { single: { hover } } }))
  assert.equal(layouts.tray.rules.length, 2)
  assert.equal(layouts.tray.rules[1].design.rules, undefined)
  const row = { ...d, percent: 10, key: "plain" }
  assert.equal(displayDesign(layouts, "tray", row).height, 90)
  assert.equal(displayDesign(layouts, "hover", row).height, 198)
  assert.equal(displayDesign(layouts, "hover", { ...row, charging: true }).height, 208)
  assert.equal(displayDesign(layouts, "hover", { ...row, key: "single" }).width, 444)
  const adapted = editablePopup(hoverTemplate(layouts.tray))
  assert.equal(adapted.rules[0].design.height, 310)
  assert.equal(adapted.rules[0].design.width, 344)
  assert.equal(adapted.rules[1].design.height, 320)
})

test("inclusive battery intervals, holes, exact levels and status overrides", () => {
  for (let i = 0; i <= 100; ++i)
    assert.deepEqual(match({ percent: i }), i <= 10 ? band(0, 10) : i <= 30 ? band(11, 30) : undefined)
  for (const state of batteryStates) assert.deepEqual(match(example(d, { kind: state })), { kind: state })
  assert.equal(match({ full: false, reportedFull: true })?.kind, "full")
  assert.equal(match({ hardwareLow: true })?.kind, "low")
  assert.equal(match({ percent: 8, live: false, asleep: true, holding: true }).max, 10)
  assert.equal(match({ percent: 8, live: false, connected: false, asleep: true }).kind, "offline")
  for (const level of ["Low", "Empty", "Good", "Unknown", "Normal", "High", "Full", "Charging"])
    assert.equal(activeRule(rules.slice(0, 2), { ...d, level }), undefined)
  assert.equal(activeRule(rules.slice(0, 2), { ...d, charging: true }), rules[1])
  assert.equal(activeRule(rules.slice(0, 2), { ...d, live: false }), undefined)
})

test("new bands fit the first available gap and never overlap", () => {
  assert.deepEqual(nextBand([]), band(0, 10))
  assert.deepEqual(nextBand(rules.slice(0, 1)), band(11, 30))
  assert.deepEqual(nextBand(rules), band(31, 100))
  assert.deepEqual(nextBand([rule(band(0, 0)), rule(band(2, 99))]), band(1, 1))
  assert.equal(nextBand([rule(band(0, 100))]), undefined)
  for (const invalid of [band(-1, 1), band(45, 44), band(99, 101), band(40.5, 50), band(30, 40), { kind: "low" }, { kind: "test" }])
    assert.equal(accepts(rules, invalid), false)
  assert.equal(accepts(rules, band(100, 100)), true)
  assert.equal(accepts(rules, band(12, 17), 1), true)
})

test("a variant owns its independent image, layout and dimensions without nesting", () => {
  const root = withRules({ height: 50 }, rules)
  const changed = editVariant(root, 1, { ...root, height: 75 }, "picture")
  assert.equal(root.rules[1].design.height, 90)
  assert.deepEqual(changed.rules[1], { condition: band(11, 30), design: { height: 75 }, image: "picture" })
  assert.equal(changed.rules[2], root.rules[2])
  assert.equal(editVariant(changed, -1, { height: 80 }).rules, changed.rules)
  assert.deepEqual(baseOnly(changed), { height: 50 })
  assert.deepEqual(withRules(changed, []), { height: 50 })
})
