import assert from 'node:assert/strict'
import { execFileSync } from 'node:child_process'
import { resolve } from 'node:path'
import { pathToFileURL } from 'node:url'
import { revise, withAliases } from '../library-revisions.mjs'
import { document } from '../library.mjs'
import { digest, describe } from '../update-index.mjs'

// Also check app builds: bundled rules can drift from a previously signed
// standalone release even when the library publishing job never runs.
export function guard(bytes, releases, product) {
  const {version,rules} = JSON.parse(bytes)
  const spec = describe('device-library-v'+version)
  const published = releases.filter(r=>!r.draft && r.published_at && /^device-library-v[1-9]\d*$/.test(r.tag_name))
  const newest = Math.max(0,...published.map(r=>describe(r.tag_name).rank[0]))
  assert(version>=newest,'Bundled library is older than the published release')
  const same = published.find(r=>r.tag_name===spec.tag)
  const hash = 'sha256:'+digest(bytes)
  if (same) {
    const asset = same.assets.find(a=>a.name==='library.json')
    assert(asset && asset.digest===hash, spec.tag+' already published with '+asset?.digest+
      '. Candidate has '+rules.length+' rules, '+hash+'. Increment device-library/metadata.json before building.')
    assert(product!=='library',spec.tag+' already published. Use the package replay workflow instead.')
  }
  return spec.tag+' ('+rules.length+' rules, '+hash+')'
}

if (process.argv[1] && pathToFileURL(resolve(process.argv[1])).href===import.meta.url) {
  const releases = JSON.parse(execFileSync('gh',['api','--paginate','--slurp',
    'repos/BigTiger12688/BatteryHub/releases?per_page=100'],{maxBuffer:16*1024*1024})).flat()
  const bytes=document()
  console.log(guard(bytes,releases,process.argv[2]))
  const current=JSON.parse(bytes)
  const prior=releases.filter(r=>!r.draft && r.published_at && /^device-library-v[1-9]\d*$/.test(r.tag_name))
    .sort((a,b)=>describe(b.tag_name).rank[0]-describe(a.tag_name).rank[0])[0]
  if (prior && current.version > describe(prior.tag_name).rank[0]) {
    const asset=prior.assets.find(a=>a.name==='library.json')
    assert(asset?.digest,'Missing baseline asset digest')
    const original=execFileSync('gh',['release','download',prior.tag_name,'--repo','BigTiger12688/BatteryHub',
      '-p','library.json','-O','-'],{maxBuffer:16*1024*1024})
    assert.equal('sha256:'+digest(original),asset.digest,'Unexpected baseline digest')
    const base=JSON.parse(original)
    const pending=revise(base,withAliases(base,current))
    assert(!pending.length,'Prepare changed rules with node scripts/library-revisions.mjs --write before signing. Pending '+pending.length)
  }
}
