import assert from "node:assert/strict"
import { test } from "node:test"
import { applyContour, contours, selectedContour } from "../src/StudioContours.ts"
import { builtInCard, cardSpot, readLayouts, template, writeLayouts } from "../src/CardStudioLayout.ts"

test("rounded layouts use the rectangle control and the radius slider", () => {
  const original = template("overview")
  const choices = contours("overview", original)
  assert.deepEqual(choices.filter(c => !c.outline).map(c => c.id), ["rectangle", "pill", "image"])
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

test("legacy hand-edited polygons survive save and editing without being mistaken for an image", () => {
  const original = template("tray")
  const options = contours("tray", original)
  const ticket = options.find(c => c.id === "ticket")
  const edited = applyContour(original, ticket)
  edited.outline[0][0]++
  const legacy = readLayouts(writeLayouts({tray: {...edited, ink:"#333333"}})).tray
  assert.deepEqual(legacy.outline, edited.outline)
  assert.equal(legacy.ink, "#333333")
  assert.equal(selectedContour(legacy, options), undefined)
  assert.equal(original.outline, undefined)
  assert.equal(selectedContour(applyContour(original, ticket), contours("tray", original)), "ticket")
  assert.equal(options.some(c => c.id === "custom"), false)
  assert.equal(applyContour(legacy, options.at(-1)), legacy)
})

test("the image slot waits for a valid selection and switching presets releases only the active mask", () => {
  const mask = {media:{id:"a".repeat(64),mime:"image/png"},background:true,removeMatte:true}
  const backgroundImage = {id:"b".repeat(64),mime:"image/webp"}
  for (const target of ["overview","tray","hover"]) {
    const base = template(target)
    const options = contours(target, base)
    assert.deepEqual(options.at(-1), {id:"image",title:"图片轮廓"})
    assert.equal(applyContour(base, options.at(-1)), base)
    const saved = {...base, mask, backgroundImage, rules:[{condition:{kind:"full"},design:{...base,mask}}]}
    assert.equal(selectedContour(saved, options), "image")
    for (const opt of options.slice(0,-1)) {
      const next = applyContour(saved, opt)
      assert.equal(selectedContour(next, options), opt.id)
      assert.equal(next.mask, undefined)
      assert.equal(next.backgroundImage, backgroundImage)
      const restored = readLayouts(writeLayouts({[target]:next}))[target]
      assert.deepEqual(restored.backgroundImage, backgroundImage)
      assert.equal(selectedContour(restored, options), opt.id)
      assert.equal(next.rules[0].design.mask, mask)
    }
    assert.equal(saved.mask, mask)
  }
})
