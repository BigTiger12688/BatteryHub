import {test} from 'node:test'
import assert from 'node:assert/strict'
import {analytics, snapshot, packages, windowFor} from './download-stats.mjs'
import {receipts} from './download-checks.mjs'
import {render} from './download-report.mjs'
const tag='v1.2.3', base='BatteryHub-1.2.3-windows-x64'
const path='/software/releases/'+tag+'/'+base
const release={published_at:'2026-12-23T00:00:00Z',tag_name:tag,draft:false,prerelease:false,assets:
  ['-Setup.exe','.zip','.zip.sha256','-Setup.exe.sha256.sig','.sig','-source.zip','-Setup.exe.bak']
    .map((ext,i)=>({id:i+1,created_at:'2026-12-23T00:00:00Z',name:base+ext,browser_download_url:'https://github.com/BigTiger12688/BatteryHub/releases/download/'+tag+'/'+base+ext,
      state:'uploaded',size:888,download_count:i+1}))}
test('uppercase release counts lowercase R2 objects against the same version',()=>{
  const upper = {...release,tag_name:'V1.2.3',assets:release.assets.map(a=>({...a,browser_download_url:a.browser_download_url.replace(tag,'V1.2.3')}))}
  const stats=snapshot(null,range,packages([upper]),[row('.zip',3)],[[range.today,'r2','V1.2.3','portable']])
  assert.equal(stats.versions['V1.2.3'].r2.portable,2)
})
const inventory=packages([release,{...release,draft:true},{...release,prerelease:true}])
const {github,paths}=inventory
const range={start:'2026-12-22',today:'2026-12-23'}
const row=(suffix,count,date=range.today)=>({count,dimensions:{date,clientRequestPath:path+suffix}})
test('only exact published package URLs count, never signatures, extra ZIPs or checksums',()=>{
  assert.deepEqual(github,{installer:1,portable:2})
  assert.deepEqual([...paths.keys()],[path+'-Setup.exe',path+'.zip'])
  assert.throws(()=>packages([release,release]))
  const stats=snapshot(null,range,inventory,[row('-Setup.exe',7),row('.zip',3),row('.zip.sha256',50),row('-Setup.exe.sha256.sig',18),row('.sig',55)],[])
  assert.equal(stats.total,13)
})
test('Zstandard downloads share portable totals but not counters or verification deductions',()=>{
  const extra = ['.zstd.zip','.zstd.zip.sha256'].map((suffix,i)=>({
    ...release.assets[1], id:20+i, name:base+suffix, download_count:5+i,
    browser_download_url:release.assets[1].browser_download_url.replace(/\.zip$/,suffix)
  }))
  const both = packages([{...release,assets:[...release.assets,...extra]}])
  assert.deepEqual(both.github,{installer:1,portable:7})
  const checks = ['r2','github'].map(channel=>[range.today,channel,tag,'zstd'])
  const rows=[row('.zip',2),row('.zstd.zip.sha256',99)]
  const first=snapshot(null,range,both,rows,checks)
  assert.equal(first.github.portable,6)
  assert.equal(first.r2.portable,2)
  const next=snapshot(first,range,both,[...rows,row('.zstd.zip',3)],checks)
  assert.equal(next.github.portable,6)
  assert.equal(next.r2.portable,4)
  assert.equal(next.total,11)
})
test('refreshes replace overlapping UTC days and retain older totals once',()=>{
  const old=snapshot(null,range,inventory,[row('.zip',3,range.start),row('.zip',4)],[])
  const rows=[row('.zip',6)]
  const next={...range,start:range.today}
  const fresh=snapshot(old,next,inventory,rows,[])
  assert.equal(fresh.r2.portable,9)
  assert.deepEqual(snapshot(fresh,next,inventory,rows,[]),fresh)
  assert.throws(()=>snapshot(old,next,inventory,[row('.zip',-2)],[]))
  assert.throws(()=>windowFor(old,Date.parse('2027-02-24')))
  assert.deepEqual(windowFor(null,Date.parse(range.today)),range)
})
test('Cloudflare requests are limited to mirror package GET 200 responses',async()=>{
  const env={CF_ZONE_ID:'a'.repeat(32),CF_ANALYTICS_TOKEN:'test'}
  const request=async(url,options)=>{
    const {filter}=JSON.parse(options.body).variables
    assert.equal(filter.clientRequestHTTPHost,'update.tiger007.com')
    assert.equal(filter.clientRequestHTTPMethodName,'GET')
    assert.equal(filter.edgeResponseStatus,200)
    assert.equal(filter.requestSource,'eyeball')
    assert.deepEqual(filter.clientRequestPath_in,[...paths.keys()])
    return Response.json({data:{viewer:{zones:[{requests:[row('.zip',7)]}]}}})
  }
  assert.deepEqual(await analytics(range,paths,env,request),[row('.zip',7)])
  for (const json of [{errors:[{message:'permission denied'}]}, {data:{viewer:{zones:[]}}}])
    await assert.rejects(analytics(range,paths,env,async()=>Response.json(json)))
})
test('trusted release and Store steps produce receipts, not uploads or shell echoes',()=>{
  const line=message=>'synchronize\tUNKNOWN STEP\t2026-12-23T01:02:03.002Z '+message
  const log=['Verified v1.2.3 including 5 published assets','Verified v1.2.3 including 5 published assets',
    'Uploaded software/releases/v1.2.3/'+base+'.zip','R2 public downloads verified'].map(line)
  assert.equal(receipts('sync-updates.yml',log.join('\n')).length,6)
  log.push(line('Package read github v1.2.3 portable'),line('Package read r2 v1.2.3 installer'))
  assert.deepEqual(receipts('sync-updates.yml',log.join('\n')),[[range.today,'github',tag,'portable'],[range.today,'r2',tag,'installer']])
  assert.deepEqual(receipts('sync-updates.yml',line('Package read github V1.2.3 zstd')),[[range.today,'github','V1.2.3','zstd']])
  const store=line('Verified store/1.2.3/'+base+'-Setup.exe').replace('synchronize','build')
  assert.equal(receipts('docs.yml',store).length,1)
  assert.equal(receipts('docs.yml',line('Verified cached installer for 1.2.3').replace('synchronize','build')).length,0)
  assert.equal(receipts('docs.yml',store.replace('Verified','echo Verified')).length,0)
})
test('daily and version totals, exclusions and CSV agree after repeat sync and rollover',()=>{
  const checks=[[range.today,'github',tag,'portable'],[range.today,'r2',tag,'installer'],
    [range.today,'r2','v2.0.0','portable'],[range.start,'r2',tag,'installer']]
  const rows=[row('-Setup.exe',5),row('.zip',3)]
  const a=snapshot(null,range,inventory,rows,checks)
  assert.equal(a.total,9)
  assert.deepEqual(a.days[range.today].github,{installer:1,portable:1})
  assert.deepEqual(a.versions[tag].r2,{installer:4,portable:3})
  assert.deepEqual(snapshot(a,range,inventory,rows,checks),a)
  const tomorrow={start:'2026-12-24',today:'2026-12-24'}
  const b=snapshot(a,tomorrow,inventory,[],checks)
  assert.equal(b.total,9)
  const {markdown,csv,chart}=render(b)
  assert.match(csv,/2026-12-23,v1.2.3,1,1,4,3,9,observed/)
  assert.match(markdown,/v1.2.3.*2 \| 7 \| 5 \| 4 \| 9/)
  assert.ok(!/NaN|Infinity/.test(chart))
})
test('old totals are not new downloads. Late checks and asset replacements do not go negative',()=>{
  const old=packages([{...release,published_at:'2026-12-21'}])
  const a=snapshot(null,range,old,[],[])
  assert.deepEqual(a.baseline,github)
  assert.equal(a.days[range.today].github.installer,0)
  old.assets[0].raw+=2
  const b=snapshot(a,range,old,[],[])
  const c=snapshot(b,range,old,[],[[range.today,'github',tag,'installer']])
  assert.equal(c.days[range.today].github.installer,1)
  old.assets[0].id+=100
  old.assets[0].raw=0
  assert.equal(snapshot(c,range,old,[],[]).days[range.today].github.installer,0)
})
