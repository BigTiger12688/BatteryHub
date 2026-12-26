import { test } from "node:test"
import assert from "node:assert/strict"
import { palettePatch, palettes, selectedPalette } from "../src/palettes.ts"
import pixelDevices from "../src/PixelDevices.json" with { type: "json" }
import { deviceSymbol } from "../src/deviceSymbols.ts"

test("each device has a distinct 16 by 16 pixel drawing shared with native badges", () => {
  assert.equal(Object.keys(pixelDevices).length,10)
  assert.equal(new Set(Object.values(pixelDevices).map(rows=>rows.join(""))).size,10)
  for (const [key, rows] of Object.entries(pixelDevices)) {
    assert.equal(deviceSymbol(key),key)
    assert.equal(rows.length,16)
    for (const row of rows) assert.match(row,/^[#.ao@+]{16}$/)
  }
})

function luminance(hex) {
  const channels = hex.slice(1).match(/../g).map(pair => Number.parseInt(pair, 16) / 255)
  const [r, g, b] = channels.map(v => v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4)
  return .2126 * r + .7152 * g + .0722 * b
}

test("50 distinct palettes have readable content and action labels", () => {
  assert.equal(palettes.length, 50)
  assert.equal(palettes.filter(p => p.dark).length, 25)
  assert.equal(new Set(palettes.map(p => p.id)).size, 50)
  assert.equal(new Set(palettes.map(p => p.zh)).size, 50)
  assert.equal(new Set(palettes.map(p => p.accent)).size, 50)
  for (const p of palettes) {
    const base = luminance(p.background) + .05
    for (const color of [p.foreground, p.accent]) {
      const ink = luminance(color) + .05
      assert.ok((p.dark ? ink / base : base / ink) >= 4.5, p.name)
    }
  }
})

test("pixel themes add five independent motifs to each mode", () => {
  const pixels = palettes.filter(p => p.pixel)
  assert.equal(pixels.length,10)
  assert.equal(pixels.filter(p => p.dark).length,5)
  assert.equal(new Set(pixels.map(p => p.pixel.sprite)).size,10)
  assert.equal(palettes.filter(p => !p.pixel).length,40)
})

test("choosing any theme pins its brightness even when the OS currently matches", () => {
  for (const palette of palettes) {
    const { id, dark } = palette
    const key = dark ? "theme_dark" : "theme_light"
    assert.deepEqual(palettePatch(id), { [key]: id, dark })
    const saved = { dark: null, ...palettePatch(id) }
    assert.equal(selectedPalette(saved, saved.dark ?? !dark), palette)
    assert.equal(selectedPalette({ [key]: id }, dark), palette)
  }
})

test("missing, unknown and wrong-mode IDs fall back without injecting CSS", () => {
  for (const settings of [undefined, {}, { theme_dark: "mint", theme_light: "ocean" },
    { theme_dark: "none", theme_light: "var(--accent)" }]) {
    assert.equal(selectedPalette(settings, false).id, "snow")
    assert.equal(selectedPalette(settings, true).id, "onyx")
  }
  assert.deepEqual(palettePatch("bad"), {})
})
