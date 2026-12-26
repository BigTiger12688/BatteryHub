import assert from "node:assert/strict"
import test from "node:test"
import { contourBounds } from "../src/ContourImage.ts"

test("alpha crop keeps translucent edges, inner holes and separate islands intact", () => {
  const p = new Uint8ClampedArray(8*6*4)
  for (const [x,y,a] of [[1,2,1],[5,1,50],[6,3,255],[5,4,255]]) p[(y*8+x)*4+3]=a
  const copy=p.slice()
  assert.deepEqual(contourBounds(p,8,6,false),{x:1,y:1,width:6,height:4})
  assert.deepEqual(p,copy)
  assert.throws(()=>contourBounds(new Uint8ClampedArray(16),2,2,false),e=>e==="mask_empty")
})

test("opt-in matte removal floods only matching colours connected to an edge", () => {
  const p = new Uint8ClampedArray(7*7*4).fill(255)
  for (let y=2;y<=4;y++) for (let x=2;x<=4;x++) if(x!==3||y!==3) p[(7*y+x)*4]=0
  p[4*8]=248
  assert.deepEqual(contourBounds(p,7,7,false),{x:0,y:0,width:7,height:7})
  assert.deepEqual(contourBounds(p,7,7,true),{x:2,y:2,width:3,height:3})
  assert.equal(p[(7*3+3)*4+3],255)
  assert.equal(p[4*8+3],0)
})

test("ambiguous and empty matte results cannot replace a design", () => {
  const p = new Uint8ClampedArray(4*4*4).fill(255)
  assert.throws(()=>contourBounds(p.slice(),4,4,true),e=>e==="mask_matte")
  p[0]=0
  p[12]=80
  assert.throws(()=>contourBounds(p,4,4,true),e=>e==="mask_matte")
})
