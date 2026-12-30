import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { appendFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join } from 'node:path'
import { describe, digest, merge, prepare, publicKey, publishMirror } from './update-index.mjs'

const repo = 'BigTiger12688/BatteryHub'
const origin = 'https://update.tiger007.com/'
const env = process.env
const mode = process.argv[2]
assert(['verify','github','r2'].includes(mode))
if (mode !== 'verify') {
  assert.equal(env.GITHUB_ACTIONS,'true')
  assert.equal(env.GITHUB_REPOSITORY,repo)
}
const tmp = mkdtempSync(join(tmpdir(),'batteryhub-sync-'))
// Only record real package transfers. Local rechecks and manifests do not count.
function receipt(channel,name,tag) {
  const hit=name.match(/^BatteryHub-(\d+\.\d+\.\d+)-windows-x64(-Setup\.exe|\.zip|\.zstd\.zip)$/)
  if (hit) console.log('Package read '+channel+' '+tag+' '+({'.zip':'portable','.zstd.zip':'zstd','-Setup.exe':'installer'})[hit[2]])
}
const run = (program,args,options={}) => execFileSync(program,args,{
  encoding:'utf8',maxBuffer:8*1024*1024,stdio:['pipe','pipe','pipe'],...options
})
function api(path, body, method='POST') {
  const args = ['api','repos/' + repo + '/' + path]
  if (body) args.push('--method',method,'--input','-')
  return JSON.parse(run('gh',args,{input:body && JSON.stringify(body)}))
}

function github(spec,contents,entry,key) {
  const ref = 'heads/' + spec.branch
  const head = api('git/matching-refs/' + ref).find(r => r.ref === 'refs/' + ref)?.object.sha
  const base = head && api('git/commits/' + head).tree.sha
  const paths = new Map()
  if (base) {
    const tree = api('git/trees/' + base + '?recursive=1')
    assert(!tree.truncated)
    for (const file of tree.tree) paths.set(file.path,file.sha)
  }
  function blob(path) {
    const file = api('git/blobs/' + paths.get(path))
    assert(file.size <= 16384 && file.encoding === 'base64')
    return Buffer.from(file.content,'base64')
  }
  // Keep older clients on their own format. They reject standalone rule documents.
  const prefix = spec.index.slice(0, spec.index.lastIndexOf('/') + 1)
  const old = paths.has(spec.index) && blob(spec.index)
  let current = old && JSON.parse(old)
  if (!current && spec.product === 'device-library' && paths.has(prefix + 'manifest.json')) {
    current = {schema:1,manifest:blob(prefix + 'manifest.json').toString(),signature:blob(prefix + 'manifest.json.sig').toString('hex')}
  }
  const index = merge(spec,entry,current,key)
  if (!index) {
    appendFileSync(env.GITHUB_ENV, 'SKIP_OLDER_MIRROR=true\n')
    return console.log('Newer index already published')
  }
  const bytes = Buffer.from(JSON.stringify(index) + '\n')
  if (old && old.equals(bytes) && (spec.product === 'software' ||
      spec.files.every(name => paths.has(prefix + name) && api('git/blobs/' + paths.get(prefix + name)).content.replace(/\s/g,'') === contents.get(name).toString('base64')))) {
    return console.log('GitHub index already synchronized')
  }
  const files = new Map([[spec.index,bytes]])
  // Publish the signed envelope and all its files in the same atomic tree.
  if (spec.product === 'device-library') for (const file of spec.files) files.set(prefix + file,contents.get(file))
  const tree = Array.from(files,([path,data]) => ({
    path,mode:'100644',type:'blob',
    sha:api('git/blobs',{content:data.toString('base64'),encoding:'base64'}).sha
  }))
  const treeId = api('git/trees',{base_tree:base,tree}).sha
  const commit = api('git/commits',{message:'Sync verified ' + spec.tag,tree:treeId,parents:head?[head]:[]})
  if (head) api('git/refs/' + ref,{sha:commit.sha,force:false},'PATCH')
  else api('git/refs',{ref:'refs/' + ref,sha:commit.sha})
  console.log('Published ' + spec.branch + ' at ' + commit.sha)
}

