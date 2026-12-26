import {test} from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync,readdirSync} from 'node:fs'
import {route, plan, verifiedRun, decide} from './ci-plan.mjs'

const tree = 'a'.repeat(40), head = 'b'.repeat(40), base = 'c'.repeat(40)
const repo = {owner:'owner',repo:'project'}

test('choose the least expensive sufficient checks', () => {
  const groups={
    light:['scripts/store-submit.ps1','scripts/test-store-submit.ps1','README.md','README.zh-CN.md','NOTICE.md','src/hid/README.md','.github/FUNDING.yml',
      'docs/development.md','docs/dashboard.png','scripts/docs/build.mjs','scripts/ci-plan.mjs',
      '.github/ISSUE_TEMPLATE/device-request.yml','.github/workflows/winget.yml','scripts/download-stats.mjs',
      'scripts/winget.test.mjs','scripts/update-index.mjs','scripts/sync-updates.mjs'],
    web:['docs/help.en.md','docs/help.md','docs/faq.zh-TW.md','docs/tray-dark.png',
      'docs/screenshots-en/notifications.png','scripts/docs/sponsor/index.html','frontend/src/App.tsx',
      'frontend/src/styles.css','frontend/public/batteryhub.svg'],
    tools:['scripts/device-request.mjs','scripts/device-trials.test.mjs','scripts/library.mjs',
      '.github/workflows/device-data.yml'],
    library:['device-library/metadata.json','device-library/rules/issue-12.json'],
    check:['src/assist/guide.en.md','src/foo.rs','examples/device_trial.rs','build.rs','docs/custom-device.input.json',
      'frontend/package-lock.json','Cargo.toml','Cargo.lock','tests/input.json','.github/workflows/build.yml','unknown/new.file'],
    package:['src/desktop/platform/autostart.rs','src/desktop/updates.rs','installer/BatteryHub.nsi','scripts/package.ps1','scripts/test-installer.ps1','scripts/portable.py',
      'scripts/stage-library.ps1','src/desktop/login/migration.rs','src/desktop/setup.rs','frontend/src/setup-languages.tsv']
  }
  for (const [mode,paths] of Object.entries(groups)) for (const path of paths) {
    assert.equal(route([path],'push'),mode,path)
    assert.equal(route([path],'pull_request'),mode==='package'?'check':mode,path)
  }
  assert.equal(route(['NOTICE.md','README.md','README.zh-CN.md'],'push'),'light')
  assert.equal(route(['README.md','frontend/src/App.tsx'],'push'),'web')
  assert.equal(route(['device-library/metadata.json','scripts/device-data.mjs'],'push'),'library')
  assert.equal(route(['frontend/src/App.tsx','scripts/device-data.mjs'],'push'),'check')
  assert.equal(route(['src/main.rs','frontend/src/App.tsx','device-library/metadata.json'],'push'),'check')
  assert.equal(route(['scripts/package.ps1','src/main.rs'],'push'),'package')
})

function checkout(paths, parents=base+' '+head, secondTree=tree) {
  return (...args)=>{
    if (args[0]==='diff') return paths.join('\0')+'\0'
    if (args[0]==='show') return parents
    return args[1]==='HEAD^{tree}' ? tree : secondTree
  }
}

test('PR merge base, old side of renames, multi-commit push and missing history',()=>{
  let args
  const git=(...a)=>{
    if(a[0]==='diff') args=a
    return checkout(['README.md','src/old.rs','docs/new.md'])(...a)
  }
  assert.deepEqual(plan('pull_request','',git),{tree,mode:'check'})
  assert.deepEqual(args,['diff','--name-only','--no-renames','-z','HEAD^1','HEAD','--'])
  assert.equal(plan('push',base,git).mode,'check')
  assert.equal(args[4],base)
  const missing=(cmd)=>{if(cmd==='diff')throw Error('shallow');return tree}
  assert.equal(plan('workflow_dispatch','',missing).mode,'package')
  assert.equal(plan('push','',missing).mode,'package')
  assert.equal(plan('push',base,missing).mode,'package')
  assert.equal(plan('pull_request','',missing).mode,'check')
})

test('only a two-parent merge on the previous main and identical PR head is eligible',()=>{
  const paths=['src/lib.rs']
  assert.deepEqual(plan('push',base,checkout(paths)),{tree,mode:'check',head})
  for (const run of [checkout(paths,base),checkout(paths,head+' '+base),checkout(paths,base+' '+head,base),
    checkout(paths,base+' '+head+' '+tree)]) assert.equal(plan('push',base,run).head,undefined)
  for(const path of ['.github/workflows/build.yml','scripts/package.ps1','scripts/ci-plan.mjs',
    'Cargo.lock','rust-toolchain.toml','.cargo/config.toml','frontend/package-lock.json','installer/a.nsi'])
    assert.equal(plan('push',base,checkout([...paths,path])).head,undefined,path)
})

