// Real Windows classifier, importer, decoder and library validation. GitHub writes are simulated.
import {test} from "node:test"
import {createHash} from "node:crypto"
import {readFileSync} from "node:fs"
import assert from "node:assert/strict"
import {classify,parse,triage} from "./device-request.mjs"
import {checkTrial,selectTemplate,researchInput} from "./device-templates.mjs"
import {trialStore} from "./device-trial-git.mjs"
import {assess} from "./device-trials.mjs"

const keyboard=["SONiX key","342D:BEEF","2.4 GHz","0101","keyboard",["if1 0001:0006 8/0/0","if2 FF60:0061 33/33/0"]]
const vk=["VK M5 Super","374A:A337","2.4 GHz","0800","mouse",["if0 0001:0002 8/0/0","if1 0001:0006 8/0/0",
  "if1 0001:0080 2/0/0","if1 000C:0001 3/0/0","if1 FFFF:0001 4/0/0","if2 FFFF:0002 0/0/65"]]
// Retain the original public receipt. Run the pre-inclusion workflow on
// a fictional ID with the same packet layout, entirely outside the library.
const file="BatteryHub-10-550fd1c30d09c105.json"
const archived=JSON.parse(readFileSync("tests/fixtures/device-trials/"+file,"utf8"))
const mouse=structuredClone(vk)
mouse[0]="Example M5 Super"
mouse[1]="1234:A337"
const profile=structuredClone(archived)
profile.source.vid="1234"
profile.name=profile.name.replace("VK","Example")
const templates={
  [mouse[1]]:{
    revision:0x800,names:[mouse[0]],file,mode:"2.4g",profile,retryTimeoutMs:1000,
    layout:[[0,1,2,8,0,0],[1,1,6,8,0,0],[1,1,128,2,0,0],[1,12,1,3,0,0],
      [1,65535,1,4,0,0],[2,65535,2,0,0,65]],
    frames:[[0,0,0,72,1,0,1,2],[0,0,0,48,1,0,1,2],[0,0,0,61,1,1,1,2],
      [0,0,0,255,1,0,1,2]],expected:[72,48,-1,-1]
  }
}
const m220=["Lenovo Legion M220 Wireless RGB Gaming Mouse","17EF:627F","USB HID","0110","mouse",
  ["if0 0001:0002 8/0/65","if1 0001:0080 2/0/0","if1 000C:0001 3/0/0","if1 FF1C:0092 64/64/0","if1 FFEF:0000 64/64/0","if1 FFFE:0091 64/64/0"]]
function form([model,key,connection,release,type,interfaces]){
  return ["### Brand and exact model",model,"### Connection",connection,"### BatteryHub device info",
    "VID:PID "+key,"HID release: "+release,...interfaces,"Device type: "+type,
    "### Where can you see the battery level?","Windows","### Readings and symptoms","@untrusted",
    "### Can you test on the device?","Yes, I can try a profile and compare readings / 可以试用配置并对照读数"].join("\n")
}
const sample=(level,status="normal",release=0x800)=>({verdict:"match",reference:level?level+"%":"Offline",release,
  cells:[{value:level?level+"%":null,online:!!level,charging:status==="charging",full:false,muted:false,status}]})
