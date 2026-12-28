import { test } from "node:test"
import assert from "node:assert/strict"
import { quickLayout } from "../src/quickLayout.ts"

test("quick view fits the monitor without losing or clipping tray cards", () => {
  for (const [width,height] of [[1920,1040],[768,1024],[512,320],[288,180],[800,600]]) {
    for (const scale of [80,100,125,175]) for (const size of [0,1,4,12,18,100]) {
      const heights=Array.from({length:size},(_,i)=>[62,56,228,94][i%4])
      const layout=quickLayout(width,height,scale,heights)
      assert(Math.ceil(layout.width*layout.zoom)<=width-23)
      assert(Math.ceil(layout.height*layout.zoom)<=height-23)
      const all=[]
      for(const page of layout.pages) {
        assert(page.length>=1 && page.length<=3)
        for(const group of page) {
          assert(group.height+54<=layout.height)
          const rows=heights.slice(group.start,group.end)
          assert.equal(rows.reduce((a,b)=>a+b,0),size?group.height:0)
          all.push(...rows)
        }
      }
      assert.deepEqual(all,heights)
    }
  }
})
