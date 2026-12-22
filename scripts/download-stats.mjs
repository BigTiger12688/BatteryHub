// Public counts only. No visitor data, account identifiers or API responses are persisted.
import assert from 'node:assert/strict'
import { readFileSync, writeFileSync } from 'node:fs'
import { pathToFileURL } from 'node:url'
import { downloads } from './docs/download.js'

const repo = 'BigTiger12688/BatteryHub'
const firstDay = '2026-12-22' // First public mirror sync, UTC.
const day = 86400000
const date = time => new Date(time).toISOString().slice(0,10)
const empty = () => ({installer:0,portable:0})
const total = pair => pair.installer + pair.portable
function add(pair, kind, n) {
  assert(Number.isSafeInteger(n) && n >= 0 && Number.isSafeInteger(pair[kind] + n))
  pair[kind] += n
}

export function packages(releases) {
  const github = empty(), paths = new Map()
  for (const release of releases) {
    for (const [kind,url] of Object.entries(downloads(release))) {
      const asset = release.assets.find(a => a.browser_download_url === url)
      const path = '/software/releases/' + release.tag_name + '/' + asset.name
      assert(!paths.has(path),'Duplicate release asset')
      paths.set(path,kind)
      add(github,kind,asset.download_count)
    }
  }
  assert(paths.size,'No public Windows packages found')
  return {github,paths}
}

// One UTC day per bucket. Replace overlapping days on each run so retries
// and late analytics updates cannot add the same time window twice.
export function windowFor(previous, now) {
  const today = date(now)
  assert(today >= firstDay)
  const earliest = date(Date.parse(today) - 28 * day)
  const last = previous?.through ?? firstDay
  assert(last >= earliest && last <= today, 'Cloudflare history gap. Restore missing daily data before publishing.')
  const start = date(Math.max(Date.parse(firstDay), Date.parse(last) - 2 * day, Date.parse(earliest)))
  return {start,today}
}

export function merge(previous, range, paths, rows) {
  const {start,today} = range
  const days = {}
  for (let t = Date.parse(firstDay); t <= Date.parse(today); t += day) {
    const d = date(t)
    if (d < start) {
      const old = previous.days[d]
      assert(old, 'Incomplete saved Cloudflare history')
      days[d] = empty()
      for (const k of Object.keys(days[d])) add(days[d], k, old[k])
    } else days[d] = empty()
  }
  for (const {count,dimensions:{date:d,clientRequestPath:path}} of rows) {
    assert(d >= start && Object.hasOwn(days,d), 'Unexpected analytics date')
    if (paths.has(path)) add(days[d],paths.get(path),count)
  }
  const r2 = empty()
  for (const pair of Object.values(days)) for (const k of Object.keys(r2)) add(r2,k,pair[k])
  return {through:today,days,r2}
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

export function report(github, r2, through) {
  const sum = {installer:github.installer+r2.installer, portable:github.portable+r2.portable}
  const count = total(sum)
  assert(Number.isSafeInteger(count))
  const row = (name,pair) => '| '+[name,pair.installer,pair.portable,total(pair)].join(' | ')+' |'
  return {count,markdown:[
    '# BatteryHub · Downloads / 下载统计','',
    '| Channel / 渠道 | Installer / 安装包 | Portable / 便携版 | Total / 合计 |',
    '| --- | ---: | ---: | ---: |',
    row('GitHub Releases',github), row('Cloudflare R2',r2), row('**Total / 总计**',sum),'',
    'UTC · '+through+' · [Releases](https://github.com/'+repo+'/releases) · [Workflow](https://github.com/'+repo+'/actions/workflows/download-stats.yml)','',
    '只统计正式版 Windows 安装包和便携版。GitHub 使用发行附件下载计数，R2 从 '+firstDay+' 起统计更新域名上的 GET 200 请求（包含缓存命中）。不含校验、签名、设备库、源码或 R2 分段响应。','',
    '数字可能包含自动更新、重复下载及发布验证请求。Cloudflare 统计可能采样，分段下载可能漏计。下载次数无法代表独立用户或完成安装的人数。','',
    'Stable Windows packages only. GitHub uses release asset counts. R2 counts GET 200 responses on the update domain since '+firstDay+' UTC, including cache hits. Checksums, signatures, device libraries, source archives and R2 range responses are excluded.','',
    'Updates, retries and release verification may count. Cloudflare may sample requests and range downloads may be missed. Counts do not measure unique users or completed installations.',''
  ].join('\n')}
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const {github,paths} = packages(JSON.parse(readFileSync('releases.json','utf8')).flat())
  const previous = process.argv.includes('--resume') ? JSON.parse(readFileSync('previous.json','utf8')) : null
  const range = windowFor(previous, Date.now())
  const stats = merge(previous,range,paths,await analytics(range,paths,process.env))
  const {count,markdown} = report(github,stats.r2,stats.through)
  const save = (file,data) => writeFileSync('target/downloads/'+file,JSON.stringify(data,null,2)+'\n')
  save('counts.json',{...stats,github,total:count})
  save('badge.json',{schemaVersion:1,label:'downloads',message:String(count),color:'087e65',namedLogo:'github',logoColor:'white'})
  writeFileSync('target/downloads/README.md',markdown)
  console.log(markdown)
}
