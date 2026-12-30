import test from 'node:test'
import assert from 'node:assert/strict'
import { generateKeyPairSync, sign } from 'node:crypto'
import { describe, digest, merge, prepare, publicKey, publishMirror } from './update-index.mjs'

const pair = generateKeyPairSync('ed25519')
const key = publicKey(pair.publicKey.export({format:'der',type:'spki'}).subarray(-32).toString('hex'))
const signature = data => sign(null, data, pair.privateKey)
function fixture(tag, extra = '') {
  const spec = describe(tag)
  let assets
  if (spec.product === 'software') {
    const setup = Buffer.from('MZexample' + extra)
    const zip = Buffer.from('PKexample')
    const sum = (data, name) => Buffer.from(digest(data) + '  ' + name + '\n')
    const metadata = sum(setup,spec.files[0])
    assets = [setup, metadata, signature(metadata), zip, sum(zip,spec.files[3])]
  } else {
    const version = spec.rank[0]
    const data = Buffer.from(JSON.stringify({schema:1, version, rules:[]}) + extra)
    const metadata = Buffer.from(JSON.stringify({schema:1, version, length:data.length, count:0, sha256:digest(data)}))
    assets = [data,metadata,signature(metadata)]
  }
  const files = new Map(spec.files.map((name,i)=>[name,assets[i]]))
  return {spec, files, entry:prepare(spec, files, key)}
}

test('catalog size is bounded by bytes and the signed count must match the payload', () => {
  const spec = describe('device-library-v42')
  const rules = Array.from({length: 4096}, (_, i) => ({id: 'device-' + i}))
  const data = Buffer.from(JSON.stringify({schema:1, version:42, rules}))
  const files = count => {
    const raw = Buffer.from(JSON.stringify({schema:1, version:42, length:data.length, count, sha256:digest(data)}))
    return new Map(spec.files.map((name,i) => [name,[data, raw, signature(raw)][i]]))
  }
  assert.equal(JSON.parse(prepare(spec, files(4096), key).manifest).count,4096)
  for (const n of [-1, 4095, 4097, 0.5]) assert.throws(() => prepare(spec, files(n), key))
})

test('Zstandard pairs are optional, verified and mirrored without changing the installer feed', async () => {
  const tag = 'V1.3.2'
  const {files,entry} = fixture(tag)
  const name = 'BatteryHub-1.3.2-windows-x64.zstd.zip'
  const sum = name + '.sha256'
  for (const missing of [[name],[sum]]) assert.throws(()=>describe(tag,missing))
  assert.equal(describe(tag,['other.zstd.zip']).files.length,5)
  const spec = describe(tag,[name,sum])
  const bytes = Buffer.from('PKsmall')
  files.set(name,bytes)
  files.set(sum,Buffer.from(digest(bytes)+'  '+name+'\r\n'))
  assert.deepEqual(prepare(spec,files,key),entry)
  const uploaded = new Map()
  assert(await publishMirror(spec,files,entry,key,{
    read:async()=>null,
    upload:async(path,data)=>uploaded.set(path,data),
    check:async(path,data)=>assert.deepEqual(uploaded.get(path),data)
  }))
  for (const file of [name,sum]) assert.equal(uploaded.get('software/releases/v1.3.2/'+file),files.get(file))
  files.set(name,Buffer.from('PKbad'))
  assert.throws(()=>prepare(spec,files,key))
  files.set(name,Buffer.from('PKlarger than standard'))
  files.set(sum,Buffer.from(digest(files.get(name))+'  '+name))
  assert.throws(()=>prepare(spec,files,key))
})

test('only canonical release tags may select files', () => {
  for (const tag of ['../file', 'v1.2.3-../../', 'v01.2.3','device-library-v0','device-library-v4294967296'])
    assert.throws(()=>describe(tag))
})

test('stable and opt-in channels advance independently', () => {
  const put = (tag, current) => {
    const {spec,entry} = fixture(tag)
    return merge(spec,entry,current,key)
  }
  let index = put('v1.0.0',null)
  index = put('v2.0.0-beta.10',index)
  assert.equal(put('v2.0.0-beta.9',index),null)
  index = put('v2.0.0-rc.1',index)
  index = put('v1.0.1',index)
  assert.deepEqual(index.releases.map(item=>item.tag),['v1.0.1','v2.0.0-rc.1'])
  assert.deepEqual(put('v1.0.1',index),index)
  assert.equal(put('v1.0.0',index),null)
})

