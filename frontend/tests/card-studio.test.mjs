import { test } from "node:test"
import assert from "node:assert/strict"
import { cssFamily, fontChoices, fontName, fontStyle, needsFontInfo } from "../src/StudioFonts.ts"
import {
  baseChart, changeShape, chartTicks, chartBounds, chartCanFill, chartCrowded, chartGuides, chartMetrics, chartModes, chartRuns,
  chartWindows, openSpot, parseChart, shapeNames, parseGeometry, turnPoint,
} from "../src/StudioLayers.ts"
import {
  devicePair, fit, heights, kinds, layer, layoutByteLimit, maxLayers, position, readLayouts,
  hoverField, hoverTemplate, layerLimit, resolveDesign, resolveHover, template, width, writeLayouts,
  cardOnly, cardSpot, displayDesign, editablePopup, hoverControls, resizePopup, ringLabels, separateLayer, validContourMedia,
} from "../src/CardStudioLayout.ts"
import { newRule, transfer, transferCard } from "../src/DesignTransfer.ts"

test("image contours and independent backgrounds survive per-device saves, conditional designs and copies", () => {
  for(const mime of ["image/png","image/jpeg","image/webp","image/svg+xml"]) {
    const media={id:"a".repeat(64),mime}
    assert(validContourMedia(media))
    const mask={media,background:true,removeMatte:false}
    const backgroundImage={id:"c".repeat(64),mime}
    const base={...template("tray"),mask,backgroundImage}
    const alternate=newRule({layout:base},{kind:"offline"})
    alternate.design.mask.media.id="b".repeat(64)
    alternate.design.mask.removeMatte=true
    alternate.design.mask.background=false
    alternate.design.backgroundImage.id="d".repeat(64)
    assert.equal(backgroundImage.id,"c".repeat(64))
    assert.equal(mask.removeMatte,false)
    assert.equal(mask.media.id,"a".repeat(64))
    const tray={...base,rules:[alternate]}
    const layouts=readLayouts(writeLayouts({tray,byDevice:{mouse:{tray}}}))
    const popup=editablePopup(resolveHover(layouts,"mouse"))
    for(const card of [layouts.tray,layouts.byDevice.mouse.tray,popup,
      resizePopup(popup,410,316,true),cardOnly(popup)]) {
      assert.deepEqual(card.mask,mask)
      assert.deepEqual(card.rules[0].design.mask,alternate.design.mask)
      assert.deepEqual(card.backgroundImage,backgroundImage)
      assert.deepEqual(card.rules[0].design.backgroundImage,alternate.design.backgroundImage)
    }
    assert.deepEqual(displayDesign(layouts,"tray",{key:"mouse",connected:false}).mask,alternate.design.mask)
    for(const target of ["overview","tray","hover"]) {
      const copy=transfer({layout:popup},-1,true,d=>transferCard(d,"hover",target)).layout
      const saved=readLayouts(writeLayouts({[target]:copy}))[target]
      assert.deepEqual(saved.mask,mask)
      assert.deepEqual(saved.rules[0].design.mask,alternate.design.mask)
      assert.deepEqual(saved.backgroundImage,backgroundImage)
      assert.deepEqual(saved.rules[0].design.backgroundImage,alternate.design.backgroundImage)
    }
  }
})

test("bad masks and mixed outline types cannot become saved contours or compromise other cards",()=>{
  const media={id:"e".repeat(64),mime:"image/png"}
  const mask={media,background:true,removeMatte:true}
  const base=template("overview"), tray=template("tray")
  const failed=[null,{},[],{media}, {...mask,background:"false"}, {...mask,removeMatte:1},
    {...mask,src:"blob:temporary"}]
  for (const invalid of [null,{}, {...media,id:"../secret"}, {...media,mime:"image/gif"},
    {...media,mime:"text/html"}, {...media,path:"file:///private"}]) {
    assert.equal(validContourMedia(invalid),false)
    const rejected=readLayouts(writeLayouts({overview:{...base,mask,backgroundImage:invalid}}))
    assert.equal(rejected.overview,undefined)
    failed.push({...mask,media:invalid})
  }
  for(const patch of [...failed.map(mask=>({mask})),{mask,outline:[[0,0],[100,0],[0,100]]}]) {
    const layouts=readLayouts(writeLayouts({tray,overview:{...base,...patch}}))
    assert.equal(layouts.overview,undefined)
    assert.deepEqual(layouts.tray,tray)
  }
})

