import test from 'node:test'
import assert from 'node:assert/strict'
import { generateKeyPairSync, sign } from 'node:crypto'
import { checkFork, compare, installer, plan, stable, submit } from './winget.mjs'

const {publicKey, privateKey} = generateKeyPairSync('ed25519')
const name = 'BatteryHub-1.2.10-windows-x64-Setup.exe'
const hash = 'ab'.repeat(32)
const checksum = hash + '  ' + name + '\n'
const entry = {tag:'V1.2.10',size:4096,checksum,signature:sign(null,Buffer.from(checksum),privateKey).toString('hex')}
const base = 'https://github.com/BigTiger12688/BatteryHub'
const asset = {name,size:4096,digest:'sha256:' + hash,state:'uploaded',browser_download_url:base + '/releases/download/V1.2.10/' + name}
const release = {tag_name:entry.tag,draft:false,prerelease:false,published_at:'2026-12-01T10:00:00Z',assets:[asset]}
const folder = 'manifests/b/BigTiger/BatteryHub/'
const id = 'BigTiger.BatteryHub'
const header = 'PackageIdentifier: ' + id + '\nPackageVersion: 1.2.9\n'
const source = {
  [id + '.yaml']: header,
  [id + '.locale.zh-CN.yaml']: header + 'Description: 监测电量\nLicenseUrl: ' + base + '/blob/v1.2.9/LICENSE\n',
  [id + '.locale.en-US.yaml']: header + 'ReleaseNotesUrl: ' + base + '/releases/tag/v1.2.9\n',
  [id + '.installer.yaml']: header + [
    'InstallerType: nullsoft','Scope: user','InstallerSwitches:','  Silent: /S','  SilentWithProgress: /S',
    'ReleaseDate: 2026-11-30','Installers:','- Architecture: x64',
    '  InstallerUrl: ' + base + '/releases/download/v1.2.9/BatteryHub-1.2.9-windows-x64-Setup.exe',
    '  InstallerSha256: ' + '0'.repeat(64)
  ].join('\n')
}

const file = text => ({type:'file',encoding:'base64',content:Buffer.from(text).toString('base64'),size:Buffer.byteLength(text)})
function catalog({latest='1.2.9',ours=[],other=[],files=source}={}) {
  return async (path, body) => {
    assert.equal(body, undefined)
    if (path.endsWith('/pulls/513410')) return {merged:true}
    if (path.endsWith('/software/latest.json?ref=update-feed')) return file(JSON.stringify({schema:1,releases:[entry]}))
    if (path.endsWith('/git/ref/heads/master')) return {object:{sha:'b'.repeat(40)}}
    if (path.includes('/contents/manifests/')) {
      assert(path.startsWith('repos/microsoft/winget-pkgs/'))
      const dir = path.split('?')[0].split('/').at(-1)
      if (dir === 'BatteryHub') return [latest,'1.2.1'].map(name=>({name,type:'dir'}))
      if (dir === latest) return Object.keys(files).map(name=>({type:'file',name}))
      return file(files[dir])
    }
    if (path.includes('/pulls?state=all&head=BigTiger12688:bigtiger-batteryhub-1.2.10')) return ours
    if (path.startsWith('search/issues?')) return {items:other,total_count:other.length,incomplete_results:false}
    if (path.includes('/pulls/77/files?')) return [{filename:folder + '1.2.10/' + id + '.yaml'}]
    if (path.endsWith('/releases/tags/V1.2.10')) return release
    assert.fail(path)
  }
}

test('only signed stable installers with matching release metadata are eligible', () => {
  assert(compare('1.2.10','1.2.9') > 0)
  assert.throws(()=>compare('1.2.11-rc.1','1.2.10'))
  const feed = {schema:1,releases:[{tag:'v2.0.0-beta.1'},{tag:'device-library-v99'}]}
  assert.throws(()=>stable(feed,publicKey))
  assert.equal(stable({...feed,releases:[...feed.releases,entry]},publicKey),entry)
  assert.throws(()=>stable({...feed,releases:[{...entry,checksum:checksum + 'x'}]},publicKey))
  for (const override of [{draft:true},{prerelease:true},{tag_name:'v1.2.11'},{assets:[asset,asset]}])
    assert.throws(()=>installer(entry,{...release,...override}))
  for (const change of [{digest:'sha256:bad'},{size:7},{browser_download_url:'https://example.org'},{state:'new'}])
    assert.throws(()=>installer(entry,{...release,assets:[{...asset,...change}]}))
})

