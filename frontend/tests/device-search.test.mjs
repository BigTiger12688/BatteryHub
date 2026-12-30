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

const shared = { id: "1D57:FA60", product: "1D57:FA60", name: "Wireless mouse", engine: "HID",
  searchNames: ["Inphic IN6", "Delux M900 Pro", "Attack Shark X11"] }

test("mixed scripts, aliases, separators and model tokens find the matching receiver name", () => {
  for (const term of ["IN-6 Inphic", "英菲克ＩＮ６", "  英菲克   in6 ", "1D57:FA60 英菲克",
    "英菲克 VID_1D57&PID_FA60", "IN6 0x1D57 : 0xFA60", "1d57-fa60 Inphic"]) {
    const search = librarySearch(term)
    assert(search.direct(shared), term)
    assert.deepEqual(search.labels(shared, shared.name), ["Inphic IN6"], term)
    assert(!search.related(receiver))
  }
  assert.deepEqual(librarySearch("多彩 M900Pro").labels(shared, shared.name), ["Delux M900 Pro"])
  assert.deepEqual(librarySearch("攻击鲨 X11").labels(shared, shared.name), ["Attack Shark X11"])
  assert(!librarySearch("英菲克 M900").direct(shared))
  assert(!librarySearch("多彩 IN6").direct(shared))
  assert(!librarySearch("英菲克 VID_1D57&PID_FA61").direct(shared))
  assert(!librarySearch("1D57:FA60 1D57:FA61").direct(shared))
  assert(!librarySearch("1D57:FA61 Inphic").direct({...shared, name: "1D57:FA61 Inphic"}))
  assert.deepEqual(librarySearch("IN6").labels(shared, "Inphic IN6"), [])
})

test("model search preserves product suffixes, personal links and edited names", () => {
  for (const [term, name] of [
    ["VGN F2 master+", "VGN Dragonfly F2 Master+"], ["VGN蜻蜓F2", "VGN Dragonfly F2 Master+"],
    ["羅技 GPRO", "Logitech G PRO X"], ["logi g-pro x", "羅技 G PRO X"],
    ["雷蛇毒蝰v3", "Razer Viper V3 Pro"], ["雷柏VT1", "Rapoo Gaming VT1"],
    ["飞智冰原狼4", "Flydigi Direwolf 4 · Space Station"], ["飛智 Direwolf4", "Flydigi Direwolf 4"],
    ["华硕TX75", "ASUS TX75 Analog"], ["JZ M5", "JZ M5"],
    ["迈从 a7", "MCHOSE A7 V3 Ultra+"], ["华硕 azoth", "ROG Azoth 96 HE"],
    ["赛睿 Arctis", "SteelSeries Arctis 7"], ["漫步者 G5", "HECATE G5 Max"],
    ["猛玛 LarkA2", "Hollyland LARK A2"], ["8bitdo Pro", "八位堂 Pro 2"],
    ["机械师L8Max", "Machenike L8 Max"], ["华硕Azoth", "ROG Azoth Extreme"],
    ["VXE R1 SE+", "VXE R1 SE Plus"], ["VXE R1 SE Plus", "VXE R1 SE+"],
    ["阿斯盾G03", "AUSDOM G03 Pro"], ["黑爵AK820", "AJAZZ AK820 Pro"],
    ["血手幽灵 R36", "Bloody R36 Ultra"], ["双飞燕 R36", "Bloody R36 Ultra"],
    ["珂芝 k75", "KZZI K75"], ["联想拯救者 M6X", "Legion M6X SE"],
    ["HHL ProGCC", "HandHeld Legend ProGCC"], ["VK M3", "Valkyrie M3"],
  ]) {
    const query = librarySearch(term)
    assert(query.direct({...receiver, name}), term)
    assert(query.direct({...receiver, baseName:name}), term)
    assert(query.direct(receiver, name), term)
    assert(query.personal(name, "1234:ABCD"), term)
  }
  assert(!librarySearch("VGN F2 Master+").direct({...receiver,name:"VGN F2 Master"}))
  assert(librarySearch("英菲克").personal("My alias", "1D57:FA60", shared))
  assert(!librarySearch("英菲克").personal("My alias", "1D57:FA61", shared))
  assert(!librarySearch("英菲克").personal("My alias", "1D57:FA60"))
  const serial = {...receiver, serialModels:["373B:11CB ATK Keyboard", "3206:0861 ATK Mouse"]}
  assert(librarySearch("ATK 373B:11CB").direct(serial))
  assert(!librarySearch("mouse 373B:11CB").direct(serial))
})

