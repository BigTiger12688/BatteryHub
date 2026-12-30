// Run manually with node frontend/scripts/tray-masks.mjs after changing artwork.
// Source paths and permissions come from the locked Lucide dependency. No browser,
// SVG parser or image files are needed on the user's PC.
import { chromium } from "playwright"
import { createElement } from "react"
import { renderToStaticMarkup } from "react-dom/server"
import * as icons from "lucide-react"
import { readFileSync, writeFileSync } from "node:fs"

const root = new URL("../../src/shell_tray/", import.meta.url)
const license = readFileSync(new URL("../node_modules/lucide-react/LICENSE", import.meta.url), "utf8").replaceAll("\r\n", "\n")
writeFileSync(new URL("icons/LUCIDE-LICENSE.txt", root), license)

// Nominal 24-unit viewport, optical centre, and pen in physical pixels.
// Pin the two long edges to pixel centres and leave a gap to the ring.
const marks = [
  ["Mouse", 12, 12, 1],
  ["Keyboard", 10.8, 12, 1],
  ["Headphones", 12, 12, 1],
  ["Gamepad2", 10.9, 12, 1],
  ["Mic", 12, 12, 1],
  ["Speaker", 10.8, 12, 1],
  ["Smartphone", 12, 12, 1],
  ["Laptop", 11, 12.5, 1],
  ["Tablet", 10.8, 12, 1],
  ["Battery", 11, 12, 1],
  ["BatteryPlain", 11, 12, 1],
]
// Standard halo, long bar, and full-size symbol. Interpolate adjacent
// weights at runtime. Keep small detail strokes apart on bold settings.
const sides = [16, 20, 24, 28, 32]
const browser = await chromium.launch()
try {
  const page = await browser.newPage()
  const atlas = []
  for (const side of sides) {
    const ratio = side / 16
    // Use an even crop, including on the two fractional scales. The
    // artwork stays centred, without stretching it to fit the crop.
    const inner = side - 2 * Math.floor(side / 8)
    for (const [w,h] of [[inner,inner],[side,side*3/4],[side,side]]) {
      const halo = w < side
      for (const [name,base,cy,pen] of marks) {
        const nominal = halo ? base : h === side ? 16 : name === "Keyboard" || name === "Gamepad2" || name === "Laptop" || name.startsWith("Battery") ? 16 : 13
        // Anchor vertical mouse edges to the nearest half pixel at the
        // two intermediate sizes. The 14-unit body is 7 px wide at 96 dpi.
        const size = nominal * ratio
        for (const weight of [70,90,110,130,150]) {
          // One physical pen for every preset, independent of the symbol box.
          const thickness = pen * ratio * weight / 100
          const svg = renderToStaticMarkup(createElement(icons[name === "BatteryPlain" ? "Battery" : name], {color:"black",strokeWidth:24 * thickness / size}))
          const pixels = await page.evaluate(async ({svg,w,h,size,cy,name,halo,ratio,thickness}) => {
            const scale = 32
            const canvas = document.createElement("canvas")
            canvas.width = w * scale
            canvas.height = h * scale
            const ctx = canvas.getContext("2d", {willReadFrequently:true})
            const img = new Image()
            // Keep rectangular corners clear of a bold outer ring.
            if (halo && ["Keyboard","Smartphone","Tablet","Speaker"].includes(name))
              svg = svg.replace(/r([xy])="2"/g, 'r$1="3.7"')
            img.src = "data:image/svg+xml," + encodeURIComponent(svg)
            await img.decode()
            ctx.translate(w * scale/2,h * scale/2)
            if (name === "Tablet") ctx.rotate(Math.PI / 2)
            if (name === "Smartphone" && halo) ctx.scale(1.145, .90)
            if (name === "Headphones" && halo) ctx.scale(.985, .91)
            if (name === "Mic" && halo) ctx.scale(1, .92)
            if (halo && name === "Mouse" && (ratio === 1.25 || ratio === 1.5))
              ctx.scale((ratio === 1.25 ? 9 : 11) / (7 * ratio), 1)
            ctx.drawImage(img, -size * scale/2, -size * scale * cy/24, size * scale, size * scale)
            // The battery keeps its small lightning cut-in. The runtime hides it
            // under a status badge to avoid confusing it with charging.
            if (name === "Battery") {
              ctx.scale(size*scale/24,size*scale/24)
              ctx.beginPath()
              ctx.moveTo(-1,-3)
              ctx.lineTo(-4,.2)
              ctx.lineTo(0,.2)
              ctx.lineTo(-3,3)
              ctx.lineJoin=ctx.lineCap="round"
              ctx.lineWidth=1.65
              ctx.stroke()
            }
            // At 16px the rail leaves a 16x12 symbol box. Fit key strokes to
            // half-pixel centres instead of making every outline heavier.
            if (w === 16 && h === 12 && ["Mouse","Headphones","Mic","Smartphone","Laptop","Tablet","Battery","BatteryPlain"].includes(name)) {
              ctx.resetTransform()
              ctx.clearRect(0,0,canvas.width,canvas.height)
              ctx.scale(scale,scale)
              ctx.lineWidth=thickness
              ctx.lineJoin=ctx.lineCap="round"
              const box=(x,y,width,height,r)=>{
                ctx.beginPath()
                ctx.roundRect(x,y,width,height,r)
                ctx.stroke()
              }
              const path=d=>ctx.stroke(new Path2D(d))
              switch(name) {
                case "Mouse":
                  box(3.5,.5,9,11,4)
                  box(7.5,2.5,1,2,.5)
                  break
                case "Headphones":
                  path("M2.5 9V6a5.5 5.5 0 0 1 11 0v3")
                  box(2.5,6.5,3,5,1)
                  box(10.5,6.5,3,5,1)
                  break
                case "Mic":
                  box(5.5,.5,5,7,2.5)
                  path("M3.5 5a4.5 4.5 0 0 0 9 0M8 10v1.5M5.5 11.5h5")
                  break
                case "Smartphone":
                  box(3.5,.5,9,11,1.8)
                  path("M7.5 9.5h1")
                  break
                case "Laptop":
                  box(2.5,1.5,11,7,1)
                  path("M2.5 8.5l-2 2h15l-2-2")
                  break
                case "Tablet":
                  box(2.5,1.5,11,9,1.5)
                  path("M4.5 5.5v1")
                  break
                case "Battery": case "BatteryPlain":
                  box(.5,2.5,12,7,1)
                  path("M14.5 4.5v3")
                  if (name === "Battery") path("M7.5 4L5 6h3l-2.5 2")
                  break
              }
            }
            const data = ctx.getImageData(0,0,canvas.width,canvas.height).data
            const alpha = Array(w*h).fill(0)
            for (let y=0; y<canvas.height; y++) for (let x=0; x<canvas.width; x++)
              alpha[Math.floor(y/scale)*w+Math.floor(x/scale)] += data[4*(y*canvas.width+x)+3]
            // Grid-fit small keyboard details.
            if (name === "Keyboard" && halo && ratio === 1.25) {
              // Two key rows bleed into the space bar at 20 px. Snap a
              // single row and keep a full clear pixel above and below it.
              for (let y=-3;y<=2;y++) for (let x=-4;x<4;x++) {
                const dx = Math.abs(x+.5)
                const key = y === -2 && (dx === 1.5 || dx === 3.5)
                const bar = y === 1 && dx < 3
                const coverage = key ? 210 : bar ? 225 : 0
                alpha[(h/2+y)*w+w/2+x] = scale*scale*Math.min(255, coverage*thickness/1.25)
              }
            } else if (name === "Keyboard" && ratio === 1) {
              const dot = halo ? 172 : 210
              const span = halo ? 3 : 5
              for (let y=-2;y<=1;y++) for (let x=-span;x<span;x++) {
                const key = y===-2 && (Math.abs(x+.5) % 2 === .5)
                alpha[(h/2+y)*w+w/2+x] = key ? scale*scale*dot : y===1 && Math.abs(x+.5)<span-1 ? scale*scale*205 : 0
              }
            }
            return alpha.map(a => Math.round(a/(scale*scale)))
          }, {svg,w,h,size,cy,name,halo,ratio,thickness})
          atlas.push(...pixels)
        }
      }
    }
  }
  writeFileSync(new URL("icons/lucide.mask",root), Buffer.concat([Buffer.from(atlas),Buffer.from(license)]))
} finally { await browser.close() }

// One clockwise quadrant. Integrate angular AND radial coverage together,
// so the first and last pixels also represent short arcs accurately.
const rings = []
for (const side of sides) {
  const half = side / 2
  const stride = half * half
  for (let width=3; width<=11; width++) {
    const samples = 64
    const table = new Uint16Array(26 * stride)
    for (let j=0;j<half*samples;j++) for (let i=0;i<half*samples;i++) {
      const x=(i+.5)/samples, y=half-(j+.5)/samples
      const r=Math.hypot(x,y)
      // Align the four cardinal strokes to the outer pixel, preserving pen width.
      const edge = half - .125 + .125 * Math.max(0, Math.min(1, 2-Math.min(x,y)))
      if (r>edge || r<edge-width*side/64) continue
      const bucket = Math.ceil(Math.atan2(x,y)*50/Math.PI)
      table[bucket*stride+Math.floor(j/samples)*half+Math.floor(i/samples)]++
    }
    for (let i=stride;i<table.length;i++) table[i]+=table[i-stride]
    for (const n of table) rings.push(Math.round(n*255/(samples*samples)))
  }
}
writeFileSync(new URL("canvas/ring.mask",root),Buffer.from(rings))