test("decorations persist in each target without embedding local paths", () => {
  const items=[
    layer("image",6,0,{media:{id:"a".repeat(64),mime:"image/png"},mediaFit:"cover"}),
    layer("gif",6,0,{media:{id:"b".repeat(64),mime:"image/gif"}}),
    layer("svg",6,0,{media:{id:"c".repeat(64),mime:"image/svg+xml"},mediaFit:"fill"}),
    layer("statusLight",4,0),
    layer("divider",0,0,{lineStyle:"dotted",vertical:true,size:4}),
    layer("tag",4,0,{text:"Desk",track:"#456789"}),
    layer("scale",4,0),
    layer("corners",4,0,{size:3}),
  ]
  const config={overview:{...template("overview"),items},tray:{...template("tray"),items},
    byDevice:{k1:{overview:{...template("overview"),items}}}}
  const saved=readLayouts(writeLayouts(config))
  for(const design of [saved.overview,saved.tray,saved.byDevice.k1.overview])
    assert.deepEqual(design.items,items)
  const legacy={...template("overview"),radius:19,items:[items[0],{kind:"clock"},{kind:"hourglass"},{kind:"countdown"},items[4]]}
  const loaded=readLayouts(writeLayouts({overview:legacy})).overview
  assert.equal(loaded.radius,19)
  assert.deepEqual(loaded.items,[items[0],items[4]])
  const rejected=[
    layer("svg",0,0,{media:{id:"../private.svg",mime:"image/svg+xml"}}),
    layer("gif",0,0,{media:{id:"b".repeat(64),mime:"image/svg+xml"}}),
    layer("image",0,0,{media:{id:"a".repeat(64),mime:"image/png",path:"local-file"}}),
  ]
  const clean=readLayouts(writeLayouts({overview:{...template("overview"),items:rejected}}))
  assert.deepEqual(clean.overview.items.map(x=>x.media),[undefined,undefined,items[0].media])
})

test("a reading inside a ring owns its centre, even in saved and moved layouts", () => {
  for (const design of [template("tray"), hoverTemplate()]) {
    const ring=design.items.find(l=>l.kind==="ring")
    const text=design.items.find(l=>l.kind==="reading")
    const pair=ringLabels([text,ring])
    assert.equal(pair.labels.get(ring),text)
    assert(pair.clocks.has(text))
    assert(!ringLabels([ring,{...text,opacity:0}]).labels.size)
    assert(!ringLabels([ring,{...text,x:0}]).labels.size)
    assert(!ringLabels([ring,{...text,size:22}]).clocks.size)
    assert(!ringLabels([{...ring,opacity:0},text]).clocks.size)
  }
})

test("click insertion avoids neighbours without moving or shrinking existing artwork", () => {
  const text=layer("text",126,66,{text:"Label"})
  assert.equal(openSpot(text,360,156,[],4),text)
  const next=openSpot(text,360,156,[text],4)
  assert.deepEqual(next,{...text,y:38})
  assert.equal(text.y,66)
  const card=template("overview")
  const spot=openSpot(text,360,card.height,card.items,4)
  assert(spot.x>=173 && spot.y>=66 && spot.y+spot.h<=90)
  const bar={x:10,y:28,w:44,h:8}
  const symbol={x:8,y:0,w:48,h:52}
  assert.deepEqual(openSpot(bar,64,64,[symbol],2),{...bar,y:54})
  assert.deepEqual(openSpot(bar,64,60,[symbol],2),{...bar,y:52},"edge-to-edge fit")
  assert.equal(openSpot(bar,64,59,[symbol],2),undefined,"crowded canvas")
})

