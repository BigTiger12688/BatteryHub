// Run locally after staging. CI can check the commit, but cannot see files left on a developer's PC.
import {execFileSync} from "node:child_process"
import {createHash} from "node:crypto"
import {readFileSync, readdirSync, writeFileSync} from "node:fs"
import {join, resolve} from "node:path"
import {fileURLToPath} from "node:url"
import {deepStrictEqual} from "node:assert"

function git(cwd, ...args) {
  return execFileSync("git", args, {cwd, encoding:"utf8", maxBuffer:16*1024*1024})
}
const fields = s => s.split("\0").filter(Boolean)
export function changes(cwd) {
  return {
    staged: fields(git(cwd,"diff","--cached","--name-only","--no-renames","-z")),
    unstaged: fields(git(cwd,"diff","--name-only","--no-renames","-z")),
    untracked: fields(git(cwd,"ls-files","-o","--exclude-standard","-z"))
  }
}
function check(cwd, clean) {
  const state = changes(cwd)
  console.log(JSON.stringify(state,null,2))
  if (state.unstaged.length || state.untracked.length || (clean && state.staged.length))
    throw Error("Review remaining changes before continuing. No files were staged automatically.")
}
export function review(cwd) {
  const here = git(cwd,"rev-parse","--show-toplevel").trim()
  for (const item of fields(git(cwd,"worktree","list","--porcelain","-z"))) {
    if (!item.startsWith("worktree ")) continue
    const dir = item.slice(9)
    if (dir===here) continue
    try {
      const other=changes(dir)
      if (Object.values(other).some(files=>files.length))
        console.warn("Other worktree, review separately",dir,JSON.stringify(other))
    } catch { console.warn("Could not check worktree",dir) }
  }
  check(cwd,false)
}

const hash = file => createHash("sha256").update(readFileSync(file)).digest("hex")
function report(cwd,dir,exe) {
  const archives=readdirSync(dir).filter(file=>/^BatteryHub-[\w.-]+-windows-x64\.zip$/.test(file))
  if (archives.length!==1) throw Error("Expected one ordinary x64 portable ZIP")
  const archive=archives[0]
  const zipSha256=hash(join(dir,archive))
  if (readFileSync(join(dir,archive+".sha256"),"utf8").trim()!==zipSha256+"  "+archive)
    throw Error("Portable ZIP checksum mismatch")
  const exeSha256=hash(exe ?? join(dir,archive.slice(0,-4),"BatteryHub.exe"))
  if (!exe && exeSha256!==hash(join(cwd,"target/release/BatteryHub.exe")))
    throw Error("Staged executable differs from the release build")
  return {commit:git(cwd,"rev-parse","HEAD").trim(),tree:git(cwd,"rev-parse","HEAD^{tree}").trim(),archive,zipSha256,exeSha256}
}
export function record(cwd,dir,expectedCommit) {
  check(cwd,true)
  const manifest=report(cwd,dir)
  if (expectedCommit && expectedCommit!==manifest.commit)
    throw Error("Checkout differs from the workflow commit")
  writeFileSync(join(dir,"integration.json"),JSON.stringify(manifest,null,2)+"\n")
}
export function verify(cwd,dir,exe) {
  if (!exe) throw Error("Expected extracted executable path")
  const manifest=JSON.parse(readFileSync(join(dir,"integration.json"),"utf8"))
  deepStrictEqual(report(cwd,dir,exe),manifest)
  console.log("Verified",manifest)
}
if (process.argv[1] && resolve(process.argv[1])===fileURLToPath(import.meta.url)) {
  const [mode,dir,exe]=process.argv.slice(2)
  const cwd=git(process.cwd(),"rev-parse","--show-toplevel").trim()
  if (!mode) review(cwd)
  else if (mode==="--record" && dir) record(cwd,dir,process.env.GITHUB_SHA)
  else if (mode==="--verify" && dir && exe) verify(cwd,dir,exe)
  else throw Error("Use no arguments, --record DIR or --verify DIR EXE")
}
