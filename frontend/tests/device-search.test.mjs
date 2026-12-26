import assert from "node:assert/strict"
import { test } from "node:test"
import { deviceMatcher } from "../src/deviceMatcher.ts"

const keyboard = { title: "我的键盘", name: "Keychron K8 Max", kind: "keyboard", via: "Bluetooth" }
const zh = s => s
const tw = s => ({"蓝牙":"藍牙", "键盘":"鍵盤", "鼠标":"滑鼠"}[s] ?? s)

test("search finds a localized type, alias, original model, radio and duplicate label together", () => {
  const board = { ...keyboard, title: "Desk" }
  assert(deviceMatcher("  藍牙鍵盤  Ｋ８ desk #２ ",tw)(board,"#2 · Desk"))
  assert(!deviceMatcher("蓝牙键盘 #1",zh)(board,"#2 · Desk"))
  assert(deviceMatcher("keyboard BT",zh)(board))
  assert(deviceMatcher("    ",tw)(board))
})

test("hardware types stay searchable without matching unrelated artwork or cable names", () => {
  const mouse={ ...keyboard, title: "M1", name: "M1", kind: "mouse", via: "USB cable", icon:"headset" }
  assert(deviceMatcher("滑鼠",tw)(mouse))
  assert(!deviceMatcher("蓝牙",zh)(mouse))
  assert(!deviceMatcher("耳机",zh)(mouse))
  assert(deviceMatcher("蓝牙 麦克风",zh)({ ...mouse, kind:"mic", via:"BLE" }))
  assert(deviceMatcher("耳机",zh)({ ...mouse, kind:"other" }))
})
