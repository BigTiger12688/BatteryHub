// One source file per rule. Build contracts from the last immutable release,
// never from unrelated changes on main or an app version.
import assert from 'node:assert/strict'
import {isDeepStrictEqual as equal} from 'node:util'
import {readFileSync, writeFileSync} from 'node:fs'
import {resolve,join} from 'node:path'
import {pathToFileURL} from 'node:url'
import {document} from './library.mjs'

const key = row => row.product ?? row.id
const body = ({compat, ...row}) => row
const policy = row => {
  const {previous, revision, ...fields} = row.compat ?? {}
  return fields
}
const bare = row => {
  const value = structuredClone(row)
  if (value.compat) delete value.compat.previous
  return value
}
export function requirements(row) {
  const caps = new Set()
  if (row.profile) caps.add('profile')
  if (row.driver) caps.add('binding')
  if (row.poll) caps.add('hid.poll')
  for (const field of ['idleWatch','chargeWatch']) {
    if ([row.powerPolicy,row.profile?.powerPolicy].some(p=>p && Object.hasOwn(p,field))) caps.add('power.'+field)
  }
  const c = row.config ?? {}
  for (const field of ['notification','radio','endpoints','wireless']) if (c[field]) caps.add('hid.'+field)
  // A link can report charging even when the default chargeWatch is omitted.
  for (const route of c.wireless?.routes ?? []) {
    const conditions = route.link?.frame?.charging
    if (Array.isArray(conditions) && conditions.length) caps.add('power.chargeWatch')
  }
  if (c.transactions) caps.add('protocol.transaction')
  if (c.calibration) caps.add('battery.calibration')
  for (const f of c.flows ?? []) {
    caps.add('protocol.flow')
    if (Object.hasOwn(f,'waitForSignal')) caps.add('hid.waitForSignal')
    if (f.system) caps.add('windows.source')
    if (f.system?.transport === 'gatt') caps.add('bluetooth.gatt')
    if (f.controllerFeed || f.system?.controllerFeed) caps.add('windows.controllerFeed')
    for (const step of f.steps ?? []) {
      if (step.replyCrc16) caps.add('protocol.replyCrc16')
      const op = ({setOutput:'output',get:'feature',send:'feature'})[step.op] ?? step.op
      if (['input','output','feature','pipe','control','property'].includes(op)) caps.add('hid.'+op)
      else if (op) caps.add('protocol.'+op)
    }
  }
  return Object.fromEntries([...caps].sort().map(name=>[name,1]))
}
// Move pre-contract display names into the next signed generation once.
// The existing V10 payload and its digest must never change.
export function withAliases(base,candidate) {
  if (base.version!==10 || candidate.version<=10) return candidate
  const aliases=new Map()
  for(const line of readFileSync(new URL('../device-library/legacy-model-names.tsv',import.meta.url),'utf8').trim().split(/\r?\n/)){
    const [id,name]=line.split('\t')
    if (!aliases.has(id)) aliases.set(id,[])
    aliases.get(id).push(name)
  }
  return {...candidate,rules:candidate.rules.map(row=>{
    const names=aliases.get(key(row))
    return !names || row.compat?.aliases ? row : {...row,compat:{...row.compat,aliases:names}}
  })}
}
function group(row) {
  if (row.compat?.group) return 'group:'+row.compat.group
  if (row.pair?.receiver) return 'pair:'+key(row).slice(0,4)+':'+row.pair.receiver
}
export function revise(base, candidate) {
  assert(candidate.version > base.version, 'Increment the library version first')
  const old = new Map(base.rules.map(r=>[key(r),r]))
  const seen = new Set()
  const updates = []
  const groups = new Map()
  for (const row of candidate.rules) {
    const name=group(row)
    if (!name) continue
    const prior=old.get(key(row))
    const state=groups.get(name)??{changed:false,revision:0}
    state.changed ||= !equal(row,prior)
    state.revision=Math.max(state.revision,prior?(prior.compat?.revision??1):0)
    groups.set(name,state)
  }
  for (const row of candidate.rules) {
    const id = key(row)
    assert(id && !seen.has(id),'Missing or duplicate ID '+id)
    seen.add(id)
    const prior = old.get(id)
    const batch=groups.get(group(row))
    if (!batch?.changed && equal(prior,row)) continue
    const fields = policy(row)
    // Preserve explicit higher requirements, even when an older builder
    // doesn't recognize the primitive yet.
    const requires = requirements(row)
    for (const [cap,n] of Object.entries(fields.requires??{})) {
      assert(Number.isSafeInteger(n) && n>0,'Invalid capability '+cap)
      requires[cap] = Math.max(n,requires[cap]??1)
    }
    fields.requires = requires
    const revision = batch ? batch.revision+1 : prior ? (prior.compat?.revision ?? 1)+1 : 1
    const compat = {revision,...fields}
    if (prior && !fields.noFallback && (batch || !equal(body(prior),body(row)) || !equal(prior.compat?.requires??requirements(prior),requires))) {
      const versions = [bare(prior),...(prior.compat?.previous ?? [])]
      // Keep the predecessor and newest compatible alternative per engine.
      const policies = new Set()
      compat.previous = versions.filter(v=>{
        // Related files need the same set of historical revisions.
        if(batch) return true
        const tag = JSON.stringify(Object.entries(v.compat?.requires??requirements(v)).sort())
        if (policies.has(tag)) return false
        policies.add(tag)
        return true
      })
      if(batch) compat.previous=compat.previous.slice(0,8)
      assert(compat.previous.length<=8,'Review compatibility history for '+id)
    } else if (prior && !fields.noFallback && prior.compat?.previous) {
      compat.previous=prior.compat.previous
    }
    const value = {...body(row),compat}
    assert(Buffer.byteLength(JSON.stringify(value))<=128*1024,'Rule exceeds installed file limit '+id)
    if (!equal(row,value)) updates.push(value)
  }
  for (const id of old.keys()) assert(seen.has(id),'Unexplained rule removal '+id)
  return updates
}
if (process.argv[1] && pathToFileURL(resolve(process.argv[1])).href===import.meta.url) {
  const [mode,from]=process.argv.slice(2)
  assert(['--check','--write'].includes(mode)&&from,'Use --check or --write PATH_TO_PREVIOUS_LIBRARY_JSON')
  const base=JSON.parse(readFileSync(from,'utf8'))
  const candidate=JSON.parse(document())
  const pending=revise(base,withAliases(base,candidate))
  if (mode==='--check') assert(!pending.length,'Run node scripts/library-revisions.mjs --write with the previous library. Pending '+pending.map(key).slice(0,10))
  for (const value of pending) {
    const file=key(value).replace(':','-').replace('*','any')+'.json'
    assert(/^[a-z0-9_.-]+\.json$/i.test(file))
    writeFileSync(join('device-library','rules',file),JSON.stringify(value)+'\n')
  }
  console.log(JSON.stringify({from:base.version,to:candidate.version,files:candidate.rules.length,prepared:pending.length}))
}
