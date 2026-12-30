// Public counts only. No visitor data, account identifiers or API responses are persisted.
import assert from 'node:assert/strict'
import { readFileSync, writeFileSync } from 'node:fs'
import { pathToFileURL } from 'node:url'
import { render } from './download-report.mjs'
import { downloads } from './docs/download.js'

const firstDay = '2026-12-22' // First public mirror sync, UTC.
const day = 86400000
const date = time => new Date(time).toISOString().slice(0,10)
const empty = () => ({installer:0,portable:0})
// Track each archive separately until its own verification reads are deducted.
const category = kind => kind === 'zstd' ? 'portable' : kind
const total = pair => pair.installer + pair.portable
function add(pair, kind, n) {
  assert(Number.isSafeInteger(n) && n >= 0 && Number.isSafeInteger(pair[kind] + n))
  pair[kind] += n
}

export function packages(releases) {
  const github = empty(), paths = new Map(), assets = []
  for (const release of releases) {
    for (const [kind,url] of Object.entries(downloads(release,{includeZstd:true}))) {
      const asset = release.assets.find(a => a.browser_download_url === url)
      const path = '/software/releases/' + release.tag_name.toLowerCase() + '/' + asset.name
      assert(!paths.has(path),'Duplicate release asset')
      paths.set(path,{kind,tag:release.tag_name})
      assets.push({kind,tag:release.tag_name,id:asset.id,raw:asset.download_count,
        created:asset.created_at.slice(0,10),published:release.published_at.slice(0,10)})
      add(github,category(kind),asset.download_count)
    }
  }
  assert(paths.size,'No public Windows packages found')
  return {github,paths,assets}
}

// One UTC day per bucket. Replace overlapping days on each run so retries
// and late analytics updates cannot add the same time window twice.
export function windowFor(previous, now) {
  const today = date(now)
  assert(today >= firstDay)
  const earliest = date(Date.parse(today) - 28 * day)
  const last = previous?.cloud ? previous.through : firstDay
  assert(last >= earliest && last <= today, 'Cloudflare history gap. Restore missing daily data before publishing.')
  const start = date(Math.max(Date.parse(firstDay), Date.parse(last) - 2 * day, Date.parse(earliest)))
  return {start,today}
}

// One UTC snapshot per GitHub asset. Backfill only assets published on the
// observation day. Older downloads have no event timestamps in the GitHub API.
function record(old, asset, checks, today) {
  const {id,raw,published} = asset
  const net = Math.max(0,raw-checks)
  const previous = old?.id===id ? old : null
  const byDate = {...previous?.byDate}
  let baseline = previous?.baseline ?? (published<today ? net : 0)
  let delta = net-(previous?.net ?? baseline)
  if (delta>0) byDate[today]=(byDate[today]||0)+delta
  // Verification jobs may finish after a snapshot. Correct the latest
  // observed increments rather than emitting negative downloads.
  for (const d of Object.keys(byDate).reverse()) {
    if (delta>=0) break
    const correction=Math.min(byDate[d],-delta)
    byDate[d]-=correction
    delta+=correction
  }
  if (delta<0) baseline+=delta
  assert(baseline>=0 && baseline+Object.values(byDate).reduce((a,b)=>a+b,0)===net)
  return {id,raw,net,baseline,byDate}
}

