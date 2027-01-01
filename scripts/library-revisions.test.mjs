import assert from 'node:assert/strict'
import test from 'node:test'
import {document} from './library.mjs'
import {requirements,revise,withAliases} from './library-revisions.mjs'

const base = JSON.parse(document())
const one = base.rules.find(r=>r.id==='1038:230A')
const id = 'F91D:3456'
const next = (from,row) => ({version:from.version+1,rules:[...from.rules.filter(x=>x.id!==row.id),row]})

test('revision history survives a skipped release and is idempotent',()=>{
  let v=next(base,{...one,id})
  const [first]=revise(base,v)
  assert(first.compat.requires['protocol.flow'])
  v=next(base,first)
  assert.deepEqual(revise(base,v),[])
  const [second]=revise(v,next(v,{...first,name:'new'}))
  assert.equal(second.compat.revision,2)
  assert.deepEqual(second.compat.previous,[first])
  const v2=next(v,second)
  const [third]=revise(v2,next(v2,{...second,compat:{requires:{'future.mode':2}}}))
  const v3=next(v2,third)
  const [fourth]=revise(v3,next(v3,{...third,name:'latest'}))
  assert.deepEqual(fourth.compat.previous.map(p=>p.compat.revision),[3,2])
  assert(fourth.compat.previous.every(p=>!p.compat.previous))
  const [revoked]=revise(v3,next(v3,{...third,compat:{noFallback:true}}))
  assert(!revoked.compat.previous)
})
test('preserve unchanged V10, detect removal, collision and unversioned edits',()=>{
  assert.deepEqual(revise(base,{...base,version:base.version+1}),[])
  assert.throws(()=>revise(base,base))
  assert.throws(()=>revise(base,{version:base.version+1,rules:[]}))
  assert.throws(()=>revise(base,{version:base.version+1,rules:[one,one]}))
})
test('protocol features are derived from the actual rule',()=>{
  const r=base.rules.find(r=>r.id==='260D:2043')
  assert(requirements(r)['protocol.replyCrc16'])
  assert(requirements({config:{flows:[{steps:[{op:'future'}]}]}})['protocol.future'])
  assert(requirements(base.rules.find(r=>r.id==='24AE:144A'))['hid.notification'])
})

test('a silent receiver keeps the older input-only profile for earlier engines',()=>{
  const current=base.rules.find(r=>r.id==='2E50:0035')
  const old=structuredClone(current)
  // The V10 input-only record predates revision metadata.
  delete old.compat
  const flow=old.config.flows[0]
  delete flow.waitForSignal
  flow.initialInput=0x27
  flow.listenMs=1500
  const candidate=structuredClone(current)
  delete candidate.compat
  const [change]=revise({version:10,rules:[old]},{version:11,rules:[candidate]})
  assert.deepEqual(change,current)
  assert.equal(change.compat.requires['hid.waitForSignal'],1)
  assert.equal(change.compat.requires['hid.input'],1)
  assert.equal(change.compat.requires['hid.output'],undefined)
  assert.deepEqual(change.compat.previous,[old])
  assert.equal(requirements(old)['hid.waitForSignal'],undefined)
})

test('idle and charge watch settings retain independent compatible revisions for older engines',()=>{
  for (const profile of [true,false]) {
    const policy={mode:'adaptive', idleIntervalSec:30}
    const old={id:'example',...(profile ? {profile:{powerPolicy:policy}} : {powerPolicy:policy})}
    const current=structuredClone(old)
    const settings=current.profile??current
    settings.powerPolicy.idleWatch='events'
    const [change]=revise({version:10,rules:[old]},{version:11,rules:[current]})
    assert.equal(change.compat.requires['power.idleWatch'],1)
    assert.deepEqual(change.compat.previous,[old])
    assert.equal(requirements(old)['power.idleWatch'],undefined)
    assert.equal(change.compat.requires['power.chargeWatch'],undefined)
    const withCharge=structuredClone(change)
    const updated=withCharge.profile??withCharge
    updated.powerPolicy.chargeWatch='scheduled'
    const [upgrade]=revise({version:11,rules:[change]},{version:12,rules:[withCharge]})
    assert.equal(upgrade.compat.requires['power.chargeWatch'],1)
    assert.equal(upgrade.compat.requires['power.idleWatch'],1)
    assert.deepEqual(upgrade.compat.previous.map(r=>requirements(r)['power.idleWatch']),[1,undefined])
    assert(upgrade.compat.previous.every(r=>!requirements(r)['power.chargeWatch']))
  }
})

test('a link charge condition needs a compatible predecessor even with the default policy',()=>{
  const old={id:'example',templates:{gauge:{frames:[{charging:[[4,1]]}]}},
    config:{wireless:{routes:[{},{link:{frame:{charging:[]}}}]}}}
  assert.deepEqual(requirements(old),{'hid.wireless':1})
  const current=structuredClone(old)
  current.config.wireless.routes[1].link.frame.charging=[[4,1]]
  const from={version:10,rules:[old]}
  const [change]=revise(from,{version:11,rules:[current]})
  assert.deepEqual(change.compat.requires,{'hid.wireless':1,'power.chargeWatch':1})
  assert.deepEqual(change.compat.previous,[old])
  assert.deepEqual(revise(from,{version:11,rules:[change]}),[])
  current.powerPolicy={mode:'adaptive',idleIntervalSec:30,chargeWatch:'auto'}
  assert.deepEqual(requirements(current),change.compat.requires)
})

test('legacy aliases migrate once, without modifying released sources',()=>{
  const old={version:10,rules:[{id:'1D57:FA60',name:'Shared'}]}
  const candidate={...old,version:11}
  const [row]=revise(old,withAliases(old,candidate))
  assert(row.compat.aliases.includes('Inphic IN6'))
  assert.deepEqual(row.compat.aliases,['Inphic IN6'])
  assert(!old.rules[0].compat)
  assert(!row.compat.previous)
  assert.deepEqual(revise(old,withAliases(old,{...candidate,rules:[row]})),[])
})

test('a linked change carries both prior versions, never unrelated siblings',()=>{
  const rows=['A','B','C'].map((id,i)=>({id,name:id,shared:'family',compat:{revision:1,requires:{},...(i<2?{group:'duo'}:{})}}))
  const old={version:11,rules:rows}
  const [a,b,...extra]=revise(old,{version:12,rules:[{...rows[0],name:'new'},...rows.slice(1)]})
  assert.deepEqual(extra,[])
  assert.equal(a.compat.revision,b.compat.revision)
  assert.deepEqual(b.compat.previous,[rows[1]])
  assert.deepEqual(revise(old,{version:12,rules:[a,b,rows[2]]}),[])
})
