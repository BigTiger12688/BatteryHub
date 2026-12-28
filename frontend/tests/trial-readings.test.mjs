import assert from "node:assert/strict"
import { after, test } from "node:test"
import { fileURLToPath } from "node:url"
import { createElement } from "react"
import { renderToStaticMarkup } from "react-dom/server"
import { createServer } from "vite"

// Use the app's TSX modules without a browser, IPC or a USB device.
const server = await createServer({
  root: fileURLToPath(new URL("../", import.meta.url)), configFile: false,
  server: { middlewareMode: true, hmr: false, watch: null }, optimizeDeps: { noDiscovery: true },
})
after(() => server.close())
const { PartReadings } = await server.ssrLoadModule("/src/MultiEditor.tsx")
const { PartLevels } = await server.ssrLoadModule("/src/ProfileLab.tsx")
const { browserPreview, editParts } = await server.ssrLoadModule("/src/multiProfile.ts")
const { cellSummary, formatCellStatus, trialChargeLabel } = await server.ssrLoadModule("/src/reading.ts")
const { sampleSummary } = await server.ssrLoadModule("/src/DeviceTrial.tsx")
const level = { encoding: "u8", mask: 255, min: 0, max: 100, inverted: false }
const parts = [
  { ...level, name: "Main", offset: 2, status: {
    offset: 3, mask: 0xf0, states: [{ raw: 3, label: "normal" }, { raw: 9, label: "charging" }],
  } },
  { ...level, name: "Spare", offset: 4 },
]
const profile = {
  name: "Test keyboard", kind: "keyboard", intervalSec: 60,
  source: { type: "input", vid: 0x1234, pid: 0x5678, usagePage: 0xff01, usage: 1,
    reportId: 1, length: 5, prefix: [0xaa], batteries: parts },
}

test("trial, preview and history use each battery's status mapping even at 100%", () => {
  for (const [status, label] of [["30", "未充电"], ["90", "充电中"]]) {
    const frame = `01 AA 64 ${status} 58`
    const reading = browserPreview(profile.source, frame)
    const [cell] = reading.batteries
    const props = { kind: profile.kind, cells: reading.batteries }
    const row = renderToStaticMarkup(createElement(PartReadings, { ...props, parts: editParts(parts) }))
    assert.ok(row.includes("100% · " + label))
    assert.doesNotMatch(row, /88% · /)
    assert.ok(renderToStaticMarkup(createElement(PartLevels, { ...props, parts })).includes(label))
    assert.equal(cellSummary(cell, parts[0]), "100% " + label)
    assert.equal(sampleSummary(reading, profile), "Main 100% " + label + " · Spare 88% 在线")
    assert.equal(formatCellStatus(cell), cell.charging ? "充电中" : "在线")
  }
})

test("only configured, reporting batteries can say not charging", () => {
  const bit = { charge: { offset: 7, mask: 1 } }
  const cell = { name: "Main", online: true, percent: 0, charging: false }
  assert.equal(cellSummary(cell, bit, true), "0% · 未充电")
  assert.equal(sampleSummary(cell, { source: bit }), "0% 未充电")
  assert.equal(sampleSummary({ ...cell, charging: true }, { source: bit }), "0% 充电中")
  assert.equal(sampleSummary({ ...cell, level: "Charging", charging: true }, { source: bit }), "充电中")
  assert.equal(sampleSummary({ ...cell, level: "Full", reportedFull: true }, { source: bit }), "已充满")
  assert.equal(cellSummary(cell, {}, true), "0%")
  const availability = { status: { states: [{ label: "normal" }, { label: "sleeping" }] } }
  assert.equal(cellSummary({ ...cell, status: "normal" }, availability), "0% 在线")
  assert.equal(cellSummary({ ...cell, status: "normal" }, { ...bit, ...availability }), "0% 未充电")
  assert.equal(cellSummary({ ...cell, full: true, percent: 100 }, bit), "100% 已充满")
  assert.equal(cellSummary({ ...cell, inferred_full: true, percent: 100 }, bit), "100% 可能已充满")
  for (const invalid of [{ online: false }, { percent: -1 }, { percent: 101 }, { charging: undefined },
    ...["offline", "sleeping", "unknown", "error"].map(status => ({ status }))]) {
    assert.equal(trialChargeLabel({ ...cell, ...invalid }, bit), undefined)
    assert.doesNotMatch(cellSummary({ ...cell, status: "normal", ...invalid }, parts[0]), /未充电/)
  }
})
