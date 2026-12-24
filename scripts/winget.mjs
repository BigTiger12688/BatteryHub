import assert from 'node:assert/strict'
import { appendFileSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs'
import { pathToFileURL } from 'node:url'
import { describe, merge, publicKey } from './update-index.mjs'

const project = 'BigTiger12688/BatteryHub'
const upstream = 'microsoft/winget-pkgs'
const owner = 'BigTiger12688'
const fork = owner + '/winget-pkgs'
const id = 'BigTiger.BatteryHub'
const folder = 'manifests/b/BigTiger/BatteryHub'
const seed = 'ff8320862f7a27acc1b5160d5dbc50fb4a75616e' // #513410, dry runs only
const output = 'target/winget/manifests'
const versionPattern = /^(0|[1-9]\d{0,8})\.(0|[1-9]\d{0,8})\.(0|[1-9]\d{0,8})$/
const env = process.env

function note(message) {
  if (env.NODE_TEST_CONTEXT) return
  console.log(message)
  if (env.GITHUB_STEP_SUMMARY) appendFileSync(env.GITHUB_STEP_SUMMARY, message + '\n\n')
}

function client(token, write = false) {
  return async (path, body) => {
    const headers = { Accept: 'application/vnd.github+json', 'User-Agent': 'BatteryHub-WinGet' }
    if (token) headers.Authorization = 'Bearer ' + token
    if (body) {
      assert(write && token && (path === 'repos/' + upstream + '/pulls' ||
        path.startsWith('repos/' + fork + '/git/')), 'Unexpected WinGet write')
      headers['Content-Type'] = 'application/json'
    }
    const res = await fetch('https://api.github.com/' + path, {
      headers, redirect:'error', method:body ? 'POST' : 'GET',
      body:body ? JSON.stringify(body) : undefined, signal:AbortSignal.timeout(60000)
    })
    if (!res.ok) throw Error('GitHub HTTP ' + res.status + ' for ' + path)
    return res.json()
  }
}

async function file(api, repo, path, ref) {
  const f = await api('repos/' + repo + '/contents/' + path + '?ref=' + ref)
  assert(f.type === 'file' && f.encoding === 'base64' && f.size < 65536)
  return Buffer.from(f.content, 'base64').toString('utf8')
}

export function compare(a, b) {
  assert.match(a, versionPattern)
  assert.match(b, versionPattern)
  const parts = b.split('.')
  for (const [i, value] of a.split('.').entries()) {
    const delta = Number(value) - Number(parts[i])
    if (delta) return delta
  }
  return 0
}

export function stable(feed, key) {
  assert(feed.schema === 1 && Array.isArray(feed.releases))
  const candidates = feed.releases.filter(r => /^[vV]/.test(r.tag) && versionPattern.test(r.tag.slice(1)))
  assert.equal(candidates.length, 1, 'Expected one stable signed update')
  const entry = candidates[0]
  // Reuse the application feed verifier. A GitHub release alone is insufficient.
  merge(describe(entry.tag), entry, null, key)
  return entry
}

export function installer(entry, release) {
  assert(!release.draft && !release.prerelease && release.tag_name === entry.tag)
  const name = describe(entry.tag).files[0]
  const url = 'https://github.com/' + project + '/releases/download/' + entry.tag + '/' + name
  const assets = release.assets.filter(a => a.name === name)
  assert.equal(assets.length, 1)
  const asset = assets[0]
  assert(asset.state === 'uploaded' && asset.browser_download_url === url && asset.size === entry.size)
  const hash = entry.checksum.slice(0,64).toLowerCase()
  assert.equal(asset.digest, 'sha256:' + hash, 'Release digest differs from signed checksum')
  const date = new Date(release.published_at).toISOString().slice(0,10)
  assert(release.published_at && release.published_at.startsWith(date))
  return {tag:entry.tag, version:entry.tag.slice(1), url, hash:hash.toUpperCase(), date}
}

// Only update the four reviewed multi-file manifests. Fail closed if the upstream
// installer layout changes instead of guessing a switch or dropping a locale.
export function render(source, prior, target) {
  assert(compare(target.version, prior) > 0)
  assert.match(target.hash, /^[0-9A-F]{64}$/)
  const suffixes = ['.installer', '.locale.en-US', '.locale.zh-CN', '']
  const files = {}
  for (const suffix of suffixes) {
    const name = id + suffix + '.yaml'
    let raw = source[name].replace(/^\uFEFF/, '').replace(/\r\n/g, '\n')
    const field = (key, expected, replacement) => {
      const pattern = new RegExp('^((?:  |- )?' + key + ': *)(.+)$', 'gm')
      const hits = [...raw.matchAll(pattern)]
      assert.equal(hits.length, 1, name + ' unexpected ' + key)
      assert.match(hits[0][2], expected)
      if (replacement) raw = raw.replace(pattern, (_, prefix) => prefix + replacement)
      return hits[0][2]
    }
    assert(raw.includes('\nPackageIdentifier: ' + id + '\n') || raw.startsWith('PackageIdentifier: ' + id + '\n'))
    assert.equal(field('PackageVersion', versionPattern, target.version), prior)
    const base = 'https://github.com/' + project
    for (const prefix of ['v','V']) {
      raw = raw.replaceAll(base + '/blob/' + prefix + prior + '/', base + '/blob/' + target.tag + '/')
        .replaceAll(base + '/releases/tag/' + prefix + prior + '\n', base + '/releases/tag/' + target.tag + '\n')
    }
    if (suffix === '.installer') {
      field('Architecture', /^x64$/)
      field('InstallerType', /^nullsoft$/)
      field('Scope', /^user$/)
      field('Silent', /^\/S$/)
      field('SilentWithProgress', /^\/S$/)
      field('InstallerUrl', /^https:\/\/github\.com\/BigTiger12688\/BatteryHub\/releases\/download\/[vV][\d.]+\/BatteryHub-[\d.]+-windows-x64-Setup\.exe$/, target.url)
      field('InstallerSha256', /^[a-f0-9]{64}$/i, target.hash)
      field('ReleaseDate', /^\d{4}-\d\d-\d\d$/, target.date)
    }
    assert(!raw.toLowerCase().includes('v' + prior + '/') && !raw.toLowerCase().includes('/tag/v' + prior + '\n'))
    files[name] = raw
  }
  assert.deepEqual(Object.keys(files).sort(), Object.keys(source).sort())
  return files
}

async function existing(api, version, branch) {
  const pulls = 'repos/' + upstream + '/pulls'
  const ours = await api(pulls + '?state=all&head=' + owner + ':' + branch)
  if (ours.length) return ours[0].number
  const query = encodeURIComponent('repo:' + upstream + ' is:pr is:open in:title "' + id + '"')
  const found = await api('search/issues?q=' + query + '&per_page=100')
  assert(!found.incomplete_results && found.total_count === found.items.length)
  for (const pr of found.items) {
    if (!pr.title.toLowerCase().includes(id.toLowerCase())) continue
    const files = await api(pulls + '/' + pr.number + '/files?per_page=100')
    assert(files.length < 100)
    if (files.some(f => f.filename.startsWith(folder + '/' + version + '/'))) return pr.number
  }
}

const feedKey = publicKey(readFileSync(new URL('../keys/software.pub', import.meta.url), 'ascii').trim())

export async function plan(api, dry = false, key = feedKey) {
  const first = await api('repos/' + upstream + '/pulls/513410')
  if (!first.merged && !dry) {
    assert.equal(first.state, 'open', 'Initial WinGet submission closed without merging')
    note('Waiting for microsoft/winget-pkgs#513410. No write requested.')
    return
  }
  const feed = JSON.parse(await file(api, project, 'software/latest.json', 'update-feed'))
  const entry = stable(feed, key)
  const version = entry.tag.slice(1)
  const repo = first.merged ? upstream : fork
  const ref = first.merged ? (await api('repos/' + upstream + '/git/ref/heads/master')).object.sha : seed
  const list = path => api('repos/' + repo + '/contents/' + path + '?ref=' + ref)
  assert.match(ref, /^[a-f0-9]{40}$/)
  const dirs = await list(folder)
  assert(dirs.length && dirs.length < 1000 && dirs.every(d => d.type === 'dir'))
  const prior = dirs.map(d => d.name).sort(compare).at(-1)
  if (compare(version, prior) <= 0) {
    note('WinGet already has ' + prior + ' or newer. No update required.')
    return
  }
  const branch = 'bigtiger-batteryhub-' + version
  const pr = await existing(api, version, branch)
  if (pr) {
    note('Already submitted as microsoft/winget-pkgs#' + pr + '. No duplicate PR.')
    return
  }
  const target = installer(entry, await api('repos/' + project + '/releases/tags/' + entry.tag))
  const dir = folder + '/' + prior
  const files = await list(dir)
  assert(files.length === 4 && files.every(f => f.type === 'file' && /^BigTiger\.BatteryHub[\w.-]*\.yaml$/.test(f.name)))
  const source = Object.fromEntries(await Promise.all(files.map(async f =>
    [f.name, await file(api, repo, dir + '/' + f.name, ref)])))
  note((first.merged ? 'Official catalog' : 'Dry run using #513410 only') + ' · ' + prior + ' → ' + version)
  return {version, tag:entry.tag, branch, files:render(source, prior, target)}
}

export async function checkFork(api) {
  const user = await api('user')
  assert.equal(user.login, owner)
  const info = await api('repos/' + fork)
  assert(info.permissions.push && info.parent.full_name === upstream)
  // Start from an upstream ancestor without syncing unrelated .github/workflows.
  const diff = await api('repos/' + upstream + '/compare/master...' + owner + ':master?per_page=1')
  assert.equal(diff.ahead_by, 0, 'Fork master contains unrelated commits')
  return diff.merge_base_commit.sha
}

export async function submit(api, candidate, parent) {
  const {version, branch, files} = candidate
  const git = 'repos/' + fork + '/git/'
  const base = await api(git + 'commits/' + parent)
  const title = 'Update: ' + id + ' to ' + version
  const tree = await api(git + 'trees', {
    base_tree:base.tree.sha,
    tree:Object.entries(files).map(([name,content]) => ({
      path:folder + '/' + version + '/' + name, mode:'100644', type:'blob', content
    }))
  })
  // Recover from a timeout after creating the branch, never force-push or
  // replace a contributor's branch. The entire tree must match our plan.
  const ref = 'refs/heads/' + branch
  const previous = (await api(git + 'matching-refs/heads/' + branch)).find(r => r.ref === ref)
  if (previous) {
    const commit = await api(git + 'commits/' + previous.object.sha)
    assert.equal(commit.tree.sha, tree.sha, 'Existing branch has different files')
  } else {
    const commit = await api(git + 'commits', {message:title, tree:tree.sha, parents:[parent]})
    await api(git + 'refs', {ref, sha:commit.sha})
  }
  const pr = await api('repos/' + upstream + '/pulls', {
    title, head:owner + ':' + branch, base:'master',
    body:[
      'Updates BigTiger.BatteryHub to [' + version + '](https://github.com/' + project + '/releases/tag/' + candidate.tag + ').',
      'The x64 installer digest matches the signed BatteryHub update feed. The English and Chinese manifests retain the published installer settings.',
      'Validated with `winget validate` on Windows. No installation test was run by this workflow.',
      '[Release automation](https://github.com/' + project + '/actions/runs/' + env.GITHUB_RUN_ID + ')'
    ].join('\n\n')
  })
  note('Submitted https://github.com/' + upstream + '/pull/' + pr.number)
}

async function main() {
  const mode = process.argv[2]
  assert(['prepare','finish'].includes(mode))
  const dry = env.DRY_RUN !== 'false'
  if (!dry || mode === 'finish') {
    assert.equal(env.GITHUB_ACTIONS, 'true')
    assert.equal(env.GITHUB_REPOSITORY, project)
    assert.equal(env.GITHUB_REF, 'refs/heads/main')
    assert(['schedule','workflow_dispatch','workflow_run'].includes(env.GITHUB_EVENT_NAME))
  }
  if (mode === 'prepare') {
    const candidate = await plan(client(env.GH_TOKEN), dry)
    if (!candidate) return
    mkdirSync(output, {recursive:true})
    for (const [name, content] of Object.entries(candidate.files)) writeFileSync(output + '/' + name, content)
    if (env.GITHUB_OUTPUT) appendFileSync(env.GITHUB_OUTPUT, 'ready=true\n')
    return
  }
  assert(env.WINGET_TOKEN, 'Missing winget environment secret WINGET_TOKEN')
  const api = client(env.WINGET_TOKEN, !dry)
  const parent = await checkFork(api)
  const candidate = await plan(api, dry)
  if (!candidate) return
  for (const [name, content] of Object.entries(candidate.files)) {
    assert(readFileSync(output + '/' + name, 'utf8') === content, 'Release or catalog changed after validation')
  }
  if (dry) return note('Dry run passed. Verified fork permissions. No branch or pull request created.')
  await submit(api, candidate, parent)
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch(error => {
    console.error(error.message)
    process.exitCode = 1
  })
}
