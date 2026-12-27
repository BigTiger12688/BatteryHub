import assert from "node:assert/strict"
import { test } from "node:test"
import { deviceMatcher } from "../src/deviceMatcher.ts"
import { librarySearch, layoutHint } from "../src/librarySearch.ts"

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

const receiver = { id: "auto:test", name: "Test receiver", engine: "HID", product: "auto:test",
  vendorScope: { vid:"3A51", layout: { page:0xffff, usage:2, sizes:[[2,65,4096]] } } }

test("full hardware IDs distinguish exact rules from similarly named products and vendor scopes", () => {
  const item = {id: "rule-A", product: "3A51:3020", name: "Receiver", engine: "HID"}
  for (const text of ["3A51:3020", "3a513020", "3A51-3020", "３Ａ５１：３０２０",
    " 0x3a51 : 0x3020 ", "VID_3A51&PID_3020", "USB\\VID_3A51&PID_3020&MI_01"]) {
    const query = librarySearch(text)
    assert.equal(query.product, "3A51:3020", text)
    assert(query.personal("name", item.product))
    assert(query.direct(item))
    assert(query.direct({...item, product:"serial",serialModels:["3A51:3020 Receiver"]}))
    assert(!query.direct(receiver))
    assert(!query.direct({...item,product:"3A51:3021",name:"Like 3A51:3020"}, "3A51:3020"))
    assert(!query.personal("3A51:3020","3A51:3021"))
    assert(query.related(receiver))
    assert(!query.related({...receiver,vendorScope:{vid:"3A51",except:["3A51:3020"]}}))
    assert(!query.related({...receiver,vendorScope:{vid:"FFFF"}}))
  }
})

test("partial input, unrelated text and reserved IDs never select a vendor fallback", () => {
  for (const text of ["", "3a51", "3a51:302", "3a51:0000", "3a51:FFFF", "3a51:30200",
    "3A51:3020 3A51:3021", "VID_3A51&PID_30200", "Test receiver"]) {
    assert(!librarySearch(text).related(receiver), text)
  }
  assert(librarySearch("3a51").direct(receiver))
  assert(librarySearch("receiver").direct(receiver))
  assert(librarySearch("key").direct(receiver,"Keychron"))
  assert(librarySearch("3a51302").serial("3A51:3020 Mouse"))
  assert(librarySearch("#48").direct({...receiver,issue:48}))
  assert.equal(layoutHint(receiver.vendorScope), "FFFF:0002 · Feature 65–4096 B")
  assert.equal(layoutHint({layout:{interface:0, sizes:[[0,32,32],[1,32,32]]}}), "IF 0 · Input 32 B · Output 32 B")
  assert.equal(layoutHint(), "")
})
