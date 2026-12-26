import {test} from "node:test"
import assert from "node:assert/strict"
import {baseGauge, gaugeBounds, gaugeIntervals, parseGauge, sameDesignData} from "../src/StudioLayers.ts"
import {layer, readLayouts, template, writeLayouts} from "../src/CardStudioLayout.ts"

test("gauge edits stay dirty until the equivalent design is saved, regardless of key order", () => {
  const ring = {kind:"ring",gauge:baseGauge,track:"#333333",trackOpacity:75}
  const reordered = Object.fromEntries(Object.entries(baseGauge).reverse())
  assert(sameDesignData(ring,{...ring,gauge:reordered,chart:undefined}))
  for(const [key,v] of Object.entries(baseGauge)) {
    const changed={...ring,gauge:{...baseGauge,[key]:typeof v==="number" ? v+1 : !v}}
    assert(!sameDesignData(changed,ring))
    assert(!sameDesignData(ring,changed))
  }
  assert(!sameDesignData([ring,{kind:"bar"}],[{kind:"bar"},ring]))
  assert(!sameDesignData(ring,{...ring,trackOpacity:0}))
  assert(!sameDesignData(ring,{...ring,track:"#666666"}))
})

test("open tracks are flush, while closed dial gaps are centered on the seam", () => {
  for (const segments of [1,2,3,10,40]) for (const gap of [0,1,18,70]) {
    const g={...baseGauge,segments,gap}
    for (const closed of [false,true]) {
      const parts=gaugeIntervals(g,closed)
      assert.equal(parts.length,gap===0 ? 1 : segments)
      const length=parts[0][1]-parts[0][0]
      const spacing=length*gap/(100-gap)
      for (const [i,[a,b]] of parts.entries()) {
        assert(a>=0 && a<b && b<=1)
        assert(Math.abs(b-a-length)<1e-8)
        if(i>0) assert(Math.abs(a-parts[i-1][1]-spacing)<1e-8)
      }
      const seam=parts[0][0]+1-parts.at(-1)[1]
      assert(Math.abs(seam-((closed && segments>1) ? spacing : 0))<1e-8)
    }
  }
})

test("rotate a rail about its center, fit at the edges and leave a hand-drawn vertical bar tall", () => {
  const original={x:4,y:28,w:56,h:8,gauge:baseGauge}
  const vertical={...baseGauge,vertical:true}
  const tall=gaugeBounds(original,vertical,64,64)
  assert.deepEqual(tall,{x:28,y:4,w:8,h:56,gauge:vertical})
  assert.deepEqual(gaugeBounds(tall,baseGauge,64,64),original)
  assert.deepEqual(gaugeBounds({...tall,gauge:undefined},vertical,64,64),{gauge:vertical})
  assert.deepEqual(gaugeBounds({x:0,y:30,w:180,h:4},vertical,200,34),
    {x:88,y:0,w:4,h:34,gauge:vertical})
})

test("save all gauge settings per device without importing arbitrary fields", () => {
  const gauge={...baseGauge,start:231,span:289,segments:13,reverse:true,gap:33,markers:false}
  const common=template("overview")
  const pairs={byDevice:{mouse:{},keyboard:{}},overview:common}
  for (const surface of ["overview","hover","tray"]) {
    const target=template(surface)
    target.items=[layer("ring",0,0,{w:44,h:44,gauge,track:"#abdcfe",trackOpacity:51}),
      layer("bar",48,0,{w:8,h:44,gauge:{...baseGauge,vertical:true}})]
    pairs.byDevice.mouse[surface]=target
    pairs.byDevice.keyboard[surface]=template(surface)
  }
  const result=readLayouts(writeLayouts(pairs))
  for (const surface of ["overview","hover","tray"]) {
    const mouse=result.byDevice.mouse[surface]
    assert.deepEqual(mouse.items[0].gauge,gauge)
    assert.equal(mouse.items[0].track,"#abdcfe")
    assert.equal(mouse.items[0].trackOpacity,51)
    assert.deepEqual(mouse.items[1].gauge,{...baseGauge,vertical:true})
    assert.deepEqual(result.byDevice.keyboard[surface].items,pairs.byDevice.keyboard[surface].items)
  }
  const legacy=readLayouts(JSON.stringify({version:1,overview:{height:150,items:[{kind:"bar"}]}}))
  assert.equal(legacy.overview.items[0].gauge,undefined)
  const malformed=readLayouts(JSON.stringify({version:1,overview:{height:150,items:[
    {kind:"bar",track:"url(somewhere)",trackOpacity:-10,gauge:{segments:9000,span:10,start:-3,gap:88,vertical:"true"}},
    {kind:"icon",gauge,track:"#1188da"},
  ]}})).overview
  assert.deepEqual(malformed.items[0].gauge,{...baseGauge,segments:40,span:15,start:0,gap:70})
  assert.equal(malformed.items[0].track,undefined)
  assert.equal(malformed.items[0].trackOpacity,0)
  assert.equal(malformed.items[1].gauge,undefined)
  assert.equal(malformed.items[1].track,undefined)
  assert.equal(parseGauge([]),undefined)
  assert.equal(parseGauge(null),undefined)
})
