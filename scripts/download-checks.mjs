// Keep receipts for our two publishing workflows, never the logs themselves.
// An attempt is read once. Re-running a release actually fetches packages again.
import {execFileSync} from 'node:child_process'
import {readFileSync,writeFileSync,existsSync} from 'node:fs'
import {pathToFileURL} from 'node:url'
import assert from 'node:assert/strict'

export function receipts(workflow, log) {
  const result=[]
  const legacy=[]
  let mirrorTag
  for (const line of log.split(/\r?\n/)) {
    // gh may label older steps UNKNOWN STEP. The workflow, job and exact
    // machine-generated message identify the operation in either format.
    const [job,,entry]=line.split('\t')
    const match=entry?.match(/^(\d{4}-\d\d-\d\d)T[0-9:.]+Z (.+)$/)
    if (!match) continue
    const [,day,message]=match
    if (workflow==='docs.yml' && job==='build') {
      const store=message.match(/^Verified store\/(\d+\.\d+\.\d+)\/BatteryHub-\1-windows-x64-Setup\.exe$/)
      if (store) result.push([day,'github','v'+store[1],'installer'])
    }
    if (workflow!=='sync-updates.yml' || job!=='synchronize') continue
    const hit=message.match(/^Package read (github|r2) ([vV]\d+\.\d+\.\d+) (installer|portable|zstd)$/)
    if (hit) result.push([day,...hit.slice(1)])
    // Pre-receipt versions downloaded both packages separately in each stage.
    const verified=message.match(/^Verified ([vV]\d+\.\d+\.\d+) including 5 published assets$/)
    if (verified) {
      mirrorTag=verified[1]
      for (const kind of ['installer','portable']) legacy.push([day,'github',verified[1],kind])
    }
    if (mirrorTag && message==='R2 public downloads verified') {
      for (const kind of ['installer','portable']) legacy.push([day,'r2',mirrorTag,kind])
      mirrorTag=null
    }
  }
  return result.length ? result : legacy
}

const gh=(...args)=>execFileSync('gh',args,{
  stdio:['ignore','pipe','pipe'],encoding:'utf8',maxBuffer:48*1024*1024,timeout:60000
})
if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const checks=existsSync('checks.json') ? JSON.parse(readFileSync('checks.json','utf8')) : {}
  for (const workflow of ['docs.yml','sync-updates.yml']) {
    const url='repos/BigTiger12688/BatteryHub/actions/workflows/'+workflow+'/runs?per_page=100'
    const pages=JSON.parse(gh('api','--paginate','--slurp',url))
    for (const run of pages.flatMap(p=>p.workflow_runs)) {
      if (run.created_at<'2026-12-21T09:14:39Z' || run.status!=='completed') continue
      if (!(run.head_branch==='main' && ['push','workflow_dispatch'].includes(run.event)) &&
          !(workflow==='sync-updates.yml' && run.event==='release' && /^[vV]\d+\.\d+\.\d+$/.test(run.head_branch))) continue
      assert(Number.isSafeInteger(run.id) && Number.isSafeInteger(run.run_attempt))
      for (let attempt=1;attempt<=run.run_attempt;attempt++) {
        const key=run.id+'-'+attempt
        if (Object.hasOwn(checks,key)) continue
        if (['skipped','cancelled'].includes(run.conclusion) && attempt===run.run_attempt) continue
        const log=gh('run','view',String(run.id),'--attempt',String(attempt),'--log')
        checks[key]=receipts(workflow,log)
        console.log('Checked '+key+' · '+checks[key].length+' package requests')
      }
    }
  }
  writeFileSync('target/downloads/checks.json',JSON.stringify(checks,null,2)+'\n')
}