test("automatic placement stays inside rounded edges, bevels and concave notches", () => {
  const base={...template("overview"),width:100,height:100,items:[]}
  const item=layer("bar",25,25,{w:50,h:16})
  const notch=[[0,0],[45,0],[45,50],[55,50],[55,0],[100,0],[100,100],[0,100]]
  for (const outline of [notch,notch.slice().reverse()]) {
    const placed=cardSpot({...base,outline},"hover",item)
    assert(placed.y>=50,"a cut through the middle must count even when all corners are visible")
  }
  const cut=[[12,0],[88,0],[100,12],[100,88],[88,100],[12,100],[0,88],[0,12]]
  const source={...base,outline:cut,items:[item,{...item}]}
  const moved=separateLayer(source,"hover",1,true)
  assert.equal(moved.height,base.height)
  assert(moved.items[1].y+16<=item.y || moved.items[1].y>=item.y+16)
  const round=cardSpot({...base,radius:50},"hover",{...item,x:0,y:0,w:28,h:28})
  assert(round && Math.hypot(50-round.x,50-round.y)<=50)
  assert.equal(cardSpot({...base,outline:cut},"hover",{...item,x:0,y:0,w:100,h:100}),undefined)
})

test("make room for a covered chart in one step, respecting the popup bounds and intentional overlays", () => {
  for (const target of ["overview","tray","hover"]) {
    const card=target==="hover"?editablePopup(template(target)):template(target)
    const chart=layer("history",65,5)
    const source={...card,items:[...card.items,chart]}
    const next=separateLayer(source,target,card.items.length,true)
    assert(next.height>source.height)
    assert.equal(next.width,source.width)
    assert.deepEqual(next.items.slice(0,-1),card.items)
    assert(next.items.at(-1).y>=Math.max(...card.items.map(i=>i.y+i.h)))
    assert.equal(separateLayer(next,target,card.items.length,true),undefined)
    assert.equal(separateLayer({...source,outline:[[0,0],[60,4],[50,100]]},target,card.items.length,true),undefined)
    assert.equal(chart.y,5)
  }
  const tray=template("tray")
  assert.equal(separateLayer(tray,"tray",4,true),undefined)
  const text=layer("text",126,66)
  const room=separateLayer({...template("overview"),items:[text,{...text}]},"overview",1,true)
  assert.equal(room.height,156)
  assert.notEqual(room.items[1].y,text.y)
  const full={...tray,width:100,height:960,items:[layer("text",0,0,{w:100,h:960}),layer("icon",8,68)]}
  assert.equal(separateLayer(full,"hover",1,true),undefined)
  const pill={...tray,radius:140,items:[layer("name",10,13),layer("history",0,0,{w:326})]}
  assert.equal(separateLayer(pill,"tray",1,true),undefined,"growing a pill must not clip the chart")
})

test("portable fonts survive reload even on another machine and never become a CSS expression", () => {
  const names=["霞鹜文楷","B612 Mono","Bodoni MT","A Font-I Don't Have","Fira Code 01","界".repeat(31)]
  const design={...template("overview"),items:names.map(font=>layer("text",0,0,{font}))}
  const saved=readLayouts(writeLayouts({byDevice:{keyboard:{overview:design}}}))
  assert.deepEqual(saved.byDevice.keyboard.overview.items.map(i=>i.font),names)
  assert.equal(fontName("  Calibri "),"Calibri")
  for (const input of ["",null,3,{},"@楷体","a\0B","Bad\ud800","url(a)","a,b","x\";color:red","a\\b","😀".repeat(16)]) {
    assert.equal(fontName(input),undefined)
    assert.equal(cssFamily(input),undefined)
  }
  assert.equal(cssFamily("inherit"),'"inherit"')
  const choices=fontChoices(["arial","ARIAL"," 霞鹜文楷 ",null,"@test","url(a)","霞鹜文楷"])
  assert.deepEqual(choices,[...fontChoices(null),{name:"霞鹜文楷"}])
})

test("family aliases preserve native weight, width and slant on web cards", () => {
  const descriptor={name:"Demo Narrow Light",family:"Demo",weight:300,italic:true,stretch:3}
  const faces=new Map([[descriptor.name.toLowerCase(),descriptor]])
  assert.equal(needsFontInfo("Consolas"),false)
  assert.equal(needsFontInfo(descriptor.name),true)
  assert.deepEqual(fontStyle(faces,descriptor.name),{
    fontFamily:'"Demo"', fontWeight:300,fontStyle:"italic",fontStretch:"condensed",
  })
  assert.deepEqual(fontStyle(faces,"Missing"),{fontFamily:'"Missing"',fontWeight:400})
  assert.equal(fontStyle(faces,descriptor.name,true).fontWeight,600)
  descriptor.weight=900
  assert.equal(fontStyle(faces,descriptor.name,true).fontWeight,900)
})