function fixture(device=mouse){
  const labels=["device-request","bug"]
  const issue={number:123,title:"[Device] test",state:"open",body:form(device),user:{id:1,login:"op"},
    labels:labels.map(name=>({name}))}
  const comments=[],profiles=[],drafts=[]
  const api={
    get:async()=>({data:structuredClone(issue)}), listForRepo:async()=>({data:[]}),
    createLabel:async()=>{},addLabels:async({labels})=>issue.labels.push(...labels.map(name=>({name}))),
    removeLabel:async({name})=>issue.labels=issue.labels.filter(l=>l.name!==name),
    createComment:async({body})=>comments.push({body,id:1,user:{login:"github-actions[bot]"}}),
    updateComment:async({body,comment_id})=>{comments.find(c=>c.id===comment_id).body=body}
  }
  const store={current:async()=>true,flagStale:async n=>{store.stale=n},
    publish:async(n,trial)=>{profiles.push(trial);return "https://raw.githubusercontent.com/a/b/"+"c".repeat(40)+"/"+n+"/"+trial.filename},
    draft:async(n,trial,evidence)=>{drafts.push({trial,evidence});return 999}}
  const context={issue:{number:123},repo:{owner:"me",repo:"project"},payload:{}}
  const github={rest:{issues:api,repos:{getCollaboratorPermissionLevel:async()=>({data:{permission:"write"}})}},paginate:async()=>structuredClone(comments)}
  const run=(eventName="issues",light=false)=>triage({trials:true,templates,store,context:{...context,eventName},github,light})
  function feedback(samples,overrides={}){
    const report={trial:1,issue:123,device:device[1],version:"1.2.0",fingerprint:profiles.at(-1).fingerprint,samples,...overrides}
    comments.push({id:comments.length+1,user:{type:"User",id:1},body:"```json\n"+JSON.stringify(report)+"\n```"})
  }
  return {api,github,context,issue,comments,profiles,drafts,store,run,feedback,labels:()=>issue.labels.map(l=>l.name).sort()}
}

test("bundled revisions keep the old receipt and do not reissue a trial",async()=>{
  const f=fixture(vk)
  const raw=f.issue.body
  assert.equal(classify(raw).status,"layout-match")
  assert.equal(classify(raw.replace("0800","0801")).status,"layout-mismatch")
  assert.equal(classify(raw.replace("HID release: 0800","")).status,"id-only")
  assert.equal(selectTemplate(parse(raw),{status:"vendor"}),undefined)
  await f.run()
  assert.equal(f.profiles.length,0)
  const checked=checkTrial({...templates[mouse[1]],profile:archived},10)
  assert.equal(checked.filename,file)
})

test("only exact reviewed hardware can auto-issue a known query",()=>{
  const raw=form(mouse), result=classify(raw)
  for(const [before,after] of [["0800","0801"],["Example M5","Example M6"],["2.4 GHz","USB"],["mouse","keyboard"],
    ["if2","if1"],["65","64"],["if0","if? "],["A337","A338"],["if1 000C:0001 3/0/0",""],["if2","if2 FFFF:0002 0/0/65\nif2"],
    ["### Connection","### Connection\nBluetooth\n### Connection"]]){
    assert.equal(selectTemplate(parse(raw.replace(before,after)),result,templates),undefined)
  }
  assert.equal(selectTemplate(parse(raw),{status:"layout-match"},templates),undefined)
  assert.equal(selectTemplate(parse(raw),result),undefined)
  assert.doesNotMatch(JSON.stringify(researchInput(parse(raw))),/Example|untrusted/)
  const template=selectTemplate(parse(raw),result,templates)
  const checked=checkTrial(template,10)
  assert.notEqual(checked.filename,file)
  assert.equal(JSON.parse(checked.json).source.vid,"1234")
  assert.throws(()=>checkTrial({...template,expected:[1,2,-1]},10))
})

test("native M220 never issues a new trial and retires a matching managed receipt",async()=>{
  const f=fixture(m220)
  const d=parse(f.issue.body)
  assert.equal(classify(f.issue.body).status,"layout-match")
  for (const status of ["model-review","auto-detect","needs-capture","layout-match"]) {
    assert.equal(selectTemplate(d,{status,typeConflict:true}),undefined)
  }
  await f.run()
  assert.ok(f.labels().includes("status:layout-match"))
  assert.equal(f.profiles.length,0)
  assert.doesNotMatch(f.comments[0].body,/Trial profile|Download profile|Try a proposed profile/)
  const binding=createHash("sha256").update(JSON.stringify([f.issue.number,d.key,d.release,d.layouts,d.type,d.model,d.product,d.connection])).digest("hex")
  f.issue.labels=[{name:"device-request"},{name:"trial:managed"},{name:"status:awaiting-hardware-test"},{name:"device:17ef-627f"}]
  f.comments[0].body="<!-- batteryhub-request-v1 -->\n<!-- trial-v1 "+binding+" "+"a".repeat(64)+" "+"c".repeat(40)+" 0 -->"
  await f.run("issue_comment")
  assert.deepEqual(f.labels(),["device-request","device:17ef-627f","status:layout-match"])
  assert.match(f.comments[0].body,/Disable the old trial profile/)
  assert.match(f.comments[0].body,/come back to this issue, whether it worked or not/)
  assert.doesNotMatch(f.comments[0].body,/trial-v1|Download profile/)
  assert.equal(f.profiles.length,0)
  assert.equal(f.drafts.length,0)
})

