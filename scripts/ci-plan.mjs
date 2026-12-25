// Diff the tested merge tree against its first parent, including both sides of renames.
import {execFileSync} from 'node:child_process'
import {appendFileSync} from 'node:fs'
import {pathToFileURL} from 'node:url'

export function needsWindows(path) {
  // These files are embedded by Rust, Vite or the sponsor page generator.
  if (path.startsWith('docs/'))
    return /^docs\/(?:(?:help|faq)(?:\.[^/]+)?\.md|custom-device\.[^/]+\.json|(?:screenshots-en\/)?(?:tray|notifications)[^/]*\.png)$/.test(path)
  if (path.startsWith('scripts/docs/')) return path.startsWith('scripts/docs/sponsor/')
  if (path.startsWith('.github/')) return path === '.github/workflows/build.yml' || path.startsWith('.github/actions/')
  if (/^(?:README[^/]*\.md|src\/(?:.*\/)?README[^/]*\.md|\.gitignore)$/.test(path)) return false
  if (path.startsWith('skills/') || path.startsWith('scripts/ci-plan.') || path === 'scripts/device-intake.test.mjs') return false
  if (/^scripts\/(?:download-[^/]+|winget|update-index|sync-updates)(?:\.test)?\.mjs$/.test(path)) return false
  return true
}

export function plan(event, before, git = execFileSync) {
  if (event === 'workflow_dispatch') return true
  const base = event === 'pull_request' ? 'HEAD^1' : before
  if (event !== 'pull_request' && !/^[a-f0-9]{40}$/.test(base || '')) return true
  try {
    const names = git('git', ['diff','--name-only','--no-renames','-z',base,'HEAD','--'], {encoding:'utf8',stdio:['ignore','pipe','pipe']})
    return names.split('\0').filter(Boolean).some(needsWindows)
  } catch {
    // A multi-commit push can start outside the shallow checkout.
    console.warn('Base unavailable, running the complete Windows checks.')
    return true
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const windows = plan(process.env.GITHUB_EVENT_NAME, process.env.BEFORE)
  appendFileSync(process.env.GITHUB_OUTPUT, 'windows=' + windows + '\n')
  console.log(windows ? 'Windows checks requested' : 'No Windows build inputs changed')
}