test("show the matching original model when a personal or live name replaces it", () => {
  const baseName = "Machenike L8 Max"
  const edited = { ...receiver, name: "My device", baseName }
  const lookup = librarySearch("機械師L8Max")
  assert(lookup.direct(edited))
  assert.deepEqual(lookup.labels(edited, "My device"), [baseName])
  assert.deepEqual(lookup.labels({ ...receiver, name: baseName }, "Live name"), [baseName])
  assert.deepEqual(lookup.labels(edited, baseName), [])
  assert.deepEqual(librarySearch("").labels(edited, "My device"), [])
})

test("a system provider matches only the specific device behind a product ID", () => {
  const hardwareModels = ["2DC8:2072 8BitDo Ultimate 3 Controller for Xbox", "3537:1015 GameSir Cyclone Pro"]
  const group = {id:"xbox", product:"Windows", engine:"Windows", name:"Xbox controller", hardwareModels}
  for (const query of ["2DC8:2072", "VID_2dc8&PID_2072", "八位堂 Ultimate 3", "2dc8-2072 8bitdo"]) {
    const search = librarySearch(query)
    assert(search.direct(group), query)
    assert.deepEqual(search.matchingModels(group), [hardwareModels[0]])
  }
  assert(!librarySearch("gamesir 2DC8:2072").direct(group))
  assert(!librarySearch("8bitdo cyclone").direct(group))
  assert(!librarySearch("8bitdo 7").direct(group))
  assert(!librarySearch("ATK 7").direct({...group,serialModels:["373B:11CB ATK keyboard"]}))
  assert(librarySearch("8bitdo ultimate 3").rank(group) < librarySearch("8bitdo ultimate 3")
    .rank({...group,hardwareModels:["2DC8:3050 8BitDo Ultimate 30"]}))
})

test("an audio model in the search index remains separate from hardware IDs", () => {
  const group = {id:"huawei", product:"Windows", engine:"Windows", name:"HUAWEI FreeBuds", searchNames:["huawei freebuds 6"]}
  const lookup = librarySearch("华为FreeBuds6")
  assert(lookup.direct(group))
  assert.deepEqual(lookup.labels(group,group.name),group.searchNames)
  assert(!librarySearch("1234:5678").direct(group))
})

test("model digits cannot be supplied by the receiver ID, revision, or issue number", () => {
  const rule = {...shared, name:"SteelSeries · 1038:1777", product:"1038:1777", id:"1038:1777",
    release:"0007", issue:7, searchNames:["SteelSeries Arctis Nova 3"]}
  assert(!librarySearch("赛睿 Arctis 7").direct(rule))
  assert(!librarySearch("赛睿 7").direct(rule))
  assert(librarySearch("赛睿 Arctis 3").direct(rule))
  assert(librarySearch("赛睿 10381777").direct(rule))
  assert(librarySearch("赛睿 #7").direct(rule))
  assert(!librarySearch("赛睿 10381778").direct(rule))
  assert(!librarySearch("-").direct(rule))
})

test("a complete model ranks above its numbered extensions, including within one receiver", () => {
  const pro = { ...shared, searchNames: ["Rapoo VT10", "Rapoo Gaming VT11"] }
  const exact = { ...shared, searchNames: [...pro.searchNames, "Rapoo VT1"] }
  for (const input of ["雷柏VT1", "Rapoo vt1", "VT1", "VT1 雷柏"]) {
    const search = librarySearch(input)
    assert(search.direct(pro))
    assert(search.rank(exact) < search.rank(pro), input)
    assert.equal(search.labels(exact, exact.name)[0], "Rapoo VT1")
    assert.equal(search.rank(pro, "Rapoo VT1"), search.rank(exact))
    assert(search.rank(exact) < search.rank(pro), input)
  }
  assert.equal(librarySearch(shared.product).rank(exact), 0)
})

test("catalog titles with more than one brand do not mix their respective models", () => {
  const rule = { ...shared, name: "Redragon M916 / Machenike L7 Air 4K", searchNames: [] }
  assert(librarySearch("红龙M916").direct(rule))
  assert(librarySearch("机械师L7").direct(rule))
  assert(!librarySearch("红龙 L7").direct(rule))
  assert(!librarySearch("机械师 M916").direct(rule))
  assert(librarySearch(rule.name).direct(rule))
  assert(librarySearch("索尼 H7").direct({ ...rule, name: "Sony INZONE H9 / H7" }))
  assert(librarySearch("ATK NK").direct({ ...rule, name: "ATK / VXE NK mouse" }))
})