test("feedback is scoped, accumulated and checked by Rust before staging",async()=>{
  const f=fixture()
  await f.run()
  assert.deepEqual(f.labels(),["bug","device-request","device:1234-a337","status:awaiting-hardware-test","trial:managed"])
  assert.doesNotMatch(f.comments[0].body,/@untrusted/)
  assert.ok(f.comments[0].body.includes(f.profiles[0].filename))
  assert.match(f.comments[0].body,/come back to this issue, whether it worked or not/)
  assert.deepEqual(await f.run("issue_comment",true),{native:true})
  f.feedback([sample(55)],{fingerprint:f.profiles[0].fingerprint.slice(0,16)+"0".repeat(48)})
  f.feedback([sample(54,"normal",0x801)])
  await f.run("issue_comment")
  assert.ok(!f.labels().includes("feedback-received"))
  f.feedback([sample(72)])
  await f.run("issue_comment")
  assert.ok(f.labels().includes("status:needs-more-tests"))
  f.feedback([sample(65)])
  await f.run("issue_comment")
  assert.match(f.comments[0].body,/offline state/)
  assert.equal(f.drafts.length,0)
  f.feedback([sample(null,"offline")])
  await f.run("issue_comment")
  assert.ok(f.labels().includes("status:awaiting-merge"))
  assert.equal(f.drafts[0].trial.rule.review.samples,3)
  assert.equal(f.drafts[0].trial.rule.id,"issue-123-1234-a337-0800")
  assert.equal(f.drafts[0].trial.metadata.rules,undefined)
  assert.match(f.comments[0].body,/PR #999/)
  assert.equal(f.comments.filter(c=>c.user.login==="github-actions[bot]").length,1)
  f.comments.pop()
  await f.run("issue_comment")
  assert.ok(f.labels().includes("status:needs-more-tests"))
  assert.ok(!f.labels().includes("status:awaiting-merge"))
  assert.equal(f.store.stale,123)
})

test("timeout revision changes only the timeout once and isolates old evidence",async()=>{
  const f=fixture()
  await f.run()
  const failure={failure:"timeout",verdict:"failed"}
  f.feedback([failure])
  await f.run("issue_comment")
  const revised=JSON.parse(f.profiles[0].json)
  revised.source.query.timeoutMs=1000
  assert.deepEqual(JSON.parse(f.profiles[1].json),revised)
  assert.notEqual(f.profiles[1].fingerprint,f.profiles[0].fingerprint)
  f.feedback([failure])
  await f.run("issue_comment")
  assert.ok(f.labels().includes("status:trial-failed"))
  assert.doesNotMatch(f.comments[0].body,/raw.githubusercontent/)
  assert.equal(f.drafts.length,0)
  f.issue.body=f.issue.body.replace("0800","0801")
  await f.run()
  assert.ok(f.labels().includes("status:needs-review"))
  assert.ok(!f.labels().includes("trial:managed"))
})

test("same-vendor SONiX only after explicit approval on unchanged form",async()=>{
  const f=fixture(keyboard)
  await f.run()
  assert.ok(f.labels().includes("status:needs-review"))
  assert.equal(f.profiles.length,0)
  f.issue.labels.push({name:"approve-trial"})
  f.context.payload={issue:structuredClone(f.issue),label:{name:"approve-trial"},sender:{login:"maintainer"}}
  await f.run()
  assert.equal(JSON.parse(f.profiles[0].json).source.pid,"BEEF")
  assert.ok(!f.labels().includes("approve-trial"))
})

test("no trial for missing consent, stale input or a contradictory reading",async()=>{
  const limited=fixture()
  limited.issue.body=limited.issue.body.replace(/Yes,.*/,"Not available / 暂时无法协助")
  await limited.run()
  assert.equal(limited.profiles.length,0)
  const stale=fixture()
  stale.store.current=async()=>false
  await assert.rejects(stale.run(),/Stale/)
  assert.equal(stale.profiles.length,0)
  const f=fixture(mouse)
  await f.run()
  f.feedback([sample(55),{...sample(60),reference:"67%"},sample(null,"offline")])
  await f.run("issue_comment")
  assert.ok(f.labels().includes("status:trial-failed"))
  assert.equal(f.drafts.length,0)
  const row={user:1,r:{samples:[sample(54)]}}
  assert.equal(assess([row,{...row,user:2}]),"review")
})
test("git publication is append only, pinned and idempotent, draft uses exactly two files",async()=>{
  const main="a".repeat(40),heads={main},pr=[],trees=[]
  const ok=data=>({data})
  const absent=()=>{throw Object.assign(Error("Missing"),{status:404})}
  const git={
    getRef:({ref})=>{const sha=heads[ref.slice(6)];return sha?ok({object:{sha}}):absent()},
    getCommit:({commit_sha})=>ok({tree:{sha:commit_sha},parents:[{sha:main}]}),
    createTree:({tree})=>{trees.push(tree);return ok({sha:String(trees.length).repeat(40)})},
    createCommit:({tree})=>ok({sha:tree}),
    createRef:({ref,sha})=>{assert.ok(!heads[ref.slice(11)]);heads[ref.slice(11)]=sha},
    updateRef:({ref,sha,force})=>{assert.equal(force,false);heads[ref.slice(6)]=sha}
  }
  const statuses=[]
  const repos={getCombinedStatusForRef:async()=>ok({statuses}),createCommitStatus:async args=>statuses.push(args),getContent:({ref,path})=>{
    const row=trees[Number(ref[0])-1]?.find(x=>x.path===path)
    if(!row) return absent()
    return ok({type:"file",encoding:"base64",content:Buffer.from(row.content).toString("base64")})
  }}
  const pulls={list:()=>ok(pr),create:args=>{
    pr.push({...args,labels:[],user:{login:"github-actions[bot]"},state:"open",number:43})
    return ok(pr[0])
  }}
  const flagged=[]
  const store=trialStore({rest:{git,repos,pulls,issues:{addLabels:async args=>flagged.push(args)}}},{owner:"a",repo:"b"},main)
  const trial={filename:"BatteryHub-123-550fd1c30d09c105.json",json:"{}",fingerprint:"a".repeat(64),
    rule:{id:"issue-123-374a-a337-0800",release:2048,review:{issue:123,fingerprint:"a".repeat(64),samples:3}},metadata:{version:10}}
  assert.equal(await store.current(),true)
  const url=await store.publish(123,trial)
  assert.equal(url,"https://raw.githubusercontent.com/a/b/"+"1".repeat(40)+"/123/"+trial.filename)
  assert.equal(await store.publish(123,trial),url)
  await assert.rejects(store.publish(123,{...trial,json:"changed"}),/Conflicting/)
  assert.equal(await store.draft(123,trial,"digest"),43)
  assert.equal(await store.draft(123,trial,"digest"),43)
  assert.equal(await store.draft(123,trial,"stale"),null)
  pr[0].head={sha:heads["device-review/issue-123"]}
  await store.flagStale(123)
  assert.equal(flagged[0].issue_number,43)
  assert.equal(pr.length,1)
  assert.deepEqual(statuses.map(s=>[s.sha,s.state,s.context]),[
    [heads["device-review/issue-123"],"success","BatteryHub / device evidence"],
    [heads["device-review/issue-123"],"failure","BatteryHub / device evidence"]])

  assert.equal(pr[0].draft,true)
  assert.equal(trees.length,2)
  assert.deepEqual(trees[1].map(f=>f.path),["device-library/metadata.json","device-library/rules/issue-123-374a-a337-0800.json"])
  assert.equal(heads.main,main)
  pr.pop()
  heads["device-review/issue-123"]="f".repeat(40)
  assert.equal(await store.draft(123,trial,"digest"),null)
  assert.equal(statuses.length,2)
  assert.equal(pr.length,0)
})
test("owner trials accept matching volunteers without reposting on unrelated activity",async()=>{
  const f=fixture()
  f.issue.number=f.context.issue.number=10
  f.issue.body=f.issue.body.replace(/Yes,.*/,"Not available / 暂时无法协助")
  f.issue.labels.push({name:"status:awaiting-hardware-test"},{name:"device:1234-a337"})
  const candidate=selectTemplate(parse(f.issue.body),classify(f.issue.body),templates)
  const offered=checkTrial(candidate,10)
  f.comments.push({id:1,user:{login:"github-actions[bot]"},body:"<!-- batteryhub-request-v1 --> existing"},
    {id:2,user:{login:"me"},body:offered.filename})
  await f.run("issue_comment")
  assert.equal(f.profiles.length,0)
  f.profiles.push(offered)
  f.feedback([sample(65),sample(66),sample(null,"offline")],{issue:10})
  f.comments.at(-1).user.id=2
  await f.run("issue_comment")
  assert.equal(f.drafts.length,1)
  assert.equal(f.comments[1].body,offered.filename)
  f.issue.labels.push({name:"trial:hold"})
  await f.run("issue_comment")
  assert.equal(f.drafts.length,1)
})

test("approved SONiX snapshot cannot be reused for an edited issue",async()=>{
  const f=fixture(keyboard)
  f.issue.labels.push({name:"approve-trial"})
  f.context.payload={issue:structuredClone(f.issue),label:{name:"approve-trial"},sender:{login:"maintainer"}}
  f.issue.body=f.issue.body.replace("BEEF","BEEA")
  await f.run()
  assert.equal(f.profiles.length,0)
  assert.ok(f.labels().includes("status:needs-review"))
})

const hub={owner:"BigTiger12688",repo:"BatteryHub"}
function sharingFixture() {
  const f=fixture()
  const writes=[]
  const topics=[]
  Object.assign(f.context,{repo:hub,ref:"refs/heads/main"})
  f.store.publish=async (n,trial)=>{
    f.profiles.push(trial)
    return "https://raw.githubusercontent.com/BigTiger12688/BatteryHub/"+"b".repeat(40)+"/"+n+"/"+trial.filename
  }
  f.github.graphql=async(query,vars)=>{
    if(query.includes("query TrialCategory")) return {repository:{id:"root",discussionCategory:{id:"hub"}}}
    if(query.includes("query FindTrial")) {
      assert.equal(vars.category,"hub")
      const first=!vars.after
      return {repository:{discussions:{nodes:first ? [] : topics,pageInfo:{hasNextPage:first,endCursor:first?"next":null}}}}
    }
    const input=vars.input
    writes.push(input)
    if(query.includes("mutation ShareTrial")) {
      assert.equal(input.repositoryId,"root")
      assert.equal(input.categoryId,"hub")
      const topic={...input,url:"https://github.com/BigTiger12688/BatteryHub/discussions/200",id:"d"+topics.length,
        author:{login:"github-actions",__typename:"Bot"}}
      topics.push(topic)
      return {createDiscussion:{discussion:topic}}
    }
    assert.match(query,/mutation ReviseTrial/)
    const topic=topics.find(x=>x.id===input.discussionId)
    assert.ok(topic)
    Object.assign(topic,input)
    return {updateDiscussion:{discussion:topic}}
  }
  return {...f,writes,topics}
}

test("an offline-checked trial reaches the sharing center with the exact file and no applicant text",async()=>{
  const f=sharingFixture()
  await f.run()
  assert.equal(f.writes.length,1)
  const [topic]=f.topics
  assert.match(topic.title,/Example M5 Super · 2\.4 GHz · 1234:A337/)
  assert.match(topic.body,/0800.+FFFF:0002/)
  assert.match(topic.body,/Hardware verification pending/)
  assert.ok(topic.body.includes("https://github.com/BigTiger12688/BatteryHub/raw/"+"b".repeat(40)+"/123/"+f.profiles[0].filename))
  assert.ok(topic.body.includes(f.profiles[0].fingerprint))
  assert.match(topic.body,/issues\/123\)/)
  assert.doesNotMatch(topic.body,/@untrusted|@op|\x60\x60\x60|query\.bytes/)
  await f.run()
  f.feedback([sample(36)])
  await f.run("issue_comment")
  assert.equal(f.writes.length,1)
  f.feedback([sample(25),sample(null,"offline")])
  await f.run("issue_comment")
  assert.equal(f.topics.length,1)
  assert.match(topic.title,/待审核/)
  assert.doesNotMatch(topic.body,/Download JSON|feedback.*sample|trialProfile|\.json/)
})

