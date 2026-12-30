import { test } from "node:test"
import assert from "node:assert/strict"
import { drawing, newRule, transfer, transferCard, transferIcon } from "../src/DesignTransfer.ts"
import { editVariant } from "../src/batteryRules.ts"
import {
  builtInCard, editablePopup, heights, hoverControls, layer, readLayouts, resizePopup, splitCells, template, width, writeLayouts,
} from "../src/CardStudioLayout.ts"
import { iconExample, readIconDesign, starter } from "../src/IconPresets.ts"

const range = { kind:"range", min:0, max:12 }
const charging = { kind:"charging" }

test("split layers keep stable cell identities, formatting and geometry across transfers",()=>{
  for (const [w,h] of [[210,22],[95,126]]) {
    const item = layer("cells",10,12,{w,h,cellView:"value",color:"#224488",bold:true})
    const names = ["Left","Right","Case"]
    const split = splitCells(item,names)
    assert.deepEqual(split.map(l=>l.cell),names)
    assert(!item.cell)
    for(const [i,l] of split.entries()) {
      assert(l.x>=10 && l.y>=12 && l.x+l.w<=10+w && l.y+l.h<=12+h)
      assert(l.bold && l.color===item.color && l.cellView==="value")
      if(i)assert(split[i-1].x+split[i-1].w < l.x || split[i-1].y+split[i-1].h < l.y)
    }
    const layout = {...template("overview"),items:split}
    for (const to of ["overview","tray","hover"]) {
      const copy=transferCard(layout,"overview",to).layout
      const saved=readLayouts(writeLayouts({[to]:copy}))[to]
      assert.deepEqual(saved.items.map(i=>[i.cell,i.cellView]),names.map(k=>[k,"value"]))
    }
  }
  const cells=layer("cells",0,0)
  assert.equal(splitCells(cells,["TX1","TX1"]),undefined)
  assert.equal(splitCells(cells,["A","B\n"]),undefined)
  assert.equal(splitCells({...cells,w:12},["A","B"]),undefined)
  assert.equal(splitCells({...cells,cell:"TX2"},["TX1","TX2"]),undefined)
  const invalid={...template("overview"),items:[{...cells,cell:"b".repeat(97),cellView:"unsupported"}]}
  const loaded=readLayouts(writeLayouts({overview:invalid})).overview.items[0]
  assert(!loaded.cell && !loaded.cellView)
})
const glyph = (dock,face="glyph",img=null) => starter({pref:{dock_style:face,tray_style:face}}, {}, dock,"#4477cc",img)
test("previewing a condition during full copy uses its own battery example",()=>{
  assert.equal(iconExample(range).pct,6)
  assert.equal(iconExample(range,"device",76).pct,12)
  assert.equal(iconExample({kind:"full"}).pct,100)
  assert.equal(iconExample({kind:"offline"}).level,"offline")
  for (const kind of ["sleep","full","charging","unknown"]) assert.equal(iconExample({kind}).level,kind)
  assert.equal(iconExample({kind:"charging"},"sample",37).pct,37)
  assert.equal(iconExample({kind:"low"}).level,"low")
  assert.equal(iconExample(undefined,"device").level,"device")
})

test("pixel themes decompose a stock taskbar icon without restyling custom designs",()=>{
  const read = pref => readIconDesign({pref},{},true,true).layout
  assert(read({}).items[0].pixel)
  assert(read({dock_size:"compact"}).items[0].pixel)
  assert(!read({dock_color:"#ab0012"}).items[0].pixel)
  assert(!read({dock_style:"glyph"}).items[0].pixel)
  const custom=glyph(true)
  assert.equal(read({dock_layout:custom}),custom)
  assert(!custom.items[0].pixel)
  assert(!readIconDesign({pref:{}},{},false,true).layout.items[0].pixel)
})

function inFrame(layout,w) {
  for (const l of layout.items) {
    assert(l.x>=0 && l.w>0 && l.x+l.w<=w,l.kind+" horizontal")
    assert(l.y>=0 && l.h>0 && l.y+l.h<=layout.height,l.kind+" vertical")
  }
}

test("the built-in copy adapts to device readings and display preferences",()=>{
  const settings={card_runtime:true,hover_runtime:true,record:true,hover_percent:false}
  for(const [device,detail] of [[{health:98},"health"],[{millivolts:3912},"voltage"],[{batteries:[{},{}]},"cells"]]){
    for(const target of ["overview","tray","hover"]){
      const base=builtInCard(target,settings,device,true)
      inFrame(base,base.width ?? width[target])
      const saved=readLayouts(writeLayouts({[target]:base}))[target]
      const kinds=saved.items.map(l=>l.kind)
      assert(kinds.includes("runtime"))
      assert(saved.items.find(l=>l.kind==="icon").pixel)
      if(target==="overview")assert(kinds.includes(detail))
      else assert(!kinds.includes("reading"))
    }
  }
})

