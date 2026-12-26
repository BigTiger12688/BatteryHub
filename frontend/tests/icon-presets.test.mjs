import { test } from "node:test"
import assert from "node:assert/strict"
import { starter, meterFaces, symbolFaces } from "../src/IconPresets.ts"

const color = "#cc529a"
const settings = { device_tray_style: "device", dock_size: "large" }
const types = {
  glyph: ["icon"], device: ["icon", "bar"], ring: ["ring"], number: ["shape", "reading"],
  battery: ["shape", "shape", "bar"], classic: ["shape", "shape", "bar"],
}
const make = (pref, dock = false, picture = null, face) =>
  starter({ pref }, settings, dock, color, picture, face)

test("each built-in tray design opens as matching editable layers", () => {
  for (const [style] of [...meterFaces,...symbolFaces]) {
    const { items, width, height } = make({tray_style:style, tray_icon:"keyboard"})
    assert.deepEqual(items.map(l=>l.kind),types[style])
    assert.deepEqual([width,height],[64,64])
    assert(items.every(l=>l.color===color))
    const icon = items.find(l=>l.kind==="icon")
    if (icon) assert.equal(icon.icon,"keyboard")
  }
  const [mark, bar] = make({}).items
  assert.equal(mark.iconFit,"wide")
  assert.equal(mark.tone,"foreground")
  assert.equal(bar.tone,"adaptive")
  assert.equal(bar.trackAuto,true)
  assert.equal(bar.warning,true)
  assert.equal(bar.y - (mark.y + mark.h),8)
  const [plate, value] = make({tray_style:"number"}).items
  assert.equal(plate.warning, true)
  assert.equal(value.tone, "contrast")
  assert(!value.warning && !value.percent)
  const [only] = make({tray_style:"glyph"}).items
  assert.equal(only.warning,true)
  assert.equal(only.icon,null)
})

test("taskbar templates keep size, text, and symbol independent across all presets", () => {
  for (const [style] of [...meterFaces,...symbolFaces]) {
    for (const [scale,height] of [["compact",26],["normal",34],["large",42]]) {
      for (const [label,extra] of [["icon",[]],["value",["reading"]],["name",["name","reading"]]]) {
        const {items,width,height:h} = make({
          dock_style:style, dock_size:scale, dock_label:label, tray_icon:"gamepad", dock_icon:"mouse",
        },true)
        assert.equal(h,height)
        assert(width<=320 && width>=24)
        if (!extra.length) assert.equal(width,height)
        assert.deepEqual(items.map(l=>l.kind),[...types[style],...extra])
        assert.equal(new Set(items.map(l=>l.id)).size,items.length)
        for (const l of items) {
          if (l.kind==="icon") assert.equal(l.icon,"mouse")
          assert([l.x,l.y,l.w,l.h,l.size,l.radius].every(Number.isInteger))
          assert(l.w>0 && l.h>0 && l.size>0)
          assert(l.x>=0 && l.y>=0 && l.x+l.w<=width && l.y+l.h<=h)
        }
        if (extra.length) assert.equal(items.at(-1).percent,true)
      }
    }
  }
  assert.equal(make({},true).height,42)
})

test("loading a different starting design does not modify the old drawing or imported image", () => {
  const pref = { tray_style:"battery", tray_layout:{items:[]}, tray_icon:"microphone" }
  const before = structuredClone(pref)
  assert.deepEqual(make(pref,false,"picture").items.map(l=>l.kind),["image"])
  const original = make(pref)
  const trial = make(pref)
  trial.items[0].geometry.width = 7
  assert.equal(original.items[0].geometry.width,5)
  const replacement = make(pref,false,"picture","glyph")
  assert.equal(replacement.items[0].kind,"icon")
  assert.equal(replacement.items[0].icon,"microphone")
  assert.deepEqual(pref,before)
})