test("each symbol can be automatic or fixed with its own stroke, across card surfaces", () => {
  const kinds = ["mouse","keyboard","microphone","headset","gamepad","speaker","tablet","phone","laptop","battery"]
  const pair = {}
  for (const surface of ["overview","tray","hover"]) {
    const design = template(surface)
    design.items=[...kinds.map((icon,i)=>layer("icon",1,0,{ icon,stroke:.75+i*.25 })),layer("icon",0,0)]
    pair[surface]=design
  }
  const saved=readLayouts(writeLayouts({byDevice:{mouse:pair}}))
  for (const surface of ["overview","tray","hover"]) {
    assert.deepEqual(saved.byDevice.mouse[surface].items,pair[surface].items)
    assert.equal(saved.byDevice.mouse[surface].items.at(-1).icon,undefined)
  }
  const items=readLayouts(JSON.stringify({version:1,overview:{items:[
    {kind:"icon",icon:"toString",stroke:97},{kind:"icon",icon:"mic",stroke:-4},
    {kind:"name",icon:"speaker",stroke:2},
  ]}})).overview.items
  assert.equal(items[0].icon,undefined)
  assert.equal(items[0].stroke,4)
  assert.equal(items[1].icon,"microphone")
  assert.equal(items[1].stroke,.75)
  assert.equal(items[2].icon,undefined)
  assert.equal(items[2].stroke,undefined)
})

test("all shapes, outline styles and custom vertices survive each surface and per-device storage", () => {
  const designs = {}
  for (const target of ["overview", "tray", "hover"]) {
    const design = target === "hover" ? editablePopup(template(target)) : template(target)
    design.items = shapeNames.map(type => layer("shape", 4, 6, { geometry: {
      ...changeShape(type), turn: 3, width: 3, stroke: "#abc123",
      ...(type === "custom" && { vertices: [[0,0],[100,50],[0,100]] }),
    } }))
    designs[target] = design
  }
  const config = { overview: undefined, tray: undefined, byDevice: { keyboard: designs } }
  assert.deepEqual(readLayouts(writeLayouts(config)),config)
  const d = designs.hover
  const resized = resizePopup(d, d.width*2, d.height*2, true)
  assert.equal(resized.items[0].geometry.width,6)
  assert.deepEqual(resized.items.at(-1).geometry.vertices,d.items.at(-1).geometry.vertices)
  let p = [27,66]
  for (let turn = 0; turn < 4; turn++) p = turnPoint(...p, 1)
  assert.deepEqual(p,[27,66])
})

test("shape geometry only accepts bounded coordinates and known catalogue entries", () => {
  for (const type of ["__proto__","toString","photo",null,{},[]]) assert.equal(parseGeometry({type}),undefined)
  const bad = {type:"custom",vertices:[[0, -4],[99,99],[Infinity,60]],stroke:"url(#not-a-color)",turn:36,width:150}
  assert.deepEqual(parseGeometry(bad),{type:"custom",turn:0,width:32,stroke:"",hollow:false})
  assert.equal(parseGeometry({type:"slash",width:0}).width,1)
  assert.equal(parseGeometry({type:"heart",hollow:true,width:0}).width,1)
  assert.equal(parseGeometry({...bad,vertices:Array(17).fill([0,0])}).vertices,undefined)
})

test("chart and independent statistics layers persist their period, paint and typography", () => {
  const overview = template("overview")
  overview.items = [
    ...chartModes.map((mode,i) => layer("history",20,12, { chart: {
      hours: chartWindows[i], mode, auto:true, charging:"#99aacc", grid:true, dots:true, width:3,
    } })),
    ...chartMetrics.map((metric,i) => layer("historyStats",34,90, { metric, font:"Georgia", bold:true,
      chart: { ...baseChart, hours: chartWindows[i+3] } })),
  ]
  assert.deepEqual(readLayouts(writeLayouts({ overview })).overview,overview)
  assert.deepEqual(parseChart({hours:123,mode:"path",charging:"url(http://example.org)",width:-8,grid:1}),
    {...baseChart,width:1})
  assert.deepEqual(parseChart(null),baseChart)
})