export function snapshot(previous,range,inventory,rows,checks) {
  const {start,today}=range
  const {assets,paths}=inventory
  const cloud={}
  for (let t=Date.parse(firstDay);t<=Date.parse(today);t+=day) {
    const d=date(t)
    if (d<start) assert(previous?.rawCloud?.[d],'Missing Cloudflare history')
    cloud[d]=d<start ? structuredClone(previous.rawCloud[d]) : {}
  }
  for (const {count,dimensions:{date:d,clientRequestPath:path}} of rows) {
    assert(d>=start && Object.hasOwn(cloud,d),'Unexpected analytics date')
    const asset=paths.get(path)
    if (asset) {
      const bucket = cloud[d][asset.tag] ??= empty()
      bucket[asset.kind] ??= 0
      add(bucket,asset.kind,count)
    }
  }
  const github=empty(),r2=empty(),excluded={github:empty(),r2:empty()}
  const versions={},days={}, baseline=empty()
  for (const d of Object.keys(cloud)) {
    days[d]={github:empty(),r2:empty(),observed:d===today || !!previous?.days?.[d]?.observed}
  }
  for (const asset of assets) {
    const {tag,kind,created,published}=asset
    const version=versions[tag]??={published,github:empty(),r2:empty(),assets:{}}
    const ghChecks=checks.filter(([d,c,v,k])=>c==='github' && v===tag && k===kind && d>=created && d<=today)
    const result=record(previous?.versions?.[tag]?.assets[kind],asset,ghChecks.length,today)
    version.assets[kind]=result
    const group = category(kind)
    for (const pair of [github,version.github]) add(pair,group,result.net)
    add(excluded.github,group,result.raw-result.net)
    add(baseline,group,result.baseline)
    for (const [d,n] of Object.entries(result.byDate)) add(days[d].github,group,n)
  }
  // Subtract the mirror verifier at most once per observed response, always
  // in the same day's bucket for the exact version and file, never globally.
  const rawCloud=structuredClone(cloud)
  for (const [d,c,tag,kind] of checks) {
    if (c!=='r2' || !cloud[d]?.[tag]?.[kind]) continue
    cloud[d][tag][kind]--
    add(excluded.r2,category(kind),1)
  }
  for (const [d,entries] of Object.entries(cloud)) {
    for (const [tag,pair] of Object.entries(entries)) {
      const version=versions[tag]
      if (!version) continue
      for (const target of [r2,version.r2,days[d].r2])
        for (const k of Object.keys(pair)) add(target,category(k),pair[k])
    }
  }
  const count=total(github)+total(r2)
  assert(count===total(baseline)+Object.values(days).reduce((sum,p)=>sum+total(p.github)+total(p.r2),0))
  return {through:today,total:count,github,r2,excluded,baseline,versions,days,cloud,rawCloud}
}

export async function analytics(range, paths, env, request = fetch) {
  const zone = env.CF_ZONE_ID
  assert.match(zone, /^[a-f0-9]{32}$/i)
  assert(env.CF_ANALYTICS_TOKEN, 'Missing Cloudflare Analytics token')
  const query = `query Downloads($zone: string!, $filter: ZoneHttpRequestsAdaptiveGroupsFilter_InputObject!) {
    viewer { zones(filter: {zoneTag: $zone}) {
      requests: httpRequestsAdaptiveGroups(limit: 1000, filter: $filter) {
        count dimensions {date clientRequestPath}
      }
    }}
  }`
  const rows = []
  // Constrain both the query and the local reducer to exact release filenames.
  const names = [...paths.keys()]
  for (let i=0; i<names.length; i+=24) {
    const filter = {
      datetime_geq: range.start+'T00:00:00Z', datetime_lt: date(Date.parse(range.today)+day)+'T00:00:00Z',
      clientRequestHTTPHost: 'update.tiger007.com', requestSource: 'eyeball',
      clientRequestHTTPMethodName: 'GET', edgeResponseStatus: 200, clientRequestPath_in: names.slice(i,i+24)
    }
    const res = await request('https://api.cloudflare.com/client/v4/graphql', {
      method:'POST', redirect:'error', signal:AbortSignal.timeout(30000),
      headers:{Authorization:'Bearer '+env.CF_ANALYTICS_TOKEN,'Content-Type':'application/json'},
      body:JSON.stringify({query,variables:{zone,filter}})
    })
    assert(res.ok,'Cloudflare HTTP '+res.status)
    const json = await res.json()
    if (json.errors?.length) throw Error('Cloudflare Analytics: '+String(json.errors[0].message).replaceAll(zone,'[zone]').slice(0,300))
    const zones = json.data?.viewer?.zones
    assert(zones?.length===1 && Array.isArray(zones[0].requests),'Cloudflare did not return the configured zone')
    assert(zones[0].requests.length<1000,'Truncated analytics result')
    rows.push(...zones[0].requests)
  }
  return rows
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const inventory = packages(JSON.parse(readFileSync('releases.json','utf8')).flat())
  const previous = process.argv.includes('--resume') ? JSON.parse(readFileSync('previous.json','utf8')) : null
  const checks=Object.values(JSON.parse(readFileSync('target/downloads/checks.json','utf8'))).flat()
  const range = windowFor(previous, Date.now())
  const stats=snapshot(previous,range,inventory,await analytics(range,inventory.paths,process.env),checks)
  const {markdown,chart,csv}=render(stats)
  const save = (file,data) => writeFileSync('target/downloads/'+file,JSON.stringify(data,null,2)+'\n')
  save('counts.json',stats)
  save('badge.json',{schemaVersion:1,label:'downloads',message:String(stats.total),color:'087e65',namedLogo:'github',logoColor:'white'})
  writeFileSync('target/downloads/README.md',markdown)
  writeFileSync('target/downloads/trend.svg',chart)
  writeFileSync('target/downloads/daily.csv',csv)
  console.log('Downloads: '+stats.total+' | excluded '+total(stats.excluded.github)+' GitHub, '+total(stats.excluded.r2)+' R2')
}