function fixture() {
  const run={id:42,head_sha:head,event:'pull_request',conclusion:'success',actor:{login:repo.owner},
    head_repository:{full_name:'owner/project'},path:'.github/workflows/build.yml',created_at:new Date().toISOString()}
  const job={head_sha:head,name:'Windows check '+tree,labels:['windows-2025'],conclusion:'success',
    steps:[{name:'Test application without packaging',conclusion:'success'}]}
  const github={rest:{actions:{
    listWorkflowRunsForRepo:async args=>{
      assert.equal(args.head_sha,head)
      return {data:{workflow_runs:[run]}}
    },
    listJobsForWorkflowRun:async args=>{
      assert.equal(args.run_id,run.id)
      return {data:{jobs:[job]}}
    }
  }}}
  return {run,job,github}
}

test('matching PR proof works for initial and reusable workflow checks',async()=>{
  const {github,run,job}=fixture()
  assert.equal(await verifiedRun(github,repo,{head,tree}),42)
  run.path='.github/workflows/pr-updates.yml'
  job.name='build / '+job.name
  assert.equal(await verifiedRun(github,repo,{head,tree}),42)
})

test('reject mismatched, skipped, untrusted, stale or incomplete checks',async()=>{
  for(const override of [{head_sha:base},{event:'push'},{conclusion:'failure'},{actor:{login:'other'}},
    {head_repository:{full_name:'fork/project'}},{created_at:'2020-01-01'},{path:'.github/workflows/other.yml'}]){
    const {github,run}=fixture()
    Object.assign(run,override)
    assert.equal(await verifiedRun(github,repo,{head,tree}),undefined)
  }
  for(const override of [{head_sha:base},{conclusion:'skipped'},{name:'Windows check '+head},{labels:['ubuntu-latest']},
    {steps:[]},{steps:[{name:'Test application without packaging',conclusion:'skipped'}]}]){
    const {github,job}=fixture()
    Object.assign(job,override)
    assert.equal(await verifiedRun(github,repo,{head,tree}),undefined)
  }
})

test('API failure runs checks and a manual request always packages',async()=>{
  const context={repo,eventName:'push',ref:'refs/heads/main'}
  const run=async(github,result)=>{
    const out={}
    const core={info(){},warning(){},setOutput(k,v){out[k]=v}}
    await decide({context,github,core},result)
    return out
  }
  assert.deepEqual(await run({}, {mode:'check',head,tree}),{tree,mode:'check',windows:'true'})
  assert.deepEqual(await run(fixture().github,{mode:'check',head,tree}),{tree,mode:'reuse',verified:'42',windows:'false'})
  context.eventName='workflow_dispatch'
  assert.deepEqual(await run({},plan('workflow_dispatch','',checkout([]))),{tree,mode:'package',windows:'true'})
})

test('artifact and installer are package-only and device cache writes are restricted',()=>{
  const yaml=readFileSync('.github/workflows/build.yml','utf8')
  assert.match(yaml,/name: Test application without packaging\s+if: env.MODE == 'check'\s+run: .* -CheckOnly/)
  assert.match(yaml,/name: Install NSIS\s+if: env.MODE == 'package'/)
  assert.match(yaml,/actions\/upload-artifact@\w+\s+if: env.MODE == 'package'/)
  assert.match(yaml,/name: Share tested tools only from main\s+if: github.event_name == 'push' && github.ref == 'refs\/heads\/main'/)
  assert.doesNotMatch(yaml,/contents: write|gh release|prepare-update\.ps1/)
})

test('CI registers every automation and browser test', () => {
  const workflow=readFileSync('.github/workflows/build.yml','utf8')
  const ui=JSON.parse(readFileSync('frontend/package.json','utf8')).scripts.test
  assert.match(workflow,/working-directory: frontend[\s\S]*?\n +npm test\b/)
  const commands=workflow.split('\n').filter(line=>line.includes('node --test')).join(' ')
  for(const name of readdirSync('scripts').filter(n=>n.endsWith('.test.mjs')))
    assert(commands.split(/\s+/).includes('scripts/'+name),'unregistered '+name)
  for(const name of readdirSync('frontend/tests').filter(n=>n.endsWith('.mjs')))
    assert(ui.split(/\s+/).includes('tests/'+name),'unregistered '+name)
})