test("history plot respects explicit gaps and actual observed limits", () => {
  const data = [41,45,46,45,44,43].map((percent,i)=>({at:i*1800,percent,gap:i===1||i===4,charging:i<2}))
  assert.deepEqual(chartRuns(data),[data.slice(0,1),data.slice(1,4),data.slice(4)])
  assert.deepEqual(chartBounds(data,true),[36,51])
  assert.deepEqual(chartBounds(data,false),[0,100])
  assert.deepEqual(chartBounds([],true),[0,100])
  assert.deepEqual(chartBounds([{percent:100}],true),[95,100])
})

test("short gaps are guides only, never new measurements or area fill", () => {
  const points = [
    {at:0,percent:37,gap:true,bridge:true},
    {at:1,percent:37,gap:false,bridge:true},
    {at:3,percent:36,gap:true,bridge:true},
    {at:4,percent:36,gap:true,bridge:true},
    {at:4,percent:36,gap:true,bridge:true},
    {at:100,percent:33,gap:true},
  ].map(p => Object.freeze({...p,charging:false}))
  const groups = chartRuns(points)
  assert.deepEqual(groups.map(run => run.length),[2,1,1,1,1])
  assert.equal(chartGuides(points, p=>p.at, p=>p.percent),"M1 37L3 36M3 36L4 36")
  assert.deepEqual(groups.flat(), points)
  assert.equal(chartCrowded(groups,1,p=>p.at,4),true)
  assert.equal(chartCrowded(groups,4,p=>p.at,4),false)
  assert.equal(chartCanFill(0,2,40),false)
  assert.equal(chartCanFill(3,1,40),false)
  assert.equal(chartCanFill(4,2,40),true)
  assert.equal(chartCanFill(4,3,40),false)
  assert.equal(chartCanFill(5,2,60),false)
})

test("overview and tray have independent templates and reversible built-in defaults", () => {
  const overview = template("overview")
  const tray = template("tray")
  overview.items.push(layer("text", 14, 35, { text: "自定义 · 100%", bold: true, color: "#c2ddab" }))
  overview.outline = [[8, 6], [90, 0], [100, 85], [0, 100]]
  tray.items = []
  const both = readLayouts(writeLayouts({ overview, tray }))
  assert.deepEqual(both, { overview, tray })
  assert.deepEqual(readLayouts(writeLayouts({ tray })), { overview: undefined, tray })
  assert.equal(writeLayouts({}), "")
  assert.equal(readLayouts("").overview, undefined)
})

test("every layer stays in its logical box and scales with any WebView DPR", () => {
  for (const target of ["overview", "tray", "hover"]) {
    const design = template(target)
    for (const l of design.items) assert.deepEqual(fit(l, target, design.height), l)
    for (const kind of kinds) {
      for (const height of heights[target]) {
        const l = fit(layer(kind, -100, 1000, { h: 650, w: -1 }), target, height)
        assert.deepEqual([l.x, l.y, l.w, l.h], [0, 0, 8, height])
        const pct = position(l, target, height)
        assert.equal(pct.height, "100%")
        for (const dpr of [1, 1.25, 1.5, 1.75, 2, 3]) {
          const scaled = parseFloat(pct.width) * (width[target] * dpr) / 100
          assert.ok(Math.abs(scaled - 8 * dpr) < 1e-6)
        }
      }
    }
  }
})

