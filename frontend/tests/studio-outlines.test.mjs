import assert from "node:assert/strict"
import { test } from "node:test"
import { applyContour, contours, selectedContour } from "../src/StudioContours.ts"
import { builtInCard, cardSpot, readLayouts, template, writeLayouts } from "../src/CardStudioLayout.ts"

test("rounded layouts use the rectangle control and the radius slider", () => {
  const original = template("overview")
  const choices = contours("overview", original)
  assert.equal(choices.filter(c => !c.outline).length, 2)
  for (const radius of [0, 8, 12, 16, 24, 139])
    assert.equal(selectedContour({ ...original, radius }, choices), "rectangle")
  const pill = applyContour(original, choices.find(c => c.id === "pill"))
  assert.equal(selectedContour(pill, choices), "pill")
  const square = applyContour(pill, choices.find(c => c.id === "rectangle"))
  assert.equal(square.radius, 0)
  assert.equal(square.outline, undefined)
})

const settings = { record: true, hover_runtime: true, card_runtime: true, hover_percent: true }
for (const target of ["overview", "tray", "hover"]) {
  test(target + " presets preserve default contents and round-trip without preset metadata", () => {
    for (const original of [
      template(target),
      builtInCard(target, settings, { batteries: [{}] }),
      builtInCard(target, settings, { millivolts: 4100 }, true),
    ]) {
      const choices = contours(target, original)
      for (const option of choices.filter(c => c.outline)) {
        const next = applyContour(original, option)
        assert.equal(next.items, original.items)
        const saved = readLayouts(writeLayouts({ [target]: next }))[target]
        assert.deepEqual(saved.outline, next.outline, option.id)
        assert.equal(selectedContour(saved, contours(target, saved)), option.id)
        for (const item of original.items) {
          assert.equal(cardSpot(saved, target, item, []), item, option.id + " clipped " + item.kind)
        }
      }
    }
  })
}

test("dragging a vertex creates a custom outline without mutating presets or earlier history", () => {
  const original = template("tray")
  const options = contours("tray", original)
  const ticket = options.find(c => c.id === "ticket")
  const edited = applyContour(original, ticket)
  edited.outline[0][0]++
  assert.equal(selectedContour(edited, options), "custom")
  assert.equal(original.outline, undefined)
  assert.equal(selectedContour(applyContour(original, ticket), contours("tray", original)), "ticket")
  assert.equal(options.find(c => c.id === "custom").outline.length, 8)
})
