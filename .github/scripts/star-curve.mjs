// The public branch holds a single SVG. Its only inputs are UTC days and total counts.
import { readFileSync, writeFileSync } from 'node:fs'
import { pathToFileURL } from 'node:url'

const day = d => Date.parse(d + 'T00:00:00Z') / 86400000
const iso = n => new Date(n * 86400000).toISOString().slice(0,10)

export function points(svg) {
  const series = [...svg.matchAll(/<title>(\d{4}-\d\d-\d\d) · (\d+)<\/title>/g)].map(([,d,v])=>[d, Number(v)])
  if (!series.length || !svg.includes('data-days="'+series.length+'"')) throw Error('Incomplete star chart')
  return series
}

export function render(series) {
  for (const [i,[d,n]] of series.entries()) {
    if (!/^\d{4}-\d\d-\d\d$/.test(d) || iso(day(d))!==d || (i && d<=series[i-1][0]) ||
        !Number.isSafeInteger(n) || n<0) throw Error('Invalid daily total')
  }
  const [last, stars] = series.at(-1)
  const first = day(series[0][0]), span = Math.max(1,day(last)-first)
  const max = series.reduce((m,[,v])=>Math.max(v,m),1)
  const base = 10**Math.floor(Math.log10(max/4))
  const step = Math.ceil([1,2,2.5,5,10].find(k=>4*k*base>=max)*base)
  const x = d => Math.round(65 + (day(d)-first)*794/span)
  const y = v => Math.round(246 - 172*v/(4*step))
  const path = series.map(([d,v])=>x(d)+','+y(v)).join(' L')
  const ticks = Array.from({length:5},(_,i)=>`<path d="M65 ${y(step*i)} H859"/><text x="50" y="${y(step*i)+5}" text-anchor="end">${step*i}</text>`).join('\n')
  const marks = series.map(([d,v])=>`<circle cx="${x(d)}" cy="${y(v)}" r="${series.length>60?1:3.5}"><title>${d} · ${v}</title></circle>`).join('\n')
  const dates = Array.from({length:Math.min(6,span+1)},(_,i)=>{
    const d = iso(first+Math.round(span*i/Math.min(5,span)))
    return `<text x="${x(d)}" y="274" text-anchor="middle">${d}</text>`
  }).join('\n')
  return `<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 920 300" width="920" role="img" data-days="${series.length}">
<title>BatteryHub · ${stars} GitHub Stars</title>
<style>
svg{--bg:#fff;--ink:#182231;--muted:#526372;--axis:#e3e9ee;--line:#087f75}
@media(prefers-color-scheme:dark){svg{--bg:#0d1117;--ink:#f0f6fc;--muted:#adb9c6;--axis:#273340;--line:#41d6b5}}
text{fill:var(--muted);font:14px system-ui,sans-serif;font-variant-numeric:tabular-nums}
.heading{fill:var(--ink);font-size:20px;font-weight:600}
</style>
<defs><linearGradient id="fill" x2="0" y2="1"><stop stop-color="#12b9a2" stop-opacity=".26"/><stop offset="1" stop-color="#12b9a2" stop-opacity=".02"/></linearGradient></defs>
<rect x="1" y="1" width="918" height="298" rx="16" fill="var(--bg)" stroke="var(--axis)"/>
<text class="heading" x="30" y="42">BatteryHub</text><text x="166" y="42">Star history</text>
<text x="889" y="42" text-anchor="end" class="heading"><tspan fill="#e9a521">★</tspan> ${stars}</text>
<g stroke="var(--axis)" stroke-width="1"><g stroke="none">${dates}</g>
${ticks.replaceAll('<text ','<text stroke="none" ')}</g>
<path d="M${path} V246 H65 Z" fill="url(#fill)"/>
<path fill="none" stroke="var(--line)" stroke-width="3" stroke-linejoin="round" d="M${path}"/>
<g fill="var(--line)">${marks}</g>
<circle cx="${x(last)}" cy="${y(stars)}" r="6" fill="var(--line)" stroke="var(--bg)" stroke-width="2"/>
</svg>\n`
}

export function update(svg, date, total) {
  const series=points(svg)
  if (series.at(-1)[0]===date) series.pop()
  return render([...series,[date,total]])
}

if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const total=process.argv[2]
  if (!/^\d+$/.test(total)) throw Error('Expected an aggregate star count')
  const result=update(readFileSync('previous.svg','utf8'),new Date().toISOString().slice(0,10),Number(total))
  if (points(result).at(-1)[1]!==Number(total)) throw Error('Chart readback mismatch')
  writeFileSync('star-history.svg',result)
}