test('publishing a new protocol generation leaves legacy clients on their last compatible library', async () => {
  const objects = new Map()
  const store = {
    read: path => objects.get(path),
    upload: (path, bytes) => objects.set(path,bytes),
    check: (path, bytes) => assert.deepEqual(objects.get(path),bytes)
  }
  for (const v of [8,9,10,11,8,9]) {
    const {spec,files,entry} = fixture('device-library-v'+v)
    assert.equal(spec.index, v === 8 ? 'standalone/latest.json' :
      v === 9 ? 'standalone-v2/latest.json' : 'standalone-v3/latest.json')
    assert(await publishMirror(spec,files,entry,key,store))
  }
  const version = path => JSON.parse(JSON.parse(objects.get('device-library/'+path+'/latest.json')).manifest).version
  assert.equal(version('standalone'),8)
  assert.equal(version('standalone-v2'),9)
  assert.equal(version('standalone-v3'),11)
})

for (const tag of ['v1.2.3','V1.2.3','device-library-v8','device-library-v10','device-library-v11']) {
  const {spec, files, entry} = fixture(tag)
  test(tag + ' rejects tampering, relabeling and same-version replacements', () => {
    for (const [name,bytes] of files) {
      const changed = new Map(files)
      const bad = Buffer.from(bytes)
      bad[0] ^= 1
      changed.set(name,bad)
      assert.throws(()=>prepare(spec,changed,key))
    }
    assert.throws(()=>prepare(describe(tag + '0'),files,key))
    const current = merge(spec,entry,null,key)
    assert.throws(()=>merge(spec,fixture(tag,' ').entry,current,key))
  })
  test(tag + ' publishes the pointer only after all public assets verify', async () => {
    const writes = new Map()
    const pointer = spec.product === 'software' ? 'software/latest.json' : 'device-library/' + spec.index
    const store = {
      read:path=>writes.get(path),
      upload(path,bytes,latest) {
        assert.equal(latest,path===pointer || path==='software/current.json')
        writes.set(path,bytes)
      },
      check() { throw Error('public access unavailable') }
    }
    await assert.rejects(publishMirror(spec,files,entry,key,store),/public access/)
    assert(!writes.has(pointer))
    store.check = (path,bytes)=>assert.deepEqual(writes.get(path),bytes)
    assert(await publishMirror(spec,files,entry,key,store))
    const canonical = spec.product === 'software' ? 'software/current.json' : pointer
    assert.deepEqual([...writes.keys()], [...new Set([...spec.files.map(name=>spec.product+'/releases/'+tag.toLowerCase()+'/'+name),canonical,pointer])])
    assert.deepEqual(JSON.parse(writes.get(canonical)),merge(spec,entry,null,key))
    if (spec.product === 'software') {
      assert.deepEqual(JSON.parse(writes.get(pointer)).releases,[{...entry,tag:tag.toLowerCase()}])
      assert(await publishMirror(spec,files,entry,key,store))
    }
    const earlier = fixture(spec.product === 'software' ? 'v1.2.2' : 'device-library-v' + (spec.rank[0]-1))
    const before = new Map(writes)
    if (earlier.spec.index !== spec.index) {
      // A previous protocol generation may still be published independently.
      const legacy = 'device-library/' + earlier.spec.index
      assert(await publishMirror(earlier.spec,earlier.files,earlier.entry,key,{
        ...store, upload(path,bytes,latest) {
          assert.equal(latest,path===legacy)
          writes.set(path,bytes)
        }
      }))
      assert.deepEqual(writes.get(pointer),before.get(pointer))
      assert.deepEqual(JSON.parse(writes.get(legacy)),earlier.entry)
      return
    }
    assert.equal(await publishMirror(earlier.spec,earlier.files,earlier.entry,key,store),false)
    assert.deepEqual(writes,before)
  })
}
