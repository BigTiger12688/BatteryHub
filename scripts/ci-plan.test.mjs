import {test} from 'node:test'
import assert from 'node:assert/strict'
import {needsWindows, plan} from './ci-plan.mjs'

test('embedded documents, application, packaging and unknown inputs keep Windows coverage', () => {
  for (const p of ['docs/help.md','docs/help.en.md','docs/faq.zh-TW.md','docs/tray-dark.png',
    'docs/screenshots-en/notifications.png','docs/custom-device.input.json','scripts/docs/sponsor/index.html',
    'src/assist/guide.en.md','scripts/package.ps1','build.rs','src/foo.rs','tests/input.json',
    'frontend/src/App.tsx','device-library/metadata.json','scripts/device-request.mjs',
    '.github/workflows/build.yml','unknown/new.file']) assert.ok(needsWindows(p), p)
})

test('site-only and maintenance changes skip the Windows toolchain', () => {
  for (const p of ['README.md','README.zh-CN.md','docs/development.md','docs/dashboard.png',
    'src/hid/README.md','scripts/docs/build.mjs','.github/ISSUE_TEMPLATE/device-request.yml',
    '.github/workflows/winget.yml','scripts/download-stats.mjs','scripts/winget.test.mjs',
    'scripts/update-index.mjs','scripts/sync-updates.mjs','scripts/ci-plan.mjs']) assert.equal(needsWindows(p), false, p)
})

test('the entire PR and both sides of renames count, even with mixed changes', () => {
  let args
  const result = plan('pull_request', '', (_, a) => {args=a;return 'README.md\0src/old.rs\0docs/new.md\0'})
  assert.deepEqual(args,['diff','--name-only','--no-renames','-z','HEAD^1','HEAD','--'])
  assert.equal(result,true)
  assert.equal(plan('push','b'.repeat(40),()=> 'docs/new.md\0'),false)
})

test('manual builds and missing history fail open to full tests', () => {
  assert.equal(plan('workflow_dispatch'),true)
  assert.equal(plan('push',''),true)
  assert.equal(plan('push','a'.repeat(40),()=>{throw Error('shallow')}),true)
})
