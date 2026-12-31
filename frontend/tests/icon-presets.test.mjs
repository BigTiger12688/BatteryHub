import { test } from "node:test"
import assert from "node:assert/strict"
import { designNames } from "../src/designNames.ts"
import { dockAppearance, readIconDesign, denseGauge, fitToCanvas, fresh, rotatePresetBar, starter, meterFaces, symbolFaces, trackOpacity } from "../src/IconPresets.ts"

const color = "#cc529a"
const settings = { device_tray_style: "device", dock_size: "large" }
const types = {
  glyph: ["icon"], halo: ["ring", "icon"], device: ["icon", "bar"], ring: ["ring"], number: ["shape", "reading"],
  battery: ["shape", "shape", "bar"], classic: ["shape", "shape", "bar"],
}
const make = (pref, dock = false, picture = null, face) =>
  starter({ pref }, settings, dock, color, picture, face)

test("per-device tray defaults to a halo without overriding existing bar designs", () => {
  const layers = (pref, s) => starter({ pref }, s, false, color, null).items.map(item => item.kind)
  assert.deepEqual(layers({}, {}), types.halo)
  assert.deepEqual(layers({}, settings), types.device)
  assert.deepEqual(layers({tray_style:"device"}, {device_tray_style:"halo"}), types.device)
})

test("same-model editor targets remain distinguishable without changing aliases or exposing device identifiers", () => {
  const devices = [
    {title:"Board",via:"BLE",key:"private-b"},
    {title:"BOARD",via:"USB",key:"private-a"},
    {title:"Mouse",via:"USB",key:"private-c"},
  ]
  const labels = designNames(devices)
  assert.equal(labels.get("private-b"),"#2 · BLE · Board")
  assert.equal(labels.get("private-a"),"#1 · USB · BOARD")
  assert.equal(labels.get("private-c"),"Mouse")
  assert.deepEqual(labels,designNames(devices.toReversed()))
  assert.deepEqual(devices.map(d=>d.title),["Board","BOARD","Mouse"])
})

test("legacy gauge inspector reflects the rendered track without mutating saved layers", () => {
  for (const style of ["device", "halo", "ring"]) {
    const layout = make({tray_style:style})
    const gauge = layout.items.find(i=>i.kind==="bar" || i.kind==="ring")
    delete gauge.trackOpacity
    const saved = structuredClone(layout)
    assert.equal(trackOpacity(layout,gauge), style==="ring"?100:25)
    assert.equal(trackOpacity(layout,{...gauge,trackOpacity:0}),0)
    assert.equal(trackOpacity(layout,{...gauge,trackOpacity:100}),100)
    assert.equal(trackOpacity(layout,{...gauge,trackAuto:false}),100)
    assert.equal(trackOpacity(layout,{...gauge,gauge:{...gauge.gauge,segments:2}}),100)
    assert.deepEqual(layout,saved)
  }
})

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
  assert.equal(bar.trackOpacity,25)
  assert.equal(make({tray_style:'halo'}).items[0].trackOpacity,25)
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

test("switching a stock rail to vertical keeps the device legible at every taskbar size", () => {
  for (const scale of [null, "compact", "normal", "large"]) {
    const layout = make({ dock_style:"device", dock_size:scale, dock_label:"name" }, !!scale)
    const [original, bar] = layout.items
    const before = structuredClone(layout)
    const vertical = rotatePresetBar(layout, bar, { ...bar.gauge, vertical:true, segments:6 }, !!scale)
    const [icon, rail, ...rest] = vertical.items
    assert(rail.x > icon.x + icon.w)
    assert(rail.x + rail.w <= layout.height && rail.y + rail.h <= layout.height)
    assert.equal(rail.gauge.segments,6)
    assert.deepEqual(rest,layout.items.slice(2))
    assert.deepEqual(layout,before)
    const back = rotatePresetBar(vertical, rail, bar.gauge, !!scale)
    assert.deepEqual(back,layout)
    original.y++
    assert.equal(rotatePresetBar(layout,bar,rail.gauge,!!scale),undefined)
    original.y--
    bar.x++
    assert.equal(rotatePresetBar(layout,bar,rail.gauge,!!scale),undefined)
  }
})

