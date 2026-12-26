import { test } from "node:test"
import assert from "node:assert/strict"
import { desktopLayout, dockAt, dropAt, matches, nudge } from "../src/displayLayout.ts"

const screen = {
  monitor: "panel-A", name: "DISPLAY2", primary: true, number: 2, left: 0, top: 0,
  width: 3840, height: 2160, available: true, dpi: 144, edge: "bottom",
}

test("display map uses physical bounds, independent of list order or per-monitor DPI", () => {
  const displays = [
    screen,
    { ...screen, left: -1920, width: 1920, height:1080, dpi:96 },
    { ...screen, top: -2160, dpi:192 },
  ]
  const { boxes, frame } = desktopLayout(displays)
  assert.equal(frame.aspectRatio,"5760 / 4320")
  assert.equal(boxes[1].left,"0%")
  assert.equal(boxes[2].top,"0%")
  assert.equal(boxes[0].top,"50%")
  assert.equal(boxes[1].width,boxes[0].left)
  assert.equal(boxes[0].height,boxes[2].height)
  assert.deepEqual(desktopLayout(displays.map(s => ({...s, dpi:384}))).boxes,boxes)
  assert(matches(screen,"PANEL-a"))
  assert(matches(screen,"DISPLAY2"))
  assert(!matches(screen,"display3"))
})

test("each taskbar edge docks along its own axis and respects the whole device marker", () => {
  for (const [edge, x, y, expectedX, expectedY, key] of [
    ["bottom",100,99,5000,10000,"ArrowRight"],
    ["top",100,0,5000,0,"ArrowRight"],
    ["left",0,50,0,5000,"ArrowDown"],
    ["right",199,50,10000,5000,"ArrowDown"],
  ]) {
    const s = {...screen,edge}
    const pos = dropAt(s,x,y,200,100)
    assert.deepEqual(pos,{ dock_position:{monitor:screen.monitor,x:expectedX,y:expectedY},dock_floating:false })
    assert.deepEqual(nudge(s,pos,key,500),dockAt(s,5500))
    assert.deepEqual(nudge(s,dockAt(s,9900),key,500),dockAt(s,10000))
    assert.equal(dropAt({...s,available:false},x,y,200,100).dock_floating,true)
  }
})

test("desktop drops clamp, nudge and cancel outside every monitor", () => {
  const pos = dropAt(screen,100,50,200,100)
  assert.deepEqual(pos,{dock_position:{monitor:screen.monitor,x:5000,y:5000},dock_floating:true})
  assert.deepEqual(nudge(screen,pos,"ArrowLeft",100).dock_position,{monitor:screen.monitor,x:4900,y:5000})
  assert.equal(nudge(screen,pos,"ArrowUp",9000).dock_position.y,0)
  assert.equal(dropAt(screen,2,6,200,100).dock_position.x,0)
  assert.equal(dropAt(screen,199,50,200,100).dock_position.x,10000)
  for (const [x,y] of [[-1,0],[200,0],[100,-1],[100,100]]) assert.equal(dropAt(screen,x,y,200,100),undefined)
})
