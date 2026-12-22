import {test} from 'node:test'
import assert from 'node:assert/strict'
import {analytics, merge, packages, report, windowFor} from './download-stats.mjs'
const tag='v1.2.3', base='BatteryHub-1.2.3-windows-x64'
const path='/software/releases/'+tag+'/'+base
const release={tag_name:tag,draft:false,prerelease:false,assets:
  ['-Setup.exe','.zip','.zip.sha256','-Setup.exe.sha256.sig','.sig','-source.zip','-Setup.exe.bak']
    .map((ext,i)=>({name:base+ext,browser_download_url:'https://github.com/BigTiger12688/BatteryHub/releases/download/'+tag+'/'+base+ext,
      state:'uploaded',size:888,download_count:i+1}))}
const {github,paths}=packages([release,{...release,draft:true},{...release,prerelease:true}])
const range={start:'2026-12-22',today:'2026-12-23'}
const row=(suffix,count,date=range.today)=>({count,dimensions:{date,clientRequestPath:path+suffix}})
test('only exact published package URLs count, never signatures, extra ZIPs or checksums',()=>{
  assert.deepEqual(github,{installer:1,portable:2})
  assert.deepEqual([...paths.keys()],[path+'-Setup.exe',path+'.zip'])
  assert.throws(()=>packages([release,release]))
  const stats=merge(null,range,paths,[row('-Setup.exe',7),row('.zip',3),row('.zip.sha256',50),row('-Setup.exe.sha256.sig',18),row('.sig',55)])
  assert.equal(report(github,stats.r2,stats.through).count,13)
})
test('refreshes replace overlapping UTC days and retain older totals once',()=>{
  const old=merge(null,range,paths,[row('.zip',3,range.start),row('.zip',4)])
  const rows=[row('.zip',6)]
  const next={...range,start:range.today}
  const fresh=merge(old,next,paths,rows)
  assert.equal(fresh.r2.portable,9)
  assert.deepEqual(merge(fresh,next,paths,rows),fresh)
  assert.throws(()=>merge(old,next,paths,[row('.zip',-2)]))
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