test("a primary tray mark uses the whole slot, and fitting a layer respects proportions and rail thickness", () => {
  const layout = make({})
  for (const kind of ["icon","ring","image"]) {
    const item = fresh({...layout,items:[]}, kind, false, color)
    assert.deepEqual([item.x,item.y,item.w,item.h],[0,0,64,64])
    assert.deepEqual(fitToCanvas(layout,item),item)
  }
  const bar = layout.items[1]
  assert.deepEqual(fitToCanvas(layout,bar),{...bar,x:0,w:64})
  const shape = fresh(layout,"shape",false,color,{w:20,h:10})
  assert.deepEqual(fitToCanvas(layout,shape),{...shape,x:0,y:16,w:64,h:32})
  const value = fresh(layout,"reading",false,color,{fitText:false,size:7})
  assert.deepEqual(fitToCanvas(layout,value),{...value,x:0,y:0,w:64,h:64,fitText:true,size:64})
  const vertical = rotatePresetBar(layout,bar,{...bar.gauge,vertical:true},false).items[1]
  assert.deepEqual(fitToCanvas(layout,vertical),{...vertical,y:0,h:64})
  for (const l of [bar,vertical,make({tray_style:"ring"}).items[0]]) {
    assert(!denseGauge(l))
    assert(!denseGauge({...l,gauge:{...l.gauge,segments:4,gap:25}}))
    assert(denseGauge({...l,gauge:{...l.gauge,segments:30,gap:20}}))
  }
})

test("shared taskbar styles and their editor agree without changing separate artwork", () => {
  for (const style of Object.keys(types)) {
    const shared = { dock_default_style:style, dock_default_color:color }
    const layout = readIconDesign({pref:{}},shared,true,true).layout
    const label = style==="number" || style==="halo" ? [] : ["reading"]
    assert.deepEqual(layout.items.map(i=>i.kind), [...types[style], ...label])
    assert.equal(dockAppearance(shared).color,color)
    assert.equal(dockAppearance(shared,{dock_label:"name"}).label,"name")
    assert.deepEqual(dockAppearance(shared,{dock_style:"glyph"}),dockAppearance({},{dock_style:"glyph"}))
    assert.equal(dockAppearance(shared,{dock_image:"user"}).style,"glyph")
  }
  assert.equal(dockAppearance({dock_halo:true}).style,"halo")
  assert.equal(dockAppearance({}).themed,true)
  assert.equal(dockAppearance({}).style,"inline")
  for (const label of ["icon","name","value"]) {
    const layers = readIconDesign({pref:{dock_label:label}}, {}, true).layout.items
    assert.deepEqual(layers.map(i=>i.kind), label==="icon" ? ["icon"] :
      label==="name" ? ["icon","name","reading","bar"] : ["icon","reading","bar"])
    if (label!=="icon") assert.equal(layers.at(-1).x,layers.at(-2).x)
  }
})

test("taskbar defaults preserve explicit presets and custom canvas sizes", () => {
  const globals = { ...settings, dock_halo: true, dock_icon_size: 23,
    dock_ring_symbol: 85, dock_ring_weight: 140, dock_ring_track: 42 }
  const build = pref => starter({ pref }, globals, true, color, null)
  const design = build({})
  for (let diameter = 16; diameter <= 40; diameter++) {
    const small = starter({pref:{}},{...globals,dock_icon_size:diameter},true,color,null)
    assert.ok(small.width >= 24 && small.height <= 48)
    assert.equal(small.items[0].w,diameter)
  }
  assert.deepEqual([design.width,design.height], [29,29])
  assert.deepEqual(design.items.map(i=>i.kind), ["ring","icon"])
  assert.equal(design.items[0].trackOpacity, 42)
  assert.equal(design.items[0].size, 4)
  for(const width of [undefined,3,4,6,10]) {
    const config = {dock_default_style:"halo",dock_icon_size:32,dock_ring_width:width}
    const items = starter({pref:{}},config,true,color,null).items
    assert.equal(items[0].size, Math.round((width ?? 4) / 2))
    assert.equal(items[1].warning,true)
  }
  assert.equal(make({tray_style:"halo"}).items[0].size, 4)
  assert.equal(starter({pref:{tray_style:"halo"}},{...globals,tray_ring_width:7},false,color,null).items[0].size, 7)
  assert.ok(design.items[1].w < 16)
  assert.equal(build({dock_size:"large"}).height,42)
  assert.deepEqual(build({dock_style:"device"}).items.map(i=>i.kind), ["icon","bar","reading"])
  assert.equal(build({dock_label:"value"}).items.at(-1).kind, "reading")
  assert.deepEqual(starter({pref:{}},globals,false,color,null),make({}))
})

test("inline taskbar starts with the native symbol, gap, reading and rail sizes", () => {
  for (const [dock_size,mark,font] of [["compact",17,13],["normal",21,14],["large",25,15]]) {
    const layout = starter({pref:{}},{dock_size},true,color,null,"inline")
    const [icon,reading,bar] = layout.items
    assert.deepEqual([icon.w,reading.x,reading.size,bar.h],[mark,mark+6,font,2])
    assert.equal(bar.x,reading.x)
  }
  assert.equal(starter({pref:{}},{dock_icon_size:28},true,color,null,"inline").items[0].w,28)
})