test('no writes or fallback to the fork while the first submission awaits review', async () => {
  const reads = []
  assert.equal(await plan(async path=>{ reads.push(path); return {merged:false,state:'open'} }),undefined)
  assert.deepEqual(reads,['repos/microsoft/winget-pkgs/pulls/513410'])
  await assert.rejects(plan(async ()=>({merged:false,state:'closed'})),/without merging/)
})

test('skip existing versions, downgrades, previously submitted branches and competing PRs', async () => {
  for (const options of [{latest:'1.2.10'},{latest:'1.2.11'},{ours:[{number:23}]},{other:[{number:77,title:'Update BigTiger.BatteryHub'}]}])
    assert.equal(await plan(catalog(options),false,publicKey),undefined)
})

test('inherit both locales and switches, update version URLs, SHA256 and date, reject layout changes', async () => {
  const {files} = await plan(catalog(),false,publicKey)
  assert.equal(Object.keys(files).length,4)
  for (const text of Object.values(files)) {
    assert(text.includes('PackageVersion: 1.2.10\n'))
    assert(!text.includes('1.2.9'))
  }
  assert(files[id + '.locale.zh-CN.yaml'].includes('监测电量'))
  const setup = files[id + '.installer.yaml']
  for (const value of [asset.browser_download_url,hash.toUpperCase(),'ReleaseDate: 2026-12-01','  Silent: /S'])
    assert(setup.includes(value))
  const key = id + '.installer.yaml'
  await assert.rejects(plan(catalog({files:{...source,[key]:source[key].replace('x64','arm64')}}),false,publicKey))
})

test('do not include unrelated changes from a diverged fork', async () => {
  const api = async path => path === 'user' ? {login:'BigTiger12688'} : path.includes('compare/') ?
    {ahead_by:1} : {permissions:{push:true},parent:{full_name:'microsoft/winget-pkgs'}}
  await assert.rejects(checkFork(api),/unrelated commits/)
})

test('create just one version directory and recover a matching branch without rewriting it', async () => {
  const candidate = await plan(catalog(),false,publicKey)
  const git = 'repos/BigTiger12688/winget-pkgs/git/'
  const ref = 'refs/heads/bigtiger-batteryhub-1.2.10'
  for (const previous of [null,'planned','different']) {
    const writes = []
    const api = async (path,body) => {
      if (body) writes.push(path)
      if (path === git + 'commits/parent') return {tree:{sha:'old'}}
      if (path === git + 'trees') {
        assert.equal(body.base_tree,'old')
        assert.deepEqual(body.tree.map(f=>f.path).sort(),Object.keys(source).map(n=>folder+'1.2.10/'+n).sort())
        return {sha:'planned'}
      }
      if (path === git + 'matching-refs/heads/' + candidate.branch) return previous ? [{ref,object:{sha:'existing'}}] : []
      if (path === git + 'commits/existing') return {tree:{sha:previous}}
      if (path === git + 'commits') return {sha:'new'}
      if (path === git + 'refs') return assert.deepEqual(body,{ref,sha:'new'})
      assert.equal(path,'repos/microsoft/winget-pkgs/pulls')
      assert.equal(body.head,'BigTiger12688:bigtiger-batteryhub-1.2.10')
      assert.equal(body.base,'master')
      assert(body.body.includes('/releases/tag/V1.2.10)'))
      return {number:42}
    }
    if (previous === 'different') {
      await assert.rejects(submit(api,candidate,'parent'),/different files/)
      assert.deepEqual(writes,[git+'trees'])
    } else {
      await submit(api,candidate,'parent')
      assert.deepEqual(writes,[git+'trees',...previous ? [] : [git+'commits',git+'refs'],'repos/microsoft/winget-pkgs/pulls'])
    }
  }
})
