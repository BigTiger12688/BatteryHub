// Build small transport envelopes around the existing offline signatures.
import assert from 'node:assert/strict'
import { createHash, createPublicKey, verify } from 'node:crypto'

export function publicKey(hex) {
  assert.match(hex, /^[0-9a-f]{64}$/i)
  return createPublicKey({ key: Buffer.from('302a300506032b6570032100' + hex, 'hex'), format: 'der', type: 'spki' })
}

export function describe(tag, assetNames = []) {
  const lib = /^device-library-v([1-9]\d{0,9})$/.exec(tag)
  if (lib && Number(lib[1]) <= 0xffffffff) {
    return { tag, product: 'device-library', branch: 'device-library', rank: [+lib[1]],
      // The original parser stops at V8. V1.3.0 rejects V10's extended flows
      // and shares the V9 feed with V1.3.1, which already bundles those rules.
      index: +lib[1] >= 10 ? 'standalone-v3/latest.json' :
        +lib[1] === 9 ? 'standalone-v2/latest.json' : 'standalone/latest.json',
      files: ['library.json', 'manifest.json', 'manifest.json.sig'] }
  }
  const match = /^[vV](0|[1-9]\d{0,8})\.(0|[1-9]\d{0,8})\.(0|[1-9]\d{0,8})(?:-(beta|rc)\.(0|[1-9]\d{0,8}))?$/.exec(tag)
  assert(match, 'Unexpected release tag')
  const base = 'BatteryHub-' + tag.slice(1) + '-windows-x64'
  const exe = base + '-Setup.exe'
  const compact = base + '.zstd.zip'
  const files = [exe, exe + '.sha256', exe + '.sha256.sig', base + '.zip', base + '.zip.sha256']
  if (assetNames.includes(compact) || assetNames.includes(compact + '.sha256')) {
    assert(assetNames.includes(compact) && assetNames.includes(compact + '.sha256'), 'Incomplete Zstandard download')
    files.push(compact, compact + '.sha256')
  }
  return { tag, product: 'software', branch: 'update-feed', index: 'software/latest.json',
    preview: !!match[4], rank: [...match.slice(1,4).map(Number), match[4] === 'beta' ? 0 : match[4] === 'rc' ? 1 : 2, Number(match[5] ?? 0)],
    files }
}

export function digest(bytes) {
  return createHash('sha256').update(bytes).digest('hex')
}

function validateEntry(entry, key, library) {
  const raw = library ? entry.manifest : entry.checksum
  assert.equal(typeof raw, 'string')
  assert.match(entry.signature, /^[a-f0-9]{128}$/)
  assert(verify(null, Buffer.from(raw), key, Buffer.from(entry.signature,'hex')), 'Invalid update signature')
  if (library) {
    assert(Buffer.byteLength(raw) <= 2048)
    const m = JSON.parse(raw)
    assert.equal(m.schema, 1)
    assert(Number.isInteger(m.version) && m.version > 0 && m.version <= 0xffffffff)
    assert(Number.isSafeInteger(m.count) && m.count >= 0 && m.count <= m.length)
    assert(Number.isInteger(m.length) && m.length > 0 && m.length <= 8388608)
    assert.match(m.sha256, /^[0-9a-f]{64}$/)
    return describe('device-library-v' + m.version)
  }
  const spec = describe(entry.tag)
  assert.equal(spec.product, 'software')
  assert(Number.isInteger(entry.size) && entry.size >= 2 && entry.size <= 134217728)
  assert.match(raw.slice(0,64), /^[0-9a-f]{64}$/i)
  assert.equal(raw.slice(64).replace(/\r?\n$/, ''), '  ' + spec.files[0])
  return spec
}

export function prepare(spec, contents, key) {
  const [data, metadata, signature, zip, sums, compact, compactSum] = spec.files.map(name => contents.get(name))
  assert.equal(signature.length, 64)
  const sig = signature.toString('hex')
  if (spec.product === 'device-library') {
    const entry = {schema:1, manifest:metadata.toString(), signature:sig}
    assert.equal(validateEntry(entry,key,true).tag, spec.tag)
    const m = JSON.parse(entry.manifest)
    assert.equal(m.sha256, digest(data))
    assert.equal(m.length, data.length)
    const doc = JSON.parse(data)
    assert.equal(doc.schema, 1)
    assert.equal(doc.version, m.version)
    assert(Array.isArray(doc.rules) && doc.rules.length === m.count)
    return entry
  }
  const entry = {tag:spec.tag, size:data.length, checksum:metadata.toString(), signature:sig}
  validateEntry(entry,key,false)
  assert.equal(data.subarray(0,2).toString(),'MZ')
  assert.equal(digest(data),entry.checksum.slice(0,64).toLowerCase())
  assert.equal(zip.subarray(0,2).toString(),'PK')
  assert.equal(sums.toString().trimEnd(),digest(zip) + '  ' + spec.files[3])
  if (spec.files.length > 5) {
    assert(compact.length < zip.length)
    assert.equal(compact.subarray(0,2).toString(),'PK')
    assert.equal(compactSum.toString().trimEnd(),digest(compact) + '  ' + spec.files[5])
  }
  return entry
}

// Preserve the other software channel. Re-running an older job can never
// replace a newer pointer or substitute a different file for the same tag.
export function merge(spec, entry, current, key) {
  const lib = spec.product === 'device-library'
  assert.equal(validateEntry(entry,key,lib).tag, spec.tag)
  const keep = []
  if (current) {
    assert.equal(current.schema, 1)
    const entries = lib ? [current] : current.releases
    assert(Array.isArray(entries) && entries.length >= 1 && entries.length <= 2)
    for (const prior of entries) {
      const prev = validateEntry(prior,key,lib)
      if (prev.preview !== spec.preview) {
        keep.push(prior)
        continue
      }
      const position = spec.rank.findIndex((value,i) => value !== prev.rank[i])
      if (position < 0) assert.deepEqual(entry,prior,'Same version has different contents')
      else if (prev.rank[position] > spec.rank[position]) return null
    }
  }
  assert(keep.length <= 1)
  return lib ? entry : {schema:1, releases:[entry,...keep].sort((a,b)=>a.tag.localeCompare(b.tag))}
}

export async function publishMirror(spec, contents, entry, key, store) {
  const pointer = spec.product === 'device-library' ? 'device-library/' + spec.index : spec.index
  // Older Windows clients only understand lowercase v. Keep their existing
  // pointer and object keys, and preserve GitHub's exact tag for new clients.
  const software = spec.product === 'software'
  const canonical = software ? 'software/current.json' : pointer
  const previous = await store.read(canonical) ?? (software && await store.read(pointer))
  const index = merge(spec, entry, previous && JSON.parse(previous), key)
  if (!index) return false
  for (const name of spec.files) {
    const path = spec.product + '/releases/' + spec.tag.toLowerCase() + '/' + name
    const bytes = contents.get(name)
    await store.upload(path,bytes,false)
    await store.check(path,bytes)
  }
  // One atomic update. The pointer carries its signature, so an edge cache
  // can never combine a new manifest with an old detached signature.
  async function put(path, value) {
    const bytes = Buffer.from(JSON.stringify(value) + '\n')
    await store.upload(path,bytes,true)
    await store.check(path,bytes)
  }
  await put(canonical, index)
  if (software) {
    await put(pointer, {...index, releases:index.releases.map(r => ({...r, tag:r.tag.toLowerCase()}))})
  }
  return true
}