test("revised trials update the same topic and pause downloads when a read fails",async()=>{
  const f=sharingFixture()
  await f.run()
  const fail={verdict:"failed",failure:"timeout"}
  f.feedback([fail])
  await f.run("issue_comment")
  assert.equal(f.topics.length,1)
  const [topic]=f.topics
  assert.match(topic.body,/timeout changed/)
  assert.ok(!topic.body.includes(f.profiles[0].filename))
  assert.ok(topic.body.includes(f.profiles[1].filename))
  f.feedback([fail])
  await f.run("issue_comment")
  assert.match(topic.title,/暂停试读/)
  assert.doesNotMatch(topic.body,/Download JSON|\.json/)
})

test("share failure keeps the trial receipt, retries do not touch manual posts, forks or spoofed posts",async()=>{
  const f=sharingFixture()
  const real=f.github.graphql
  f.github.graphql=async()=>{throw Error("Discussions unavailable")}
  await assert.rejects(f.run(),/Discussions unavailable/)
  assert.ok(f.labels().includes("trial:managed"))
  assert.ok(f.comments[0].body.includes(f.profiles[0].filename))
  f.github.graphql=real
  await f.run()
  assert.equal(f.writes.length,1)
  const topic=f.topics[0]
  const manual={...topic,author:{__typename:"User",login:hub.owner},body:topic.body.split("\n")[0]+"\nPrivate maintainer copy"}
  f.topics[0]=manual
  await f.run()
  assert.equal(f.writes.length,1)
  manual.author.login="github-actions"
  await f.run()
  assert.equal(f.writes.length,2)
  assert.equal(f.topics.length,2)
  assert.ok(manual.body.endsWith("Private maintainer copy"))
  for(const props of [{ref:"refs/heads/unrelated"},{repo:{...hub,owner:"other"}}]) {
    const fork=sharingFixture()
    Object.assign(fork.context,props)
    fork.github.graphql=async()=>assert.fail("Unexpected access to Discussions")
    await fork.run()
    assert.equal(fork.writes.length,0)
  }
})

test("share refuses a redirect or edited hardware identifier before accessing Discussions",async()=>{
  const f=sharingFixture()
  f.store.publish=async(n,t)=>"https://example.invalid/"+"b".repeat(40)+"/"+n+"/"+t.filename
  f.github.graphql=async()=>assert.fail("No external link may reach Discussions")
  await assert.rejects(f.run(),/Invalid trial attachment/)
  const g=sharingFixture()
  const publish=g.store.publish
  g.store.publish=async(n,t)=>{
    t.json=t.json.replace("A337","A336")
    return publish(n,t)
  }
  g.github.graphql=f.github.graphql
  await assert.rejects(g.run(),/Invalid trial attachment/)
})