test("invalid settings never turn into arbitrary CSS, URLs or unbounded layouts", () => {
  for (const bad of [undefined, "{", "null", "[]", '{"version":42}', " ".repeat(layoutByteLimit + 1)])
    assert.deepEqual(readLayouts(bad), {})
  const tray = {
    height: 1000, radius: -8, background: "url(file://a)", ink: "var(--bad)",
    gradient: "#ff2244", outline: [[0, 0], [50, 80], ["bad", 13]],
    items: Array(120).fill({ kind: "text", x: 9999, color: "red", opacity: -25, text: "x".repeat(256) }),
  }
  const data = readLayouts(JSON.stringify({ version: 1, overview: { items: [{kind: "script"}] }, tray }))
  assert.equal(data.overview, undefined)
  assert.equal(data.tray.height, 220)
  assert.equal(data.tray.radius, 0)
  assert.equal(data.tray.background, "")
  assert.equal(data.tray.ink, "")
  assert.equal(data.tray.gradient, "#ff2244")
  assert.equal(data.tray.outline, undefined)
  assert.equal(data.tray.items.length, maxLayers)
  for (const item of data.tray.items) {
    assert.equal(item.color, "")
    assert.equal(item.opacity, 5)
    assert.equal(item.text.length, 96)
    assert.equal(item.x + item.w, width.tray)
  }
})

test("device overrides are independent by surface, including inheritance and clearing the last override", () => {
  const overview = template("overview")
  const tray = template("tray")
  const keyboard = { ...overview, height: 213, background: "#ffeedd" }
  const mouse = { ...tray, height: 98, ink: "#112233" }
  const byDevice = { keyboard: { overview: keyboard }, mouse: { tray: mouse } }
  const data = readLayouts(writeLayouts({ overview, tray, byDevice }))
  assert.deepEqual(resolveDesign(data, "overview", "keyboard"), keyboard)
  assert.deepEqual(resolveDesign(data, "tray", "keyboard"), tray)
  assert.deepEqual(resolveDesign(data, "overview", "mouse"), overview)
  assert.deepEqual(resolveDesign(data, "tray", "mouse"), mouse)
  assert.deepEqual(resolveDesign(data, "tray", "other"), tray)
  const restored = readLayouts(writeLayouts({ ...data, byDevice: { ...data.byDevice, keyboard: {} } }))
  assert.deepEqual(resolveDesign(restored, "overview", "keyboard"), overview)
  assert.deepEqual(resolveDesign(restored, "tray", "mouse"), mouse)
  assert.equal(devicePair(restored, "keyboard"), undefined)
  assert.equal(writeLayouts({ byDevice: { mouse: { tray: undefined } } }), "")
  const onlyDevice = readLayouts(writeLayouts({ byDevice }))
  assert.equal(resolveDesign(onlyDevice, "tray", "keyboard"), undefined)
  assert.deepEqual(resolveDesign(onlyDevice, "tray", "mouse"), mouse)
})

test("special device identifiers remain data properties and malformed overrides fall back independently", () => {
  const tray = template("tray")
  const data = readLayouts(writeLayouts({
    tray, byDevice: Object.fromEntries(["__proto__", "constructor", "toString"].map((key, i) =>
      [key, { tray: { ...tray, height: 80 + i }, overview: { items: [{ kind: "bad" }] } }],
    )),
  }))
  assert.equal(resolveDesign(data, "tray", "__proto__").height, 80)
  assert.equal(resolveDesign(data, "tray", "constructor").height, 81)
  assert.equal(resolveDesign(data, "tray", "toString").height, 82)
  assert.equal(resolveDesign(data, "overview", "__proto__"), undefined)
  assert.equal(devicePair(data, "valueOf"), undefined)
  assert.equal(Object.getPrototypeOf(data.byDevice), Object.prototype)
  assert.equal({}.tray, undefined)
})

test("old version 1 layouts remain valid up to the UTF-8 byte limit", () => {
  const tray = template("tray")
  const serialized = JSON.stringify({ version: 1, tray, extra: "汉".repeat(50000) })
  assert.deepEqual(readLayouts(serialized).tray, tray)
  const oversized = JSON.stringify({ version: 1, tray, extra: "汉".repeat(700000) })
  assert.ok(oversized.length < layoutByteLimit)
  assert.deepEqual(readLayouts(oversized), {})
})

