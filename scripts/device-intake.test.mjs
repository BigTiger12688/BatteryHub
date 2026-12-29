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

const missing = request.replace(/VID:PID[\s\S]*?Device type: mouse/,"BatteryHub 1.2.0 · Windows\nType: mouse\nManual entry · HID metadata unavailable")
const detail = [
  "Wireless Receiver", "USB HID", "BatteryHub 1.2.0 · Windows", "HID usages: keyboard / mouse",
  "VID:PID 0738:A0AF", "HID release: 1001", "HID: interface usagePage:usage input/output/feature",
  "if0 0001:0002 8/0/0", "if2 FF00:FF00 33/33/9", "Device type: other"
].join("\r\n")

function followup(body, author=1) {
  const f=fixture(["status:needs-info"])
  f.issue.body=missing
  f.comments.push({id:1,user:{login:"github-actions[bot]"},body:"<!-- batteryhub-request-v1 --> request more info"})
  f.comments.push({id:2,user:{id:author,login:"reporter"},body})
  return f
}

test("a reporter can complete a manual request by email without triggering a trial",async()=>{
  const f=followup(detail+"\r\n[image: img.png]\r\n> VID:PID DEAD:BEEF\r\n> if0 FF00:0002 1/1/1")
  await f.run("issue_comment")
  assert.deepEqual(f.labels(),["bug","device-request","device:0738-a0af","status:info-received"])
  assert.equal(f.comments.length,2)
  assert.match(f.comments[0].body,/0738:A0AF/)
  assert.doesNotMatch(f.comments[0].body,/Wireless Receiver|DEAD|img\.png|request more info|experimental/i)
  const written=f.writes.length
  await f.run("issue_comment")
  await f.run()
  assert.equal(f.writes.length,written)
  assert.equal(f.issue.body,missing)
  f.comments[1].body=detail.replace("0738:A0AF","3100:1001")
  await f.run("issue_comment")
  assert.deepEqual(f.labels(),["bug","device-request","device:3100-1001","status:info-received"])
  f.comments.pop()
  await f.run("issue_comment")
  assert.deepEqual(f.labels(),["bug","device-request","status:needs-info"])
  assert.doesNotMatch(f.comments[0].body,/3100:1001/)
})

test("quotes, other authors, incomplete reports and Bluetooth never promote a manual request",async()=>{
  for(const f of [
    followup(detail,7),followup(detail.replace(/^/gm,"> ")),followup(detail.split("if0")[0]),
    followup(detail+"\nVID:PID 2345:6666"),followup(detail+"\n+ 2 more"),
    followup(detail.replace("if2 FF00:FF00","if? FF00:FF00")),followup("VID:PID 0738:A0AF"),
    followup("BatteryHub 1.2.0 · Windows\nVID:PID 2222:AAAA\nif5 0001:0001 1/1/1\n> "+detail),
  ]){
    await f.run("issue_comment")
    assert.deepEqual(f.writes,[])
  }
  const f=followup(detail)
  f.issue.body=missing.replace("2.4 GHz","Bluetooth")
  await f.run("issue_comment")
  assert.deepEqual(f.writes,[])
})

test("a conflicting second device cannot silently replace an earlier identity",async()=>{
  const f=followup(detail)
  await f.run("issue_comment")
  f.comments.push({id:3,user:{id:1},body:detail.replace("0738:A0AF","ABCD:1001")})
  await f.run("issue_comment")
  assert.ok(f.labels().includes("status:info-received"))
  assert.ok(!f.labels().some(x=>x.startsWith("device:")))
  f.comments.pop()
  f.issue.labels.push({name:waiting})
  await f.run()
  assert.deepEqual(f.labels(),["bug","device-request","device:0738-a0af",waiting])
  assert.match(f.comments[0].body,/Awaiting hardware/)
  f.issue.body=request
  await f.run()
  assert.deepEqual(f.labels(),["bug","device-request",device,waiting])
})

test("a changed reply cannot leave a stale label and a trial hold still wins",async()=>{
  const f=followup(detail)
  let reads=0
  const github={rest:{issues:f.api},paginate:async()=>structuredClone(++reads===1?f.comments:f.comments.slice(0,1))}
  const context={repo:{owner:"owner",repo:"repo"},issue:{number:11},eventName:"issue_comment"}
  await triage({github,context,light:true,trials:true})
  assert.equal(reads,2)
  assert.deepEqual(f.writes,[])
  f.issue.labels.push({name:"trial:hold"})
  await triage({github,context,light:true,trials:true})
  assert.equal(reads,2)
  assert.deepEqual(f.writes,[])
})

test("a pasted report is for review even when a known template and full automation are available",async()=>{
  const f=followup(detail)
  const result=await triage({
    github:{rest:{issues:f.api},paginate:async()=>structuredClone(f.comments)},
    context:{repo:{owner:"owner",repo:"repo"},issue:{number:11},eventName:"issue_comment"},
    light:false,trials:true,templates:{"0738:A0AF":{}}
  })
  assert.equal(result.status,"info-received")
  assert.deepEqual(f.labels(),["bug","device-request","device:0738-a0af","status:info-received"])
  assert.ok(!f.comments[0].body.includes("profile.json"))
})
