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
test('generate for the actual language set, including new languages, from the exact release',async()=>{
  let calls=0
  const result=await prepare('V1.4.0',[...languages,'fi'],(url,token,payload)=>{
    calls++
    if(!payload){
      assert.ok(url.endsWith('/V1.4.0'))
      return {tag_name:'V1.4.0',body:'[Game mode](https://example.com)',published_at:'2026-12-01'}
    }
    assert.equal(url,'https://models.github.ai/inference/chat/completions')
    assert.ok(!JSON.stringify(payload).includes('example.com'))
    const [task,input]=payload.messages
    const keys=task.content.includes('Summarize')?['en-us']:task.content.split('keys: ').at(-1).split(', ')
    assert.deepEqual(payload.response_format.json_schema.schema.required,keys)
    assert.equal(input.content,calls===2?'Game mode':approved['en-us'])
    const content=JSON.stringify(Object.fromEntries(keys.map(k=>[k,approved[k]??'Uusi pelitila'])))
    return {choices:[{finish_reason:'stop',message:{content}}]}
  })
  assert.equal(calls,8)
  assert.deepEqual(result,{...approved,fi:'Uusi pelitila'})
})
test('fail closed for stale, incomplete, untrusted or truncated translations',async()=>{
  for(const bad of ['','a'.repeat(1501),'https://example.com','Not localized','::warning:: test',approved['en-us']]){
    assert.throws(()=>validate({...approved,'zh-cn':bad},languages))
  }
  assert.throws(()=>validate({...approved,fr:approved['en-us']},languages))
  for (const release of [{tag_name:'V1.5.0'},{draft:true},{prerelease:true},{body:''}]) {
    await assert.rejects(prepare('V1.4.0',languages,()=>({tag_name:'V1.4.0',published_at:'date',body:'notes',...release})))
  }
  await assert.rejects(prepare('V1.4.0',languages,(_,t,p)=>p?{choices:[{finish_reason:'length'}]}:{tag_name:'V1.4.0',published_at:'date',body:'notes'}))
  await assert.rejects(prepare('V1.2.0/../',languages))
})