test("new conditions always start with a detached copy of the default design",()=>{
  const card = template("overview")
  card.items[0].pixel=true
  card.rules=[{condition:range,design:template("tray")}]
  const next = newRule({layout:card},charging)
  assert.equal(next.design.rules,undefined)
  assert.deepEqual(next.design.items,card.items)
  next.design.items[0].pixel=false
  next.design.items.at(-1).gauge.segments=8
  assert.equal(card.items[0].pixel,true)
  assert.notEqual(next.design.items.at(-1).gauge.segments,card.items.at(-1).gauge.segments)
  assert.equal(card.rules.length,1)
})

test("default and conditional pictures travel with their own canvas only",()=>{
  const source = {layout:glyph(false,"glyph","a"), image:"default-picture"}
  source.layout.rules=[{condition:range,design:glyph(false,"glyph","b"),image:"low-picture"},
    {condition:charging,design:glyph(false,"ring")}]
  const low = drawing(source,0)
  assert.equal(low.image,"low-picture")
  assert.equal(drawing(source,1).image,null)
  assert.equal(newRule(source,{kind:"offline"}).image,"default-picture")
  const target = { ...glyph(true),rules:[{condition:charging,design:glyph(true,"number")},
    {condition:{kind:"offline"},design:glyph(true,"ring")}] }
  const convert = base => transferIcon(base,false,true,30)
  const only = transfer(source,0,false,convert)
  const changed = editVariant(target,0,only.layout,only.image)
  assert.equal(changed.rules[0].condition.kind,"charging")
  assert.equal(changed.rules[0].image,"low-picture")
  assert.equal(changed.rules[0].design.rules,undefined)
  assert.equal(changed.rules[1],target.rules[1])
  assert.equal(changed.items,target.items)
  const family = transfer(source,1,true,convert)
  assert.equal(family.image,"default-picture")
  assert.equal(family.layout.rules[0].image,"low-picture")
  assert.equal(family.layout.rules[1].image,undefined)
  for(const design of [family.layout,...family.layout.rules.map(r=>r.design)]){
    assert.deepEqual([design.width,design.height],[30,30])
    inFrame(design,30)
  }
})

test("converting thumbnail shapes between Windows surfaces respects native pixel bounds",()=>{
  for(const style of ["classic","battery","device","glyph","ring","number"]) {
    for(const height of [20,26,34,42,48]) {
      const icon = glyph(false,style)
      const dock = transferIcon(icon,false,true,height).layout
      assert(dock.width>=24 && dock.width<=320)
      assert.equal(dock.height,height)
      inFrame(dock,dock.width)
      const wide = { ...glyph(true,style),width:320 }
      wide.items.at(-1).x = 320-wide.items.at(-1).w
      const tray = transferIcon(wide,true,false,height).layout
      assert.deepEqual([tray.width,tray.height],[64,64])
      assert.equal(tray.items.length,wide.items.length)
      for(const l of tray.items)assert(l.size>=1 && l.size<=128)
      inFrame(tray,64)
    }
  }
})

test("all nine card transfers keep their contents and save within the target constraints",()=>{
  for(const from of ["overview","tray","hover"]) {
    for(const to of ["overview","tray","hover"]) {
      const base = from==="hover" ? resizePopup(editablePopup(template(from)),1210,928,true) : template(from)
      const original = structuredClone(base)
      const result = transferCard(base,from,to)
      const card = result.layout
      if (to!=="hover") {
        assert.equal(card.width,undefined)
        assert(!card.items.some(l=>hoverControls.includes(l.kind)))
        assert(card.height>=heights[to][0] && card.height<=heights[to][1])
        assert.equal(!!result.skippedControls,from==="hover")
      } else assert(card.width>=64 && card.width<=1280)
      assert(card.items.some(l=>l.kind==="name"))
      inFrame(card,card.width ?? width[to])
      const saved = readLayouts(writeLayouts({[to]:card}))[to]
      assert.equal(saved.items.length,card.items.length)
      assert.deepEqual(base,original)
    }
  }
})

test("a full copy checks every condition before changing the target",()=>{
  const popup = editablePopup(template("hover"))
  const heavy = { ...popup,items:Array.from({length:33},(_,i)=>layer("text",8,i)) }
  const family = {layout:{...popup,rules:[{condition:charging,design:heavy}]}}
  const convert = base=>transferCard(base,"hover","tray")
  assert(!transfer(family,-1,false,convert).overflow)
  assert(transfer(family,0,false,convert).overflow)
  assert(transfer(family,-1,true,convert).overflow)
})

test("copying a compact field to hover does not add a label, and controls alone cannot erase a card",()=>{
  const card = template("overview")
  const popup = transferCard(card,"overview","hover").layout
  assert.equal(popup.items.find(l=>l.kind==="connection").showLabel,false)
  assert.equal(card.items.find(l=>l.kind==="connection").showLabel,undefined)
  const controls = {...popup,items:[layer("settings",0,0),layer("hoverTitle",0,40)]}
  assert(transferCard(controls,"hover","overview").controlsOnly)
  assert(!transferCard(controls,"hover","hover").controlsOnly)
})
