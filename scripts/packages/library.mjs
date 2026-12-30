import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { appendFileSync, writeFileSync, existsSync, mkdtempSync, readFileSync, rmSync } from 'node:fs'
import { tmpdir } from 'node:os'
import { join, resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import { describe, digest, prepare, publicKey } from '../update-index.mjs'

const repo = 'BigTiger12688/BatteryHub'
const registry = 'ghcr.io/bigtiger12688/batteryhub-device-library'
const type = 'application/vnd.batteryhub.device-library.v1'
const prefix = 'org.opencontainers.image.'
const sha = bytes => 'sha256:' + digest(bytes)
const key = publicKey(readFileSync(new URL('../../keys/library.pub', import.meta.url),'ascii').trim())

export function library(tag) {
  const spec = describe(tag)
  assert.equal(spec.product, 'device-library', 'Expected a device library release')
  return {...spec, version:spec.rank[0], label:'v' + spec.rank[0]}
}

export function checkAssets(spec, release, files) {
  assert(!release.draft && release.tag_name === spec.tag && Number.isFinite(Date.parse(release.published_at)), 'Not a published release')
  for (const name of spec.files) {
    const matches = release.assets.filter(a => a.name === name)
    assert(matches.length === 1 && matches[0].state === 'uploaded', 'Missing or duplicate ' + name)
    const bytes = files.get(name)
    assert.equal(matches[0].size, bytes.length)
    if (matches[0].digest) assert.equal(matches[0].digest, sha(bytes))
  }
  return JSON.parse(prepare(spec,files,key).manifest)
}

// An existing version tag must point at the identical artifact. A replay of
// an older release may backfill its version tag but cannot roll latest back.
export function promotion(spec, latest, current, expected, newest) {
  if (current) assert.equal(sha(current),expected,'Version tag already contains a different artifact')
  if (!latest) return newest === spec.version
  const meta = JSON.parse(latest)
  assert.equal(meta.artifactType,type)
  const existing = library('device-library-' + meta.annotations[prefix+'version'])
  if (existing.version === spec.version) assert.equal(sha(latest),expected,'Conflicting latest tag')
  return newest === spec.version && existing.version < spec.version
}

function run(program, args, cwd) {
  return execFileSync(program,args,{cwd,stdio:'pipe',maxBuffer:16*1024*1024,timeout:120000})
}

function publish(spec, cwd, local) {
  const api = path => JSON.parse(run('gh',['api','repos/'+repo+'/'+path],cwd))
  const release = api('releases/tags/'+spec.tag)
  const files = new Map(spec.files.map(name => {
    const assets = release.assets.filter(a=>a.name===name)
    assert(assets.length===1 && assets[0].size>0 && assets[0].size<=8388608, 'Invalid release asset '+name)
    const data = run('gh',['api','repos/'+repo+'/releases/assets/'+assets[0].id,'-H','Accept: application/octet-stream'],cwd)
    return [name,data]
  }))
  const manifest = checkAssets(spec,release,files)
  console.log('Verified signed library', manifest.version, manifest.count, 'rules', manifest.sha256)
  const oras = (...args) => run('oras',args,cwd)
  const target = local ? 'registry' : registry
  const options = local ? ['--oci-layout'] : []
  const tag = spec.label
  const meta = {
    title:'BatteryHub Device Library', version:tag, created:release.published_at,
    source:'https://github.com/'+repo,
    url:'https://github.com/'+repo+'/releases/tag/'+spec.tag,
    description:'Signed device profiles for BatteryHub on Windows. Download with ORAS.',
    licenses:'GPL-3.0-or-later',
  }
  const from = 'source:'+tag
  for (const [name,data] of files) writeFileSync(join(cwd,name),data)
  oras('push','--oci-layout',from,'--artifact-type',type,
    ...Object.entries(meta).flatMap(([k,v])=>['--annotation',prefix+k+'='+v]),
    ...spec.files.map(name=>name+(name.endsWith('.sig')?':application/octet-stream':':application/json')))
  const built = oras('manifest','fetch','--oci-layout',from)
  const expected = sha(built)
  function fetchTag(label) {
    if (local && !existsSync(join(cwd,target,'oci-layout'))) return null
    try { return oras('manifest','fetch',...options,target+':'+label) }
    catch (error) {
      // Never interpret network, authorization or server errors as an absent tag.
      if (/(?:^|: )(?:not found|manifest unknown|name unknown)\s*$/i.test(error.stderr?.toString())) return null
      throw error
    }
  }
  function verify(label) {
    const raw = fetchTag(label)
    assert(raw && sha(raw)===expected,'Unexpected package digest for '+label)
    const layers = JSON.parse(raw).layers
    assert.equal(layers.length,files.size)
    for (const [name,data] of files) {
      const layer = layers.find(l=>l.annotations[prefix+'title']===name)
      assert(layer && layer.digest===sha(data) && layer.size===data.length,'Unexpected layer '+name)
      const bytes = oras('blob','fetch',...options,'--output','-',target+'@'+layer.digest)
      assert(bytes.equals(data),'Readback mismatch '+name)
    }
    console.log('Verified '+target+':'+label+'@'+expected)
  }
  const releases = JSON.parse(run('gh',['api','--paginate','--slurp','repos/'+repo+'/releases?per_page=100'],cwd)).flat()
  const newest = Math.max(...releases.filter(r=>!r.draft && r.published_at && /^device-library-v[1-9]\d*$/.test(r.tag_name))
    .map(r=>library(r.tag_name).version))
  assert(newest>=spec.version,'Published library missing from release list')
  const current = fetchTag(tag)
  const promote = promotion(spec,fetchTag('latest'),current,expected,newest)
  if (!current) oras('cp','--from-oci-layout',...(local?['--to-oci-layout']:[]),from,target+':'+tag)
  verify(tag)
  if (promote) oras('tag',...options,target+'@'+expected,'latest')
  if (newest===spec.version) verify('latest')
  if (!local) appendFileSync(process.env.GITHUB_STEP_SUMMARY,
    'Published and checked '+target+':'+tag+' ('+manifest.count+' rules). Digest '+expected+'\n')
}

if (process.argv[1] && pathToFileURL(resolve(process.argv[1])).href===import.meta.url) {
  const local = process.argv[2]==='check'
  if (!local) {
    assert.equal(process.argv[2],'publish')
    assert.equal(process.env.GITHUB_ACTIONS,'true')
    assert.equal(process.env.GITHUB_REPOSITORY,repo)
  }
  const dir = mkdtempSync(join(tmpdir(),'batteryhub-oci-'))
  try {
    const spec = library(process.argv[3])
    publish(spec,dir,local)
  } finally { rmSync(dir,{recursive:true,force:true}) }
}