function r2(tag) {
  const bucket = env.R2_BUCKET_NAME || 'batteryhub'
  assert.match(env.R2_ACCOUNT_ID,/^[a-f0-9]{32}$/i)
  assert.match(bucket,/^[a-z0-9][a-z0-9-]{1,61}[a-z0-9]$/)
  assert(env.AWS_ACCESS_KEY_ID && env.AWS_SECRET_ACCESS_KEY,'Missing R2 access keys')
  const endpoint = 'https://' + env.R2_ACCOUNT_ID + '.r2.cloudflarestorage.com'
  const aws = (op,path,...args)=>run('aws',['s3api',op,'--endpoint-url',endpoint,'--bucket',bucket,'--key',path,...args])
  return {
    read(path) {
      const file=join(tmp,'previous')
      try { aws('get-object',path,file) }
      catch(e) {
        if (/\((NoSuchKey|404)\)/.test(String(e.stderr))) return null
        throw e
      }
      return readFileSync(file)
    },
    upload(path,bytes,pointer) {
      const file=join(tmp,'upload')
      writeFileSync(file,bytes)
      const type = path.endsWith('.json') ? 'application/json' : 'application/octet-stream'
      const cache = pointer ? 'no-store, max-age=0' : 'public, max-age=31536000, immutable'
      aws('put-object',path,'--body',file,'--content-type',type,'--cache-control',cache)
      console.log('Uploaded ' + path)
    },
    async check(path,bytes) {
      for (let attempt=1;attempt<=4;attempt++) {
        try {
          const response=await fetch(origin + path, {redirect:'error',signal:AbortSignal.timeout(60000)})
          assert.equal(response.status,200)
          const got=Buffer.from(await response.arrayBuffer())
          receipt('r2',path.split('/').at(-1),tag)
          assert.equal(digest(got),digest(bytes))
          return
        } catch {
          if (attempt===4) throw Error('Public verification failed for ' + path)
          await new Promise(resolve=>setTimeout(resolve, 2000*attempt))
        }
      }
    }
  }
}

try {
  const tag = env.RELEASE_TAG || api('releases/latest').tag_name
  const release = api('releases/tags/' + describe(tag).tag)
  const spec = describe(tag, release.assets.map(asset => asset.name))
  assert(!release.draft && release.published_at && release.tag_name === tag,'Expected a published release')
  if (spec.product === 'software') assert.equal(release.prerelease,spec.preview,'Tag/channel mismatch')
  const keyName = spec.product === 'software' ? 'software' : 'library'
  const key = publicKey(readFileSync(new URL('../keys/' + keyName + '.pub',import.meta.url),'ascii').trim())
  for (const name of spec.files) {
    const files=release.assets.filter(f=>f.name===name)
    assert(files.length===1 && files[0].state==='uploaded' && files[0].size > 0 && files[0].size <= 134217728,'Missing or invalid ' + name)
  }
  // The second stage reuses the first stage's bytes on this runner. Always
  // repeat metadata, digest and publisher checks before uploading the mirror.
  const staging=env.RUNNER_TEMP && join(env.RUNNER_TEMP,'batteryhub-published',tag)
  const reuse=mode==='r2' && staging && env.BATTERYHUB_STAGED===tag
  const dir=reuse?staging:tmp
  if (!reuse) {
    run('gh',['release','download',tag,'--repo',repo,'--dir',dir,...spec.files.flatMap(name=>['--pattern',name])])
    for (const name of spec.files) receipt('github',name,tag)
  }
  const contents=new Map(spec.files.map(name=>{
    const bytes=readFileSync(join(dir,name))
    const meta=release.assets.find(a=>a.name===name)
    assert.equal(meta.size,bytes.length)
    if (meta.digest) assert.equal('sha256:'+digest(bytes),meta.digest)
    return [name,bytes]
  }))
  const entry=prepare(spec,contents,key)
  console.log('Verified ' + tag + ' including ' + contents.size + ' published assets')
  if (mode==='github') {
    github(spec,contents,entry,key)
    if (staging) {
      mkdirSync(staging,{recursive:true})
      for (const [name,bytes] of contents) writeFileSync(join(staging,name),bytes)
      appendFileSync(env.GITHUB_ENV,'BATTERYHUB_STAGED='+tag+'\n')
    }
  }
  if (mode==='r2') {
    const updated=await publishMirror(spec,contents,entry,key,r2(tag))
    console.log(updated?'R2 public downloads verified':'Newer R2 index already published')
  }
  if (mode==='verify') console.log(JSON.stringify(merge(spec,entry,null,key)))
} finally {
  rmSync(tmp,{recursive:true,force:true})
}
