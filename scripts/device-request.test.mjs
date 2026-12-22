import {test} from "node:test"
import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {libraryStatus, classify, parse, candidatePatch, triage, response} from "./device-request.mjs"

const keyboard = "if0 0001:0006 9/2/0"
const sonix = "if2 FF60:0061 33/33/0"
const by = "if1 FF02:0002 20/20/0"
function body(id,layout,link="2.4 GHz") {
  return ["### Brand and exact model / 品牌和完整型号","Test device",
    "### Connection / 连接方式",link,"### BatteryHub device info / 设备信息","```text",
    "BatteryHub · Windows","VID:PID "+id,keyboard,layout,"```",
    "### Readings and symptoms / 对照读数与实际表现","VID:PID 9999:1234\n@someone"].join("\r\n")
}
test("new and upstream device reports, unknown lengths and ambiguous IDs",()=>{
  assert.equal(parse("IDs 1234:abcd\nHID: if0 0001:0006 9/2/0,if2 FF60:0061 33/33/0").layouts.length,2)
  assert.equal(classify("BatteryHub · Windows").status,"needs-info")
  assert.equal(classify("VID:PID 342D:BEEF\nif? FF60:0061 ?").status,"needs-info")
  assert.equal(classify(body("342D:BEEF",sonix+"\nVID:PID 1234:ABCD")).status,"needs-info")
  assert.equal(classify(body("342D:BEEF",sonix,"Bluetooth")).status,"bluetooth")
})
test("reviewed library profiles require the same revision, usage and report type",()=>{
  const rules=[{release:0xA001,profile:{source:{type:"input",vid:"342D",pid:"BEEF",usagePage:"FF60",usage:"0061",length:33}}}]
  const data=parse(body("342D:BEEF",sonix+"\nHID release: A001"))
  assert.equal(libraryStatus(data,rules),"listed")
  assert.equal(libraryStatus({...data,release:0xA002},rules),"needs-review")
  assert.equal(libraryStatus({...data,release:undefined},rules),"needs-review")
  rules[0].profile.source.type="feature"
  assert.equal(libraryStatus(data,rules),"needs-review")
  assert.equal(libraryStatus({...data,pid:1},rules),null)
})
test("classifier uses actual lookup tables, vendor rules and transport exclusions",()=>{
  for(const [id,layout,want] of [
    ["3547:0411","if1 FF90:0001 64/64/0","listed"],
    ["3547:0412","if1 FF90:0001 64/64/0","needs-review"],
    ["046D:C542",keyboard,"vendor"],
    ["1234:5678","if1 FF02:0002 17/17/0","auto-detect"],
    ["1234:5678",sonix,"needs-capture"],
    ["342D:BEEF",sonix+"\nif3 FF60:0061 33/33/0","needs-review"],
    ["342D:BEEF",sonix+"\n+ 3 more","needs-review"],
    ["342D:BEEF",sonix,"pid-add"],["41E4:BEEF",by,"pid-add"]
  ]) assert.equal(classify(body(id,layout)).status,want,id)
})
test("only unambiguous candidates produce applicable numeric patches",()=>{
  for(const [id,layout] of [["342D:BEEF",sonix],["41E4:BEEF",by]]) {
    const patch=candidatePatch(body(id,layout))
    assert.ok(!patch.includes("@someone"))
    execFileSync("git",["apply","--check","-"],{input:patch})
  }
  assert.throws(()=>candidatePatch(body("342D:E479",sonix)))
  assert.throws(()=>candidatePatch(body("1234:ABCD",by)))
})
test("edited requests update one bot comment, group same IDs, and preserve human labels and titles", async()=>{
  const issue={body:body("342D:BEEF",sonix),title:"Human title",labels:[{name:"device-request"},{name:"bug"}],state:"open"}
  const comments=[]
  const api={
    get:async()=>({data:issue}),createLabel:async()=>{},
    addLabels:async({labels})=>{issue.labels.push(...labels.filter(n=>!issue.labels.some(l=>l.name===n)).map(name=>({name})))},
    removeLabel:async({name})=>{issue.labels=issue.labels.filter(l=>l.name!==name)},
    listForRepo:async()=>({data:[{number:7},{number:8}]}),
    createComment:async({body})=>comments.push({body,id:1,user:{login:"github-actions[bot]"}}),
    updateComment:async({body})=>{comments[0].body=body}
  }
  const input={github:{rest:{issues:api},paginate:async()=>comments},context:{repo:{},issue:{number:7}}}
  await triage(input)
  assert.match(comments[0].body,/#8/)
  assert.doesNotMatch(comments[0].body,/@someone|#7/)
  issue.body=body("1234:5678",keyboard)
  await triage(input)
  assert.equal(comments.length,1)
  assert.deepEqual(issue.labels.map(l=>l.name).sort(),["bug","device-request","device:1234-5678","status:needs-capture"])
})

test("triage separates transport, category, standard power and hardware revisions",()=>{
  const id="342D:BEEF"
  for (const info of ["HID release: 0010, 0012","Device type: mouse","Device type: gamepad"]) {
    const issue=body(id,sonix+"\n"+info)
    assert.equal(classify(issue).status,"needs-review")
    assert.throws(()=>candidatePatch(issue))
  }
  assert.equal(classify(body(id,sonix+"\nHID release: 0012\nDevice type: keyboard")).status,"pid-add")
  assert.equal(classify(body(id,sonix+"\nif3 0085:0065 8/0/0")).status,"standard")
  assert.equal(classify(body("1234:5678","if1 FF02:0002 17/17/0\n+ 1 more")).status,"needs-review")
  assert.equal(classify("Example\nBluetooth\nType: gamepad").status,"bluetooth")
  assert.equal(classify(body(id,sonix,"BLE")).status,"bluetooth")
})

test("direct Bluetooth does not inherit a receiver issue label or a USB trial",()=>{
  const result=classify(body("342D:BEEF",sonix,"Bluetooth"))
  const reply=response(result)
  assert.deepEqual(reply.labels,["device-request","status:bluetooth"])
  assert.doesNotMatch(reply.body,/Try a proposed profile|342D:BEEF/)
  assert.match(response(classify(body("1234:5678",sonix))).body,/Try a proposed profile/)
})

test("unknown devices get evidence requests appropriate to the owner's resources",()=>{
  const reply=(ref, testing)=>response(classify(body("1234:5678",sonix)+
    "\n### Where can you see the battery level? / 在哪里能看到电量？\n"+ref+
    "\n### Can you test on the device? / 你能用实物协助验证吗？\n"+testing)).body
  const vendor="Vendor app or website / 厂商软件或网页"
  const ok="Yes, I can try a profile and compare readings / 可以试用配置并对照读数"
  assert.match(reply(vendor,ok),/reserve a new reading/)
  const none=reply("No reading found / 暂未找到",ok)
  assert.match(none,/without capturing/)
  assert.doesNotMatch(none,/Try a proposed profile/)
  assert.match(reply(vendor,"I can provide observations only / 只能补充读数或现象"),/Another owner/)
  const later=reply(vendor,"Not available / 暂时无法协助")
  assert.match(later,/No testing is requested/)
  assert.doesNotMatch(later,/Try a proposed profile|@someone/)
})