test("hover starts with editable live fields, including for existing compact tray designs", () => {
  const defaultDesign = resolveHover({}, "mouse")
  assert.equal(defaultDesign.height, 236)
  assert.deepEqual(defaultDesign.items.slice(-5).map(l => l.kind), ["connection", "batteryInfo", "runtime", "historyStats","history"])
  const [link, battery] = defaultDesign.items.slice(-5)
  assert.equal(link.y,battery.y)
  assert(link.x+link.w < battery.x && !link.showLabel && !battery.showLabel)
  assert.equal(defaultDesign.items.at(-1).h,78)
  assert.deepEqual(displayDesign({},"hover",{key:"a"}), editablePopup(defaultDesign))
  const options = { record: true, hover_runtime: true, hover_percent: false }
  const minimal = hoverTemplate(undefined, options)
  assert.equal(minimal.items.some(l => l.kind === "reading"), false)
  assert.equal(minimal.items.some(l => l.kind === "runtime"), true)
  assert.equal(hoverTemplate(undefined, { ...options, record: false }).items.some(l => l.kind === "runtime"), false)
  const tray = template("tray")
  const custom = { ...tray, height: 220, items: Array.from({length: maxLayers}, () => layer("icon", 0, 5)) }
  const original = { tray, byDevice: { mic: { tray: custom } } }
  const hover = resolveHover(original, "mic")
  assert.equal(hover.height, 388)
  assert.equal(hover.items.length, maxLayers + 5)
  assert.equal(resolveHover(original, "other").height, tray.height + 168)
  hover.items[0].x = 66
  hover.items.splice(-4, 4)
  const restored = readLayouts(writeLayouts({tray, byDevice:{mic:{tray:custom, hover}}}))
  assert.deepEqual(resolveHover(restored, "mic"), hover)
  assert.deepEqual(resolveDesign(restored, "tray", "mic"), custom)
  assert.equal(custom.items[0].x, 0)
  const inherited = hoverTemplate({ ...tray, items: [layer("connection", 24, 12), layer("updated", 152, 12)] })
  assert.deepEqual(inherited.items.map(l => l.kind), ["connection", "updated", "batteryInfo", "runtime","historyStats","history"])
  assert.equal(inherited.items[0].showLabel, false)
  assert.equal(inherited.items[1].showLabel, false)
})

test("legacy single-device cards become editable without changing other saved designs", () => {
  const old = hoverTemplate()
  const saved = writeLayouts({hover:old})
  const expanded = editablePopup(old)
  assert.deepEqual([expanded.width,expanded.height],[344,348])
  assert.deepEqual(expanded.items.slice(-5).map(l=>l.kind),["hoverTitle","refresh","pin","settings","inspect"])
  assert.equal(editablePopup(expanded), expanded)
  assert.equal(writeLayouts({hover:old}),saved)
  const plain = cardOnly(expanded)
  assert.deepEqual(plain,{ ...old, width:326 })
  const mic = {...expanded,items:[layer("open",130,3,{text:"Launch",showIcon:false,showLabel:true})]}
  const roundTrip = readLayouts(writeLayouts({hover:old,byDevice:{mouse:{hover:plain},mic:{hover:mic}}}))
  assert.deepEqual(resolveHover(roundTrip,"mic"),mic)
  assert.deepEqual(resolveHover(roundTrip,"mouse"),plain)
  assert.deepEqual(resolveHover(roundTrip,"keyboard"),old)
  assert.deepEqual(cardOnly({...expanded,items:[...expanded.items,layer("icon",0,0)]}).width,344)
})

test("edge-to-edge popups honor custom dimensions and bound every layer including action buttons", () => {
  const base = editablePopup(hoverTemplate())
  const double = resizePopup(base,688,696,true)
  const steps = resizePopup(resizePopup(base,688,348,true),688,696,true)
  const exact = resizePopup(base,688,696,false)
  assert.deepEqual(exact.items,base.items)
  for(const [i,item] of base.items.entries()){
    assert.deepEqual(position(double.items[i],"hover",696,688),position(item,"hover",348,344))
    assert(Math.abs(steps.items[i].size-double.items[i].size)<=1)
    assert.equal(double.items[i].size,item.kind==="ring" ? item.size : item.size*2)
  }
  const wide = layer("refresh",1060,781,{w:100,h:36,showLabel:true,text:"Read"})
  const src = {width:1450,height:2100,items:[wide,...hoverControls.map(kind=>layer(kind,12,13))]}
  const layouts = readLayouts(writeLayouts({hover:src,overview:src,tray:src}))
  assert.deepEqual([layouts.hover.width,layouts.hover.height],[1280,960])
  assert.equal(layouts.overview,undefined)
  assert.equal(layouts.tray,undefined)
  assert.deepEqual(layouts.hover.items[0],wide)
  const tiny = resizePopup(layouts.hover,1,1,false)
  assert.deepEqual([tiny.width,tiny.height],[64,32])
  assert(tiny.items.every(l=>l.x>=0 && l.x+l.w<=64 && l.y>=0 && l.y+l.h<=32))
  const blank = readLayouts(writeLayouts({hover:{width:200.6,items:[]}})).hover
  assert.deepEqual([blank.width,blank.height,blank.items],[201,32,[]])
  const bad = readLayouts(writeLayouts({hover:{width:"auto",height:999,items:[]}})).hover
  assert.deepEqual([bad.width,bad.height],[undefined,420])
})

