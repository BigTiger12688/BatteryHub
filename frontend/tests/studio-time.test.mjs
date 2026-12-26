import assert from "node:assert/strict"
import test from "node:test"
import { createTicker, localDateTime, minute, parseDeadline, remainingTime, restart,
  sandRemaining, second } from "../src/StudioTiming.ts"

test("countdown never wraps at midnight or becomes negative after sleep", () => {
  for (const [offset, label] of [[-1,"00:00:00"],[0,"00:00:00"],[1,"00:00:01"],[59_001,"00:01:00"],
    [60_000,"00:01:00"],[3_600_000,"01:00:00"],[360_001_000,"100:00:01"]]) {
    assert.equal(remainingTime(1_000_000 + offset, 1_000_000), label)
  }
})

test("hourglass and restart use the original duration, even after expiry", () => {
  for (const [now, ratio] of [[10,1],[100,1],[125,.75],[150,.5],[175,.25],[200,0],[201,0]]) {
    assert.equal(sandRemaining(100, 200, now), ratio)
  }
  assert.equal(sandRemaining(100, 100, 100), 0)
  assert.deepEqual(restart(60_000,180_000,999_002),{ started:999_000, deadline:1_119_000 })
  assert.deepEqual(restart(undefined,0,999_002),{ started:999_000, deadline:4_599_000 })
  assert.equal(restart(0,253402300799999,999_002).deadline,253402300799999)
})

test("local date and time round trip without a UTC shift or silent date rollover", () => {
  const when = new Date(2028,1,29,17,1,7).getTime()
  assert.equal(localDateTime(when),"2028-02-29T17:01:07")
  assert.equal(parseDeadline("2028-02-29T17:01:07"),when)
  assert.equal(parseDeadline("2028-02-29T17:01"),when-7000)
  for (const bad of ["", "2027-02-29T17:01", "2028-01-01T24:00", "2028-02-29T17:01:07Z"]) {
    assert.equal(parseDeadline(bad),undefined)
  }
})

function fakeHost() {
  let now = 1_200, hidden = false, refresh, seq = 0
  const pending = new Map()
  return {
    ticker: createTicker({
      now: () => now, hidden: () => hidden,
      schedule(fn, ms) {
        assert.equal(pending.size,0, "only one timer may be active")
        pending.set(++seq,{fn, at: now + ms})
        return seq
      },
      cancel(id) { assert.ok(pending.delete(id)) },
      listen(fn) {
        assert.equal(refresh, undefined)
        refresh = fn
        return () => { refresh = undefined }
      },
    }),
    get next() { return pending.values().next().value?.at },
    get watching() { return !!refresh },
    visibility(at, hide) { now = at; hidden = hide; refresh() },
    fire(at) {
      const [id, timer] = pending.entries().next().value
      pending.delete(id)
      now = at
      timer.fn()
    },
  }
}

test("many cards share one timer, expire on the deadline and return to minute ticks", () => {
  const host = fakeHost()
  const remove = host.ticker.subscribe(minute,Infinity,()=>{})
  assert.equal(host.next,60_000)
  const timers = Array.from({length:120},()=>host.ticker.subscribe(second,2_901,()=>{}))
  assert.equal(host.next,2_000)
  host.fire(2_013)
  assert.equal(host.next,2_901)
  host.fire(2_904)
  assert.equal(host.next,60_000)
  host.fire(86_400_300)
  assert.equal(host.next,86_460_000)
  remove()
  assert.equal(host.next,undefined)
  timers.forEach(off=>off())
  assert.equal(host.watching,false)
})

test("hidden WebView stops ticking and resumes against wall time without replaying missed ticks", () => {
  const host = fakeHost()
  const readings = []
  const remove = host.ticker.subscribe(second,9_000,()=>readings.push(host.ticker.read()))
  host.visibility(1_250,true)
  assert.equal(host.next,undefined)
  host.visibility(80_000,false)
  assert.deepEqual(readings,[80_000])
  assert.equal(host.next,undefined)
  host.visibility(4_500,false)
  assert.equal(host.next,5_000)
  host.fire(5_060)
  assert.equal(host.next,6_000)
  remove()
  assert.equal(host.next,undefined)
  assert.equal(host.watching,false)
})
