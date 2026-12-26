import test from "node:test"
import assert from "node:assert/strict"
import { motionMode, currentCharge, chargeFrame } from "../src/motionPolicy.ts"

test("motion settings respect system preferences, games and explicit opt-out", () => {
  assert.equal(motionMode(undefined, false, false), "full")
  assert.equal(motionMode("auto", true, false), "reduced")
  assert.equal(motionMode("full", true, false), "full")
  assert.equal(motionMode("full", false, true), "reduced")
  assert.equal(motionMode("reduced", false, false), "reduced")
  assert.equal(motionMode("off", true, true), "off")
})

test("only changes between two live numeric readings are animated", () => {
  const d = { connected: true, live: true, percent: 0, level: "" }
  assert.equal(currentCharge(d), 0)
  assert.equal(currentCharge({...d,percent:100}), 100)
  for (const invalid of [{live:false}, {connected:false}, {percent:-1}, {percent:101}, {cachedAt:0},
    {pendingReading:true}, {level:"Low"}, {holding:true}, {asleep:true}])
    assert.equal(currentCharge({...d,...invalid}), undefined)
})

test("charge changes stop on the measured value without overshoot in both visual styles", () => {
  for (const pixel of [true, false]) for (const [a,b] of [[66,65],[98,0],[0,100],[10,20],[0,0]]) {
    let last = a
    const values = new Set([a])
    for (let t = 0; t <= 600; ++t) {
      const value = chargeFrame(a,b,t,pixel)
      assert(b >= a ? last <= value && value <= b : last >= value && value >= b)
      values.add(value)
      last = value
    }
    assert.equal(last, b)
    if (pixel) assert(values.size <= 9)
  }
})
