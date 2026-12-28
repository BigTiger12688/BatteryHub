import test from 'node:test'
import assert from 'node:assert/strict'
import {readFileSync} from 'node:fs'
import {prepare,validate} from './store-notes.mjs'

const approved=JSON.parse(readFileSync(new URL('./store-notes/V1.3.0.json',import.meta.url)))
const languages=Object.keys(approved)
test('reviewed translations from the Store export have priority, including Indonesian id',async()=>{
  assert.equal(languages.length,26)
  assert.ok(approved.id)
  assert.deepEqual(await prepare('V1.3.0',languages,()=>assert.fail()),approved)
  await assert.rejects(prepare('V1.3.0',[...languages,'fi']),/translation set/)
})
test('only recognized changes from the exact release appear in each locale',async()=>{
  const lookup=async tag=>({tag_name:tag,published_at:'date',
    body:'Game mode and shortcuts. 设备重连\n[tray icon](https://example.org)\n| Dynamic Island |\nNo changes to charging'})
  const result=await prepare('V1.4.0',languages,lookup)
  assert.equal(Object.keys(result).length,26)
  assert.equal(result['zh-cn'],'V1.4.0 · 本次更新\n• 游戏模式\n• 设备识别与重连')
  assert.equal(result['en-us'].split('\n').length,3)
  await assert.rejects(prepare('V1.4.0',[...languages,'fi'],lookup))
  const all='game mode dynamic island keyboard shortcuts multi-monitor charging reconnect device library custom device polling tray icon notification battery history layout pc battery localization stability'
  const full=await prepare('V1.4.0',languages,async tag=>({tag_name:tag,published_at:'date',body:all}))
  assert.match(full['en-us'],/• Translations\n/)
  assert.ok(languages.every(k=>full[k].split('\n').length===17 && !full[k].includes('undefined') && !full[k].includes('• '+k+'\n')))
})
test('fail closed for stale, incomplete, untrusted or unsupported changes',async()=>{
  for(const bad of ['','a'.repeat(1501),'https://example.com','Not localized','::warning:: test',approved['en-us']]){
    assert.throws(()=>validate({...approved,'zh-cn':bad},languages))
  }
  assert.throws(()=>validate({...approved,fr:approved['en-us']},languages))
  for (const release of [{tag_name:'V1.5.0'},{draft:true},{prerelease:true},{body:''}]) {
    await assert.rejects(prepare('V1.4.0',languages,()=>({tag_name:'V1.4.0',published_at:'date',body:'notes',...release})))
  }
  await assert.rejects(prepare('V1.4.0',languages,()=>({tag_name:'V1.4.0',published_at:'date',body:'[Game mode](https://example.com)'})),/No recognized/)
  await assert.rejects(prepare('V1.2.0/../',languages))
})
