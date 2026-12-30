import {execFileSync} from 'node:child_process'

// Keep exemptions narrow. Rust, the UI and the standalone site all read files
// outside their own directories. Unknown files still get application checks.
const inventory = /^docs\/driver-(?:audio|bt|helper|input)\.tsv$/
const siteOnly = new Set([
  'language.js','share.js','build.mjs','check-downloads.mjs','indexnow.mjs',
  'seo.mjs','share.mjs','store-packages.mjs','store-packages.json'
])

function classify(path) {
  if (/^(?:\.all-contributorsrc|(?:CONTRIBUTORS|CONTRIBUTING|NOTICE|CHANGELOG|CODE_OF_CONDUCT|SECURITY)\.md)$/.test(path)) return 'content'
  if (/^(?:(?:src\/(?:.*\/)?|store\/)?README(?:\.[^/]+)?|skills\/batteryhub\/SKILL(?:\.[^/]+)?)\.md$/.test(path)) return 'content'
  if (path === '.gitignore' || path === 'scripts/store-notes/topics.tsv') return 'light'
  if (path.startsWith('docs/')) {
    if (inventory.test(path)) return 'light'
    if (/^docs\/(?:custom-device\.[^/]+\.json|audits\/.*\/devices\.csv)$/.test(path)) return 'check'
    if (/^docs\/(?:(?:help|faq)(?:\.[^/]+)?\.md|(?:tray|notifications)[^/]*\.png|screenshots-en\/(?:tray|notifications)\.png)$/.test(path)) return 'web'
    if (/\.(?:md|png|svg|webp|jpe?g|gif)$/.test(path) || /^docs\/audits\/.*\/coverage-[^/]+\.csv$/.test(path)) return 'content'
    if (/^docs\/audits\/.*\.py$/.test(path)) return 'light'
    return 'check'
  }
  if (path.startsWith('scripts/docs/')) {
    if (path.startsWith('scripts/docs/sponsor/')) return 'web'
    // The download statistics tests import this module using the docs package.
    const file=path.slice('scripts/docs/'.length)
    return siteOnly.has(file) || /^[^/]+\.(?:css|html|md)$/.test(file) ? 'content' : 'light'
  }
  if (path.startsWith('.github/')) {
    if (/^\.github\/(?:[^/]+\.md|social-preview\.png|FUNDING\.yml|(?:DISCUSSION|ISSUE)_TEMPLATE\/[^/]+\.(?:md|ya?ml))$/.test(path)) return 'content'
    if (path.startsWith('.github/actions/') || /^\.github\/workflows\/(?:build|pr-updates)\.yml$/.test(path)) return 'check'
    if (/^\.github\/workflows\/device-(?:requests|data)\.yml$/.test(path)) return 'tools'
    return 'light'
  }
  // The independent Game Bar workflow builds and tests widget Store packages on main.
  if (/^scripts\/packages\/(?:library(?:\.test)?|check-version)\.mjs$/.test(path)) return 'light'
  if (/^scripts\/(?:(?:store-(?:submit|backup|guard|widget)|test-(?:store|widget)-submit)\.ps1|store-recovery\.pem|store-notes(?:\.test)?\.mjs|store-notes\/V\d+\.\d+\.\d+\.json)$/.test(path)) return 'light'
  if (/^scripts\/(?:ci-plan(?:\.test)?|device-intake\.test|download-[^/]+|(?:winget|update-index)(?:\.test)?|sync-updates)\.mjs$/.test(path)) return 'light'
  const installer = /^(?:installer\/|third_party\/|icons\/|LICENSE$|tauri\.conf\.json$|frontend\/src\/setup-languages\.tsv$)/
  const setup = /^src\/desktop\/(?:login[./]|platform\/autostart\.rs|updates\.rs|setup\.rs|usb_installer\.rs)/
  const packaging = /^scripts\/(?:(?:package|portable|stage-library|test-installer)\.ps1|portable\.py)$/
  if (installer.test(path) || setup.test(path) || packaging.test(path)) return 'package'
  // Shared JSON palettes and shapes are compiled into Rust. Keep them on check.
  if (/^frontend\/(?:src\/.*\.(?:ts|tsx|css)|public\/.*|tests\/.*\.mjs|(?:index|setup)\.html|vite\.config\.ts|tsconfig\.json)$/.test(path)) return 'web'
  if (/^device-library\/(?:metadata|rules\/[^/]+)\.json$/.test(path)) return 'library'
  if (/^scripts\/(?:device-[^/]+|library)\.mjs$/.test(path)) return 'tools'
  return 'check'
}

