import test from 'node:test'
import assert from 'node:assert/strict'
import {render,points,update} from './star-curve.mjs'

test('repeat runs replace the current UTC day, and losses remain visible',()=>{
  const first=render([['2026-01-01',0],['2026-01-02',2]])
  const next=update(first,'2026-01-02',3)
  const loss=update(next,'2026-01-04',1)
  assert.deepEqual(points(loss),[['2026-01-01',0],['2026-01-02',3],['2026-01-04',1]])
  assert.equal(update(loss,'2026-01-04',1),loss)
  assert.throws(()=>update(next,'2026-01-01',7))
})

test('malformed history cannot replace the curve or inject strings into it',()=>{
  const svg=render([['2026-01-01',0],['2026-01-02',9]])
  for(const v of [-1,NaN,1.1,{},'login']) assert.throws(()=>update(svg,'2026-01-03',v))
  assert.throws(()=>update(svg,'2026-02-30',9))
  assert.throws(()=>points(svg.replace('data-days="2"','data-days="3"')))
  assert.ok(!update(svg+'<script>private</script>','2026-01-03',8).includes('private'))
})
