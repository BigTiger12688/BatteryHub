import test from 'node:test'
import assert from 'node:assert/strict'
import { library, promotion, checkAssets } from './library.mjs'
import { digest } from '../update-index.mjs'
import { guard } from './check-version.mjs'

const candidate = library('device-library-v9')
const oci = label => Buffer.from(JSON.stringify({
  artifactType:'application/vnd.batteryhub.device-library.v1',
  annotations:{'org.opencontainers.image.version':label},
}))
const v9 = oci('v9')
const expected = 'sha256:' + digest(v9)

test('signed and bundled libraries cannot silently diverge under one version', () => {
  const bytes = JSON.stringify({version:9,rules:[]})
  const published = [{published_at:'2026-12-28',tag_name:candidate.tag,
    assets:[{name:'library.json',digest:'sha256:'+digest(bytes)}]}]
  assert(guard(bytes,published,'software'))
  assert.throws(()=>guard(bytes,published,'library'),/already published/)
  assert.throws(()=>guard(bytes+' ',published,'software'),/Increment/)
  assert.throws(()=>guard(bytes.replace('9','8'),published,'software'),/older/)
  assert(guard(bytes.replace('9','10'),published,'library'))
})

test('only canonical numeric library tags are accepted', () => {
  for (const tag of ['V1.3.1','device-library-v09','device-library-v9/test','latest','device-library-v9-rc.1'])
    assert.throws(()=>library(tag))
  assert.equal(candidate.label,'v9')
})
test('numeric promotion, retries, backfill and recovery after interrupted promotion', () => {
  assert(promotion(candidate,null,null,expected,9))
  assert(promotion(candidate,oci('v8'),v9,expected,9))
  assert(!promotion(candidate,v9,v9,expected,9))
  assert(!promotion(candidate,null,null,expected,10))
  assert(!promotion(candidate,oci('v10'),null,expected,10))
  assert(promotion(library('device-library-v10'),v9,null,'new digest',10))
})
test('conflicting version tags and unrecognized latest fail closed', () => {
  assert.throws(()=>promotion(candidate,v9,v9,'different',9),/Version tag/)
  assert.throws(()=>promotion(candidate,v9,null,'different',9),/Conflicting/)
  assert.throws(()=>promotion(candidate,Buffer.from('{}'),null,expected,9))
})
test('drafts, wrong release versions, missing assets and bad signatures fail', () => {
  const files = new Map(candidate.files.map(name=>[name,Buffer.alloc(64)]))
  const release = {tag_name:candidate.tag,published_at:'2026-12-28T04:50:15Z',
    assets:candidate.files.map(name=>({name,size:64,state:'uploaded'}))}
  for (const props of [{draft:true},{tag_name:'V1.3.1'},{assets:[]},{assets:release.assets.concat(release.assets)}])
    assert.throws(()=>checkAssets(candidate,{...release,...props},files))
  assert.throws(()=>checkAssets(candidate,release,files),/Invalid update signature/)
})
