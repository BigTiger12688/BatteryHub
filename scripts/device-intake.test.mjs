// GitHub event tests run on Linux with no compiled classifier or network.
import test from "node:test"
import assert from "node:assert/strict"
import {duplicateOf, response, triage, trialFeedback} from "./device-request.mjs"

const device="device:374a-a337", waiting="status:awaiting-hardware-test"
const request=[
  "### Brand and exact model / 品牌和完整型号","VK M5 Super",
  "### Connection / 连接方式","2.4 GHz",
  "### BatteryHub device info / 设备信息","VID:PID 374A:A337","HID release: 0800",
  "if0 0001:0002 8/0/0","if2 FFFF:0002 0/0/65","Device type: mouse",
  "### Where can you see the battery level?","Windows",
  "### Can you test on the device?","Not available / 暂时无法协助"
].join("\n")

function fixture(labels=[],previous=[]) {
  const issue={number:11,title:"[Device] VK M5 Super",body:request,state:"open",user:{id:1,login:"reporter"},
    labels:["device-request","bug",...labels].map(name=>({name}))}
  const comments=[], writes=[]
  const api={
    get:async()=>({data:structuredClone(issue)}),
    listForRepo:async()=>({data:previous}),
    createLabel:async()=>{},
    addLabels:async({labels})=>{writes.push("add");issue.labels.push(...labels.map(name=>({name})))},
    removeLabel:async({name})=>{writes.push("remove");issue.labels=issue.labels.filter(l=>l.name!==name)},
    createComment:async({body})=>{writes.push("comment");comments.push({body,user:{login:"github-actions[bot]"},id:1})},
    updateComment:async({comment_id,body})=>{writes.push("update");comments.find(c=>c.id===comment_id).body=body}
  }
  const run=(eventName="issues")=>triage({light:true,github:{rest:{issues:api},paginate:async()=>comments},
    context:{repo:{owner:"owner",repo:"repo"},issue:{number:11},eventName}})
  return {issue,comments,run,writes,api,labels:()=>issue.labels.map(l=>l.name).sort()}
}

test("same reporter, same contents and earlier open issue only, never close automatically",async()=>{
  const previous=[]
  const f=fixture([],previous)
  const prior={...f.issue,number:10}
  for (const change of [{user:{id:2}},{body:request+"\nmore"},{state:"closed"},{pull_request:{}},
    {number:12},{title:"Another device"},{body:request.replace("0800","0801")},{body:request.replace("2.4 GHz","USB HID")}])
    assert.equal(duplicateOf(f.issue,[{...prior,...change}]),undefined)
  previous.push(prior)
  await f.run()
  assert.equal(f.issue.state,"open")
  assert.match(f.comments[0].body,/#10/)
  assert.ok(f.labels().includes("status:duplicate-review"))
  f.writes.length=0
  await f.run()
  assert.deepEqual(f.writes,[])
  f.issue.body+="\nAnother revision"
  assert.deepEqual(await f.run(),{native:true})
})

test("no native process for Bluetooth, missing interfaces or inconsistent declarations",async()=>{
  const f=fixture()
  assert.deepEqual(await f.run(),{native:true})
  assert.deepEqual(f.writes,[])
  for(const [body,status] of [[request.replace("2.4 GHz","Bluetooth"),"bluetooth"],
    [request.replaceAll(/^if.*$/gm,""),"needs-info"],[request.replace("Device type: mouse","Device type: mouse\nDevice type: keyboard"),"needs-review"]]){
    f.issue.body=body
    await f.run()
    assert.ok(f.labels().includes("status:"+status))
    assert.equal(f.comments.length,1)
  }
  f.issue.state="closed"
  f.writes.length=0
  await f.run()
  assert.deepEqual(f.writes,[])
})

test("manual progress supersedes stale advice after an edit",async()=>{
  const f=fixture([waiting,device,"status:auto-detect"])
  f.comments.push({id:1,user:{login:"github-actions[bot]"},body:"<!-- batteryhub-request-v1 --> old advice"})
  await f.run()
  assert.deepEqual(f.labels(),["bug","device-request",device,waiting])
  assert.match(f.comments[0].body,/Awaiting hardware/)
  assert.doesNotMatch(f.comments[0].body,/experimental|old advice/)
  f.issue.labels=f.issue.labels.filter(l=>l.name!==waiting)
  f.issue.labels.push({name:"status:awaiting-merge"})
  await f.run()
  assert.match(f.comments[0].body,/awaiting merge/)
  assert.equal(f.comments.length,1)
})

test("review flags are bound to the owner's trial, device, issue and hardware revision",async()=>{
  const f=fixture([waiting,device])
  const report={trial:1,issue:11,device:"374A:A337",fingerprint:"a".repeat(64),
    samples:[{verdict:"mismatch",release:0x800,cells:[{online:true,charging:false}]}]}
  const packet=r=>"```json\n"+JSON.stringify(r)+"\n```"
  const offer={id:2,user:{login:"owner"},body:"BatteryHub-11-"+report.fingerprint.slice(0,16)+".json"}
  const reply={id:3,user:{login:"volunteer",type:"User"},body:packet(report)}
  f.comments.push(offer,reply)
  for(const change of [{issue:10},{device:"374A:A338"},{fingerprint:"b".repeat(64)},{samples:[]},
    {samples:[{...report.samples[0],release:1}]},{samples:[null]}])
    assert.equal(trialFeedback(f.issue,[offer,{...reply,body:packet({...report,...change})}],"owner"),false)
  assert.equal(trialFeedback(f.issue,[offer,reply],"someone"),false)
  assert.equal(trialFeedback(f.issue,[offer,{...reply,id:1}],"owner"),false)
  assert.ok(trialFeedback(f.issue,[offer,{...reply,body:packet({...report,samples:[{verdict:"failed",failure:"timeout"}]})}],"owner"))
  await f.run("issue_comment")
  assert.ok(f.labels().includes("feedback-received"))
  assert.ok(f.labels().includes(waiting))
  f.comments.pop()
  await f.run("issue_comment")
  assert.ok(!f.labels().includes("feedback-received"))
  assert.deepEqual(f.comments,[offer])
})

test("avoid asking for captures or probing when the reporter cannot test",()=>{
  const unknown={status:"needs-capture",drivers:[],key:"374A:A337"}
  assert.ok(response({...unknown,limited:true,unavailable:true}).labels.includes("status:awaiting-tester"))
  assert.ok(response({...unknown,noReading:true}).labels.includes("status:needs-reference"))
  assert.doesNotMatch(response({...unknown,status:"vendor",limited:true}).body,/try experimental/i)
})

test("a concurrent close preempts all writes",async()=>{
  const f=fixture([waiting])
  let reads=0
  f.api.get=async()=>({data:{...f.issue,state:++reads>1?"closed":"open"}})
  await f.run()
  assert.deepEqual(f.writes,[])
})
