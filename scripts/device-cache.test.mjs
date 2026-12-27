import {test} from "node:test"
import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {available,toolKey,waitForTools} from "./device-cache.mjs"
import {changes} from "./device-data.mjs"
import {readFileSync} from "node:fs"

const tree=execFileSync("git",["ls-tree","-rz","HEAD"],{encoding:"utf8",maxBuffer:16*1024*1024})
const key=toolKey(tree),sha="f".repeat(40)
const repo={owner:"owner",repo:"project"}

test("key includes tool and library dependencies, not unrelated commits or desktop files",()=>{
  assert.match(key,/^device-tools-v3-Windows-X64-[a-f0-9]{64}$/)
  for (const file of ["src/hid/requests.rs","src/hid/custom.rs","build.rs","device-library/metadata.json",
    "device-library/rules/1234-ABCD.json","src/lang/labels.tsv","Cargo.lock","examples/device_trial.rs",
    "scripts/library_files.rs","docs/custom-device.earbuds.json","keys/library.pub",".cargo/config.toml",
    "windows-app.manifest","frontend/src/StudioShapes.json","src/assist/guide.en.md"])
    assert.notEqual(toolKey(tree+"100644 blob "+sha+"\t"+file+"\0"),key,file)
  for (const file of ["README.md","src/hid/README.en.md","src/lang/README.md","src/lang/README.en.md",
    "CONTRIBUTORS.md",".all-contributorsrc","docs/development.md","frontend/src/Settings.tsx","src/desktop/view.rs",
    "src/shell_tray.rs","src/main.rs","scripts/device-request.mjs","scripts/device-trials.test.mjs"])
    assert.equal(toolKey(tree+"100644 blob "+sha+"\t"+file+"\0"),key,file)
  assert.throws(()=>toolKey(""),/Incomplete/)
})

function fake() {
  const state={cache:[],running:false,smoke:false,dispatches:[],current:sha,ticks:0}
  const github={
    request:async(route,args)=>{
      assert.equal(route,"GET /repos/{owner}/{repo}/actions/caches")
      assert.equal(args.ref,"refs/heads/main")
      assert.equal(args.key,key)
      return {data:{actions_caches:state.cache}}
    },
    rest:{
      git:{getRef:async()=>({data:{object:{sha:state.current}}})},
      actions:{
        listWorkflowRuns:async args=>{
          assert.equal(args.head_sha,sha)
          const busy=args.event==="push"?state.running:state.smoke
          return {data:{workflow_runs:[{status:busy?"in_progress":"completed"}]}}
        },
        createWorkflowDispatch:async args=>{state.dispatches.push(args);state.smoke=true}
      }
    }
  }
  const hit={key,ref:"refs/heads/main",size_in_bytes:123}
  const run=(after=2)=>waitForTools(github,repo,key,sha,async()=>{
    if(++state.ticks===after)state.cache.push(hit)
  })
  return {state,run,github,hit}
}

test("only an exact nonempty main entry can suppress warmup",async()=>{
  const {state,run,github,hit}=fake()
  state.cache=[{...hit,key:key+"-other"},{...hit,ref:"refs/pull/7/merge"},{...hit,size_in_bytes:0}]
  assert.equal(await available(github,repo,key),false)
  await assert.rejects(available(github,repo,"main"),/Invalid/)
  state.cache.push(hit)
  assert.ok(await run())
  assert.equal(state.ticks,0)
  assert.equal(state.dispatches.length,0)
})
test("wait for a push or an existing manual run before dispatching",async()=>{
  for(const field of ["running","smoke"]){
    const {state,run}=fake()
    state[field]=true
    assert.ok(await run(5))
    assert.equal(state.dispatches.length,0)
  }
})
test("a cold cache dispatches only an input-free main run, retries are bounded",async()=>{
  const {state,run}=fake()
  assert.ok(await run(7))
  assert.deepEqual(state.dispatches,[{...repo,workflow_id:"device-requests.yml",ref:"main"}])
  const slow=fake()
  slow.state.running=true
  assert.equal(await slow.run(Infinity),false)
  assert.equal(slow.state.ticks,60)
  assert.equal(slow.state.dispatches.length,1)
  const stale=fake()
  stale.state.current="b".repeat(40)
  assert.equal(await stale.run(),false)
  assert.deepEqual(stale.state.dispatches,[])
})
test("a second cache waiter coalesces with the first manual build",async()=>{
  const f=fake()
  const warm=async()=>waitForTools(f.github,repo,key,sha,async()=>{
    if(!f.state.ticks++)assert.ok(await f.run(2))
  })
  assert.ok(await warm())
  assert.equal(f.state.dispatches.length,1)
})

test("data-only check never accepts source code or renames as library JSON",async()=>{
  const context={repo,payload:{pull_request:{number:5,changed_files:1}}}
  const review=(filename,status="modified")=>changes({paginate:async()=>[{filename,status}],rest:{pulls:{}}},context)
  assert.equal((await review("device-library/metadata.json")).length,1)
  assert.equal((await review("device-library/rules/issue-8-abcd-1234-0001.json")).length,1)
  for(const path of ["build.rs","device-library/rules/issue-1/other.json",".github/workflows/build.yml"])
    assert.deepEqual(await review(path),[])
  await assert.rejects(review("device-library/rules/issue-1.json","renamed"),/renames/)
  context.payload.pull_request.changed_files=2
  await assert.rejects(review("device-library/metadata.json"),/truncated/)
})

test("ready and update events run the standard PR checks without any path exclusion",()=>{
  const workflow=file=>readFileSync(".github/workflows/"+file+".yml","utf8")
  assert.match(workflow("build"),/types: \[opened\][\s\S]*paths-ignore:[\s\S]*workflow_call:/)
  assert.match(workflow("pr-updates"),/types: \[synchronize, reopened, ready_for_review\][\s\S]*uses: \.\/\.github\/workflows\/build.yml/)
  assert.doesNotMatch(workflow("pr-updates"),/paths/)
  assert.doesNotMatch(workflow("device-data"),/pull_request\.head|secrets\.|: write/)
  assert.match(workflow("device-data"),/pull_request\.base\.sha/)
  assert.match(workflow("device-requests"),/github.event_name == 'workflow_dispatch' && steps.classifier.outputs.cache-hit != 'true'/)
})
