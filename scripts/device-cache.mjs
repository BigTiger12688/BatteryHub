// Hash committed blobs, not checkout line endings, timestamps or the commit ID.
// Use the same key in sparse Linux intake and full Windows jobs.
import {createHash} from "node:crypto"
import {execFileSync} from "node:child_process"
import {appendFileSync} from "node:fs"
import {pathToFileURL} from "node:url"

export function toolInput(path) {
  if (path.startsWith("src/"))
    return !/^src\/(?:desktop|shell_tray)(?:\/|\.rs$)|^src\/main\.rs$/.test(path) &&
      !/\/README(?:\.[^/]+)?\.md$/.test(path)
  return /^(?:Cargo\.(toml|lock)|build\.rs|rust-toolchain(?:\.toml)?|tauri\.conf\.json|windows-app\.manifest|frontend\/src\/StudioShapes\.json|scripts\/library_files\.rs|examples\/device_(?:request|trial)\.rs)$/.test(path) ||
    /^(?:\.cargo|device-library|icons|keys|capabilities|permissions)\//.test(path) ||
    /^docs\/custom-device\..+\.json$/.test(path)
}

export function toolKey(tree) {
  const hash=createHash("sha256")
  const required=new Set(["Cargo.lock","Cargo.toml","src/lib.rs","examples/device_request.rs",
    "examples/device_trial.rs","device-library/metadata.json","build.rs","scripts/library_files.rs"])
  for (const record of tree.split("\0")) {
    if (!record) continue
    const path=record.slice(record.indexOf("\t")+1)
    if (!toolInput(path)) continue
    hash.update(record).update("\0")
    required.delete(path)
  }
  if (required.size) throw Error("Incomplete device tool tree")
  return "device-tools-v3-Windows-X64-"+hash.digest("hex")
}

if (process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  const tree=execFileSync("git",["ls-tree","-rz","HEAD"],{encoding:"utf8",maxBuffer:16*1024*1024})
  const key=toolKey(tree)
  console.log(key)
  if (process.env.GITHUB_OUTPUT) appendFileSync(process.env.GITHUB_OUTPUT,"key="+key+"\n")
}

// Only a main-branch push or a blank manual run may populate the shared cache.
// No issue body, comment, PR branch or command is forwarded to the builder.
export async function available(github,repo,key) {
  if (!/^device-tools-v3-Windows-X64-[a-f0-9]{64}$/.test(key)) throw Error("Invalid device cache key")
  const {data}=await github.request("GET /repos/{owner}/{repo}/actions/caches",{
    ...repo,ref:"refs/heads/main",key,per_page:100
  })
  return data.actions_caches.some(row=>row.key===key && row.ref==="refs/heads/main" && row.size_in_bytes>0)
}

export async function waitForTools(github,repo,key,sha,sleep=ms=>new Promise(done=>setTimeout(done,ms))) {
  // Give the main build first chance to save both tools before packaging. If
  // the cache was evicted or this push skipped Windows, request one trusted warmup.
  const busy=async(workflow_id,event)=>{
    const {data}=await github.rest.actions.listWorkflowRuns({...repo,workflow_id,event,branch:"main",head_sha:sha,per_page:10})
    return data.workflow_runs.some(run=>["queued","in_progress","waiting","pending","requested"].includes(run.status))
  }
  let started=false
  for(let attempt=0;attempt<60;attempt++){
    if(await available(github,repo,key)) return true
    if (!started && attempt%3===0) {
      if ((await github.rest.git.getRef({...repo,ref:"heads/main"})).data.object.sha!==sha) return false
      if (attempt<24 && await busy("build.yml","push")) {
        console.log("Waiting for main to prepare device tools")
      } else if (!await busy("device-requests.yml","workflow_dispatch")) {
        await github.rest.actions.createWorkflowDispatch({...repo,workflow_id:"device-requests.yml",ref:"main"})
        started=true
        console.log("Requested offline main-branch warmup")
      }
    }
    await sleep(15000)
  }
  return false
}