test("time labels are opt-in on saved hover graphs, including per-device designs", () => {
  const hover = editablePopup(hoverTemplate())
  const history = hover.items.find(l => l.kind === "history")
  assert.equal(history.showLabel,true)
  const old = {...history}
  delete old.showLabel
  const custom = {...hover,items:[old]}
  const hidden = {...hover,items:[{...history,showLabel:false}]}
  const layouts = readLayouts(writeLayouts({hover,byDevice:{a:{hover:custom},b:{hover:hidden}}}))
  assert.deepEqual(resolveHover(layouts,"a"),custom)
  assert.deepEqual(resolveHover(layouts,"b"),hidden)
  assert.equal(resolveHover(layouts,"c").items.find(l=>l.kind==="history").showLabel,true)
})

test("independent hover drafts round trip, including empty designs, fonts and hidden labels", () => {
  const hover = { ...template("hover"), height: 72, items: [hoverField("connection")] }
  const mic = { ...hover, items: [{ ...hoverField("batteryInfo"), showLabel: false, font: "Consolas" }] }
  const keyboard = { ...hover, height: 49, items: [] }
  const data = readLayouts(writeLayouts({hover, byDevice:{
    mic: {hover:mic}, keyboard:{hover:keyboard}, mouse:{tray:template("tray")},
    bad: {hover:{items: [{kind:"unknown"}]}},
  }}))
  assert.deepEqual(resolveHover(data, "mic"), mic)
  assert.deepEqual(resolveHover(data, "keyboard"), keyboard)
  assert.deepEqual(resolveHover(data, "bad"), hover)
  assert.deepEqual(resolveHover(data, "mouse"), hover)
  assert.equal(resolveDesign(data, "tray", "mic"), undefined)
  assert.equal(resolveDesign(data, "overview", "mic"), undefined)
  delete data.byDevice.mic.hover
  assert.deepEqual(resolveHover(readLayouts(writeLayouts(data)), "mic"), hover)
  assert.equal(writeLayouts({byDevice:{mic:{hover:undefined}}}), "")
  const hostile = readLayouts(writeLayouts({hover:{
    height:9999,items:Array(100).fill({kind:"updated",font:"url(a)",showLabel:"false"}),
  }})).hover
  assert.equal(hostile.height, 420)
  assert.equal(hostile.items.length, layerLimit("hover"))
  assert.equal(hostile.items[0].font, undefined)
  assert.equal(hostile.items[0].showLabel, undefined)
})

test("hover time axes follow the queried range, not the first and last nonempty sample", () => {
  const end = new Date(2027,0,1,6,15).getTime()/1000
  for (const locale of ["zh-CN","en-US","ar","ko","ja","de","uk","fr"]) {
    for (const hours of chartWindows) {
      const ticks = chartTicks(end,hours,294,locale)
      assert.equal(ticks.length,3)
      assert.equal(ticks[0].at,(end-hours*3600)*1000)
      assert.equal(ticks[1].at,(end-hours*1800)*1000)
      assert.equal(ticks[2].at,end*1000)
      assert.notEqual(ticks[0].label,ticks[2].label)
    }
  }
  assert.equal(chartTicks(end,24,110,"zh-CN").length,0)
  const narrow = chartTicks(end,24,160,"zh-CN")
  assert.equal(narrow.length,2)
  assert.notEqual(narrow[0].label,narrow[1].label)
})
