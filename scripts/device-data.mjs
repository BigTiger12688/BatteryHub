// A human may open a non-draft PR touching only the two kinds of data
// excluded from build.yml's opened trigger. Read JSON blobs, never PR code.
import {writeFileSync,unlinkSync} from "node:fs"
import {execFileSync} from "node:child_process"

const dataPath=path=>/^device-library\/(?:metadata|rules\/issue-[a-z0-9_-]+)\.json$/.test(path)

export async function changes(github,context) {
  const pr=context.payload.pull_request
  const files=await github.paginate(github.rest.pulls.listFiles,{...context.repo,pull_number:pr.number,per_page:100})
  if (!files.length || files.length!==pr.changed_files) throw Error("Review changed or truncated")
  if (files.some(f=>!dataPath(f.filename) || (f.previous_filename && !dataPath(f.previous_filename)))) {
    // The regular Windows job covers mixed code/data PRs.
    if(files.some(f=>!/^device-library\/(?:metadata|rules\/issue-[^/]+)\.json$/.test(f.filename)))
      return []
    throw Error("Invalid device rule path")
  }
  if (files.length>100 || files.some(f=>!["added","modified","removed"].includes(f.status)))
    throw Error("Large migrations and renames require full review")
  return files
}

export async function validate(github,context) {
  const files=await changes(github,context)
  if (!files.length) throw Error("PR files changed during validation")
  for(const file of files) {
    if (file.status==="removed") {
      unlinkSync(file.filename)
      continue
    }
    const {data}=await github.rest.git.getBlob({...context.repo,file_sha:file.sha})
    if (data.encoding!=="base64" || data.size>128*1024) throw Error("Invalid JSON blob")
    const bytes=Buffer.from(data.content,"base64")
    JSON.parse(bytes.toString("utf8"))
    writeFileSync(file.filename,bytes)
  }
  // Only the base-branch validator executes, after all builds have finished.
  execFileSync("target/debug/examples/device_trial.exe",["validate-library"],{
    timeout:30000,stdio:["ignore","pipe","pipe"]
  })
}