export function route(paths, event) {
  const kinds = new Set(paths.map(classify))
  if (kinds.has('package')) return event === 'pull_request' ? 'check' : 'package'
  if (kinds.has('check') || (kinds.has('web') && (kinds.has('library') || kinds.has('tools')))) return 'check'
  if (kinds.has('library')) return 'library'
  if (kinds.has('tools')) return 'tools'
  if (kinds.has('web')) return 'web'
  return kinds.has('light') ? 'light' : 'content'
}

const sha = /^[0-9a-f]{40}$/
const git = (...args) => execFileSync('git', args, {encoding:'utf8', maxBuffer:16*1024*1024, stdio:['ignore','pipe','pipe']})

// Compare the PR merge checkout against its first parent. Never ignore the old
// side of a rename or inspect just the last commit in a multi-commit push.
export function plan(event, before, run = git) {
  const tree = run('rev-parse','HEAD^{tree}').trim()
  if (!sha.test(tree)) throw Error('Invalid checkout tree')
  if (event === 'workflow_dispatch') return {mode:'package',tree}
  const pr = event === 'pull_request'
  const fallback = {mode:pr ? 'check' : 'package',tree}
  if (!pr && (event !== 'push' || !sha.test(before))) return fallback
  let paths
  try {
    paths = run('diff','--name-only','--no-renames','-z',pr ? 'HEAD^1' : before,'HEAD','--').split('\0').filter(Boolean)
  } catch {
    console.warn('Base unavailable, checking the entire application')
    return fallback
  }
  const mode = route(paths,event)
  const result = {mode,tree}
  // These ledgers have a standalone std-only test. Full application checks
  // already run it via cargo test. Keep it for mixed web/library pushes too.
  if (!['check','package'].includes(mode) && paths.some(p => inventory.test(p))) result.inventory=true
  // A changed test harness, toolchain, or package must be checked on main.
  const harness = /^(?:\.github\/(?:actions|workflows)\/|scripts\/|\.cargo\/|Cargo\.|rust-toolchain|frontend\/package)/
  if (pr || mode !== 'check' || paths.some(p => harness.test(p))) return result
  const parents = run('show','-s','--format=%P','HEAD').trim().split(' ')
  if (parents.length===2 && parents[0]===before && sha.test(parents[1]) &&
      run('rev-parse','HEAD^2^{tree}').trim()===tree) result.head = parents[1]
  return result
}

// Reuse only a recent owner PR's successful, non-skipped checks on the exact
// merge tree. No PR checkout, caches, artifacts or write permissions are needed.
export async function verifiedRun(github, repo, {head,tree}, now=Date.now()) {
  if (!sha.test(head) || !sha.test(tree)) return
  const api = github.rest.actions
  const {data} = await api.listWorkflowRunsForRepo({...repo,event:'pull_request',head_sha:head,per_page:10})
  for (const run of data.workflow_runs) {
    if (run.head_sha!==head || run.event!=='pull_request' || run.conclusion!=='success' ||
        run.head_repository?.full_name!==repo.owner+'/'+repo.repo || run.actor?.login!==repo.owner ||
        !['.github/workflows/build.yml','.github/workflows/pr-updates.yml'].includes(run.path) ||
        !(Date.parse(run.created_at) >= now-24*3600*1000)) continue
    const {data:{jobs}} = await api.listJobsForWorkflowRun({...repo,run_id:run.id,filter:'latest'})
    if (jobs.some(j=> j.conclusion==='success' && j.head_sha===head &&
        j.labels?.includes('windows-2025') && j.name.split(' / ').at(-1)==='Windows check '+tree &&
        j.steps?.some(s=>s.name==='Test application without packaging' && s.conclusion==='success'))) return run.id
  }
}

export async function decide({github,context,core}, result=plan(context.eventName,context.payload.before)) {
  let mode=result.mode
  if (result.head && context.eventName==='push' && context.ref==='refs/heads/main') {
    try {
      const id=await verifiedRun(github,context.repo,result)
      if (id) {
        core.info('Same tree passed Windows checks in PR run '+id)
        core.setOutput('verified',String(id))
        mode='reuse'
      }
    } catch {
      core.warning('Cannot verify the PR run, running Windows checks again')
    }
  }
  core.info('CI plan: '+mode+' for '+result.tree)
  core.setOutput('tree',result.tree)
  core.setOutput('mode',mode)
  if (result.inventory) core.setOutput('inventory','true')
  core.setOutput('windows',String(['tools','library','check','package'].includes(mode)))
}
