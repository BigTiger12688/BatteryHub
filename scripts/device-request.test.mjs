import {test} from "node:test"
import assert from "node:assert/strict"
import {execFileSync} from "node:child_process"
import {document as deviceLibrary} from "./library.mjs"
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
test("a short feature report cannot borrow a longer query and a vendor-only controller needs identification",()=>{
  const mouse=body("25A7:FA61","if1 FF01:0000 8/0/0\nif1 FF02:0002 0/0/8\nHID release: 0624\nDevice type: mouse")
  assert.equal(classify(mouse).status,"needs-capture")
  assert.equal(response(classify(mouse+"\n### Where can you see the battery level?\nNo reading found / 暂未找到")).labels[1],"status:needs-reference")
  const pad=body("0B05:19AF","if2 FF72:00A1 65/65/0\nDevice type: gamepad").replace(keyboard,"")
  assert.equal(classify(pad).checkReceiver,true)
  assert.match(response(classify(pad)).body,/Unplug the controller receiver/)
  assert.ok(!classify(pad.replace("if2","if0 0001:0005 8/0/0\nif2")).checkReceiver)
  assert.ok(!classify(pad.replace("gamepad","mouse")).checkReceiver)
})

test("composite receivers select the requested collection independently of row order",()=>{
  const mouse=body("362D:D107",[
    "HID release: 0107","if1 008C:0001 33/33/0 col01","if1 FFC1:0001 64/64/0 col02",
    "if3 FF60:0061 33/33/0","Device type: mouse"
  ].join("\n")).replace("Test device","JZ M5")
  assert.equal(classify(mouse).status,"layout-match")
  assert.equal(classify(mouse.replace("64/64/0","64/33/0")).status,"layout-mismatch")
  assert.equal(classify(mouse.replace("type: mouse","type: keyboard")).status,"model-review")
  const vendor="if2 FF00:0001 64/65/0 col02"
  const siblings=["if2 FF01:0001 64/64/0 col03","if2 FF02:0001 64/64/0 col01",
    "if4 FF00:00FF 64/65/0","HID release: 1011","Device type: keyboard"]
  const keyboard=first=>body("0B05:1D6A",[...siblings,first].join("\n"),"USB HID")
    .replace("Test device","ASUS TX75 ANALOG GAMING KEYBOARD")
  assert.equal(classify(keyboard(vendor)).status,"layout-match")
  assert.equal(classify(keyboard(vendor.replace(" col02",""))).status,"id-only")
  assert.equal(classify(keyboard(vendor.replace("col02","col04"))).status,"layout-mismatch")
  assert.equal(classify(keyboard(vendor.replace("if2","if3"))).status,"layout-mismatch")
  assert.equal(classify(keyboard(vendor.replace("64/65","64/0"))).status,"layout-mismatch")
  assert.equal(classify(keyboard(vendor.replace("FF00","FF01"))).status,"needs-review")
  assert.equal(classify(keyboard(vendor+"\n"+vendor)).status,"needs-review")
  assert.equal(classify(keyboard(vendor+"\n+ 2 more")).status,"needs-info")
  assert.equal(classify(keyboard(vendor).replace("type: keyboard","type: gamepad")).status,"model-review")
})

test("every bundled model can pass its own reply selector and open selectors have a neutral name",()=>{
  const {rules}=JSON.parse(deviceLibrary())
  let checked=0
  for(const rule of rules) for(const flow of rule.config?.flows ?? []){
    if(!flow.modelAt && !flow.models?.length) continue
    const id=rule.product ?? rule.id
    const [report,pos]=flow.modelAt
    const step=flow.steps[report]
    assert.ok(step && flow.models?.length && pos<step.min,id)
    const codes=new Set(flow.models.map(([code])=>code))
    assert.equal(codes.size,flow.models.length,id)
    // Check only predicates on the model byte. Conditions on other fields
    // require real frames and are covered by protocol replay tests.
    function canPass(code){
      const allows=([,offset,lo,hi,mask])=>offset!==pos || (lo<=(code&mask) && (code&mask)<=hi)
      const rejects=group=>group?.length && group.every(c=>c[1]===pos && allows(c))
      return (step.accept??[]).every(allows) &&
        (!step.acceptAny?.length || step.acceptAny.some(group=>group.every(allows))) &&
        (!step.ranges?.length || step.ranges.some(([offset,lo,hi])=>offset!==pos || (lo<=code && code<=hi))) &&
        !rejects(step.reject) && !step.rejectAny?.some(rejects) &&
        flow.fields.some(field=>
          (field.when??[]).every(c=>c[0]!==report || allows(c)) &&
          !(field.unless?.length && field.unless.every(c=>c[0]===report) && rejects(field.unless)))
    }
    for(const code of codes) assert.ok(canPass(code),id+" disallows mapped model "+code)
    if(flow.models.some(([,,name])=>name===flow.name)){
      for(let code=0;code<256;code++)
        assert.ok(codes.has(code) || !canPass(code),id+" can mislabel an unknown model as "+flow.name)
    }
    checked++
  }
  assert.ok(checked>0)
})
test("new and upstream device reports, unknown lengths and ambiguous IDs",()=>{
  assert.equal(parse("IDs 1234:abcd\nHID: if0 0001:0006 9/2/0,if2 FF60:0061 33/33/0").layouts.length,2)
  assert.equal(classify("BatteryHub · Windows").status,"needs-info")
  assert.equal(classify("VID:PID 342D:BEEF\nif? FF60:0061 ?").status,"needs-info")
  assert.equal(classify(body("342D:BEEF",sonix+"\nVID:PID 1234:ABCD")).status,"needs-info")
  assert.equal(classify(body("342D:BEEF, 1234:ABCD",sonix)).status,"needs-info")
  assert.equal(classify(body("342D:BEEF",sonix+"\nif4 FF60:0061 33/33")).status,"needs-review")
  assert.equal(classify(body("342D:BEEF",sonix,"Bluetooth")).status,"bluetooth")
})
test("reviewed library profiles require the same revision, usage and report type",()=>{
  const rules=[{release:0xA001,profile:{source:{type:"input",vid:"342D",pid:"BEEF",usagePage:"FF60",usage:"0061",length:33}}}]
  const data=parse(body("342D:BEEF",sonix+"\nHID release: A001"))
  assert.equal(libraryStatus(data,rules),"layout-match")
  assert.equal(libraryStatus({...data,release:0xA002},rules),"layout-mismatch")
  assert.equal(libraryStatus({...data,release:undefined},rules),"needs-info")
  assert.equal(libraryStatus({...data,incomplete:true},rules),"needs-info")
  assert.equal(libraryStatus(data,[...rules,{...rules[0],release:0xA002}]),"shared-id")
  assert.equal(libraryStatus(data,[...rules,{product:"342D:BEEF"}]),"shared-id")
  assert.equal(libraryStatus(data,[...rules,{id:"342D:BEEF",adapter:"Board"}]),"shared-id")
  rules[0].profile.source.query={type:"output",bytes:[0,1]}
  assert.equal(libraryStatus(data,rules),"layout-mismatch")
  delete rules[0].profile.source.query
  rules[0].profile.source.type="feature"
  assert.equal(libraryStatus(data,rules),"layout-mismatch")
  assert.equal(libraryStatus({...data,pid:1},rules),null)
})
test("classifier uses actual lookup tables, vendor rules and transport exclusions",()=>{
  const audio = body("3547:0411","if1 FF90:0001 64/64/0")
  assert.equal(classify(audio.replace("Test device","Hollyland LARK A2")).status,"layout-match")
  for(const [id,layout,want] of [
    ["3547:0411","if1 FF90:0001 64/64/0","model-review"],
    ["3547:0412","if1 FF90:0001 64/64/0","needs-review"],
    ["046D:C542",keyboard,"needs-capture"],
    ["046D:C542","if1 FF00:0001 7/7/0","vendor"],
    ["1234:5678","if1 FF02:0002 17/17/0","auto-detect"],
    ["1234:5678",sonix,"needs-capture"],
    ["342D:BEEF",sonix+"\nif3 FF60:0061 33/33/0","needs-review"],
    ["342D:BEEF",sonix+"\n+ 3 more","needs-review"],
    ["342D:BEEF",sonix,"pid-add"],["41E4:BEEF",by,"pid-add"]
  ]) assert.equal(classify(body(id,layout)).status,want,id)
})
test("a vendor match requires the actual collection, direction and report size",()=>{
  const receiver="if1 0001:0002 8/0/0\nif1 0001:0080 2/0/0\nif1 000C:0001 3/0/0\nif1 FF00:000E 32/32/0"
  for(const [id,layout,status] of [
    ["3151:3020",receiver,"needs-capture"],
    ["3151:3020","if1 FFFF:0002 0/0/64","needs-capture"],
    ["3151:3020","if1 FFFF:0002 0/0/65","auto-detect"],
    ["046D:C542","if1 FF00:0002 20/0/20","needs-capture"],
    ["046D:C542","if1 FF00:0001 7/7/0\nif1 FF00:0002 20/20/0","vendor"],
    ["046D:C542","if1 FF00:0001 7/7/0\nif2 FF00:0001 7/7/0","needs-review"],
    ["046D:C534","if1 FF00:0002 20/0/0","layout-mismatch"],
    ["046D:C534","if1 FF00:0002 20/20/0","shared-id"],
    ["5253:1019","if1 FF01:0001 65/65/65","vendor"],
    ["5253:1019","if1 FF01:0001 65/65/64","needs-capture"],
    ["5253:1019","if1 FF01:0001 65/65/65\nif2 FF01:0001 65/65/65","needs-review"],
    ["5253:1020","if1 FF01:0001 65/65/65","layout-match"],
    ["5253:1021","if1 FF01:0001 65/65/65","layout-match"],
    ["5253:1020","if1 FF01:0001 65/65/64","layout-mismatch"],
    ["5253:1020","if1 FF01:0001 65/65/65\nif2 FF01:0001 65/65/65","needs-review"],
    ["0B0E:2E51","if2 FF00:0001 64/64/0\nif2 FF00:0005 64/64/0","vendor"],
    ["0B0E:1000","if1 FF00:0005 64/64/0","needs-capture"],
    ["3434:BEEF",sonix,"vendor"],
    ["3434:BEEF",sonix+"\n"+sonix,"needs-review"],
    ["3434:D027",sonix,"layout-mismatch"],
    ["3434:D027",sonix.replace("if2","if1"),"model-review"]
  ]) {
    const request=body(id,layout), result=classify(request)
    assert.equal(result.status,status,id+" "+layout)
    const reply=response(result)
    assert.doesNotMatch(reply.body,/已支持|already supported/i)
    if(status!=="auto-detect") assert.doesNotMatch(reply.body,/实验性探测|experimental detection/i)
    if(status==="vendor") assert.match(reply.body,/同厂商|same vendor/)
    assert.throws(()=>candidatePatch(request))
  }
})
test("a receiver layout cannot identify a child selected by its reply (issue #22)",()=>{
  const hid="HID release: 0032\nif2 FF80:0001 64/64/0\nif3 FF70:0071 65/65/0\nif4 FF81:0001 64/64/0\nDevice type: keyboard"
  for (const name of ["MCHOSE G87 V3 2.4G","MCHOSE K87 V3","Unlisted keyboard"]) {
    const request=body("3837:1015",hid).replace("Test device",name)
    const result=classify(request)
    const reply=response(result)
    assert.deepEqual(reply.labels,["device-request","status:shared-id","device:3837-1015"])
    assert.deepEqual(result.drivers,[])
    assert.match(reply.body,/无需重复提交/)
    assert.doesNotMatch(reply.body,/Try a proposed profile|HID product|@someone|MCHOSE|Unlisted keyboard/)
    assert.throws(()=>candidatePatch(request))
  }
  for (const id of ["1D57:FA60","1915:0723","2516:01B7","3434:D030","3367:1970"])
    assert.equal(classify(body(id,keyboard)).status,"shared-id",id)
})
test("shared IDs and name-gated receivers stay open for review, including issue #4",()=>{
  const g7=body("A8A5:2255","if0 0001:0002 9/0/0\nif2 FF01:0010 65/65/0\nHID release: 0200")
    .replace("Test device","MCHOSE G7").concat("\n产品串是 MCHOSE G7")
  const reply=response(classify(g7))
  assert.deepEqual(reply.labels,["device-request","status:shared-id","device:a8a5-2255"])
  assert.match(reply.body,/无需重复提交/)
  assert.doesNotMatch(reply.body,/Try a proposed profile|@someone|MCHOSE G7/)
  assert.throws(()=>candidatePatch(g7))
  assert.match(response({...classify(g7),unavailable:true}).body,/Possible shared ID/)
  for(const [id,hid] of [
    ["2DC8:202E","if1 FFA0:0001 64/64/0"],["2DC8:2028","if1 FFA0:0001 64/64/0"],
    ["36B0:3002",sonix],["10D6:B011","if0 FF90:0001 64/64/0"],
    ["320F:22A0","if1 FF1C:0092 64/64/0"],
    ["A8A5:2255","if2 FF01:0010 65/65/0"],["05AC:024F",sonix],
    ["38A6:0001","if0 FF90:0001 64/64/0"],["320F:5055","if1 FF1C:0092 64/64/0"]
  ]){
    const result=classify(body(id,hid))
    assert.equal(result.status,"shared-id",id)
    assert.match(response(result).body,/HID product.*HID release/)
  }
})
test("known IDs alone cannot confirm a device, even with generic keyboard and mouse collections",()=>{
  for(const [id,hid,want] of [
    ["3547:0411","if1 FF90:0001 64/63/0","layout-mismatch"],
    ["3547:0411","if1 FF90:0002 64/64/0","layout-mismatch"],
    ["3547:0411","if1 FF90:0001 64/64/0\n+ 3 more","needs-info"],
    ["3547:0411","if1 FF90:0001 64/64/0\nHID scope: incomplete","needs-info"],
    ["3547:0411","if1 FF90:0001 64/64/0\nif2 FF90:0001 64/64/0","needs-review"],
    ["342D:E479",sonix,"layout-match"],
    ["342D:E479",sonix+"\nDevice type: mouse","model-review"],
    ["342D:E479","if? FF60:0061 33/33/0","needs-info"],
    ["3434:D032","if2 FFFF:0001 0/0/65","layout-mismatch"],
    ["3434:D032",sonix,"model-review"],
    ["3151:5054","if2 FFFF:0002 0/0/63","layout-mismatch"],
    ["054C:0FA8","if1 0001:0002 9/0/0","model-review"],
  ]){
    const request=body(id,hid)
    const result=classify(request)
    assert.equal(result.status,want,id+" "+hid)
    assert.doesNotMatch(response(result).body,/Try a proposed profile|Test device|@someone/)
    assert.throws(()=>candidatePatch(request))
  }
  const headset=body("054C:0FA8","if1 0001:0002 9/0/0").replace("Test device","Sony INZONE H9 II")
  assert.equal(classify(headset).status,"id-only")
  assert.equal(classify(body("3434:D032",sonix).replace("Test device","Keychron M3")).status,"layout-match")
  assert.equal(classify(body("3434:D032",sonix).replace("Test device","Keychron M30")).status,"model-review")
  const sameModel=body("3151:5054","if2 FFFF:0002 0/0/65").replace("Test device","VGN Neon75 Extreme Tri-mode Keyboard")
  assert.equal(classify(sameModel).status,"layout-match")
  assert.equal(classify(sameModel.replace("if2","Device type: mouse\nif2")).status,"model-review")
})
test("localized connection suffixes keep model, type and descriptor checks (issue #23)",()=>{
  const base=body("35BB:A226","if3 FF02:0002 64/64/0\nDevice type: headset")
    .replace(keyboard,"HID release: 0100\nif3 000C:0001 3/0/0")
  const radio=base.replace("Test device","HECATE G3 Max无线版")
  const siblings=radio.replace("if3 FF02:0002 64/64/0",["02","03","04"].map(c=>"if3 FF02:0002 64/64/0 col"+c).join("\n"))
  assert.equal(parse(siblings).layouts.length,4)
  for(const report of [radio,siblings,radio.replace("无线版"," 無線版"),radio.replace("无线版"," Wireless")]) {
    const result=classify(report)
    assert.equal(result.status,"id-only")
    assert.equal(result.reportCheck,true)
    assert.match(response(result).body,/input and output report IDs/)
    assert.doesNotMatch(response(result).body,/Try a proposed profile|已支持|test stopped/)
    assert.throws(()=>candidatePatch(report))
  }
  for(const wrong of ["G3 Max有线版","G3 Max Pro无线版","G3无线版","G30 Max无线版","G3 Max+无线版"]) {
    assert.equal(classify(radio.replace("G3 Max无线版",wrong)).status,"model-review")
  }
  assert.equal(classify(radio.replace("headset","mouse")).status,"model-review")
  assert.equal(classify(radio.replace("64/64/0","17/17/0")).status,"layout-mismatch")
})

test("return-to-issue invitation only accompanies a request to test",()=>{
  for (const status of ["layout-match","standard","awaiting-hardware-test","pid-add","needs-capture"]) {
    const render=extra=>response({key:"1234:5678",drivers:[],status,...extra}).body
    assert.match(render(),/试完请回到本帖留言/)
    assert.match(render(),/come back to this issue even if everything worked/)
    assert.doesNotMatch(render({limited:true}),/试完请回到本帖留言|come back to this issue/)
    assert.doesNotMatch(render({limited:true,unavailable:true}),/试完请回到本帖留言|come back to this issue/)
  }
})

test("the native M220 rule takes precedence over EVision keyboard detection (issue #7)",()=>{
  const report=body("17EF:627F",[
    "HID release: 0110",
    "if1 0001:0080 2/0/0","if1 000C:0001 3/0/0","if1 FF1C:0092 64/64/0",
    "if1 FFEF:0000 64/64/0","if1 FFFE:0091 64/64/0","Device type: mouse"
  ].join("\n"),"USB HID").replace(keyboard,"if0 0001:0002 8/0/65")
    .replace("Test device","Lenovo Legion M220 Wireless RGB Gaming Mouse")
  const request=report+"\n### Where can you see the battery level? / 在哪里能看到电量？\nNo reading found / 暂未找到"
  const reply=response(classify(request))
  assert.deepEqual(reply.labels,["device-request","status:layout-match","device:17ef-627f"])
  assert.match(reply.body,/awaiting verification/)
  assert.doesNotMatch(reply.body,/try experimental detection|Try a proposed profile|@someone/i)
  assert.throws(()=>candidatePatch(request))
  assert.equal(classify(report.replace("Device type: mouse","Device type: keyboard")).status,"model-review")
  assert.equal(classify(report.replace("64/64/0","64/63/0")).status,"layout-mismatch")
  // Unbound mice sharing the keyboard collection still require review.
  const unknown=report.replace("17EF:627F","1234:5678")
  assert.equal(classify(unknown).status,"model-review")
  assert.match(response(classify(unknown)).body,/different device type/)
  for(const type of ["keyboard","other",""]) {
    const changed=unknown.replace("Device type: mouse",type ? "Device type: "+type : "")
    assert.equal(classify(changed).status,"auto-detect")
  }
  assert.equal(classify(unknown.replace("64/64/0","64/63/0")).status,"needs-capture")
})
test("an explicit receiver name exclusion blocks both matched and proposed endpoints",()=>{
  for(const id of ["342D:E479","342D:BEEF"]) {
    for(const product of ["F99 MAX Dongle","f99 max dongle","  F99 MAX Dongle   "]) {
      const request=body(id,sonix+"\nHID product: "+product)
      const result=classify(request)
      assert.equal(result.status,"model-review",id)
      assert.throws(()=>candidatePatch(request))
      const reply=response(result).body
      assert.doesNotMatch(reply,/F99|Try a proposed profile|test device/i)
      assert.match(reply,/excluded by the rule/)
    }
  }
  assert.equal(classify(body("342D:BEEF",sonix+"\nHID product: F99 MAX Dongle Pro")).status,"pid-add")
  assert.equal(classify(body("342D:BEEF",sonix+"\nHID product: A\nHID product: B")).status,"needs-review")
  assert.equal(parse(body("342D:BEEF","HID product: \n"+sonix)).product,"")
})
test("only unambiguous candidates produce applicable numeric patches",()=>{
  for(const [id,layout] of [["342D:BEEF",sonix],["41E4:BEEF",by]]) {
    const patch=candidatePatch(body(id,layout))
    assert.ok(!patch.includes("@someone"))
    assert.match(patch,/\+\+\+ b\/device-library\/rules\//)
    const row=JSON.parse(patch.trimEnd().split("\n").slice(3).map(line=>line.slice(1)).join("\n"))
    assert.equal(row.product??row.id,id)
    if(row.driver) {
      assert.equal(row.config.endpoints[0].interface,row.driver.interface)
      assert.equal(row.name,"SONiX · "+id)
      assert.ok(!patch.includes("EPOMAKER"))
    }
    assert.ok(row.templates?.Sonix?.request.length || row.config.flows[0].steps.length)
    execFileSync("git",["apply","--check","-"],{input:patch})
  }
  assert.throws(()=>candidatePatch(body("342D:E479",sonix)))
  assert.throws(()=>candidatePatch(body("1234:ABCD",by)))
})
test("edited requests update one bot comment, group same IDs, and preserve human labels and titles", async()=>{
  const issue={body:body("342D:BEEF",sonix),title:"Human title",labels:[{name:"device-request"},{name:"bug"},{name:"status:listed"}],state:"open"}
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
  assert.ok(!issue.labels.some(l=>l.name==="status:listed"))
  assert.match(comments[0].body,/#8/)
  assert.doesNotMatch(comments[0].body,/@someone|#7/)
  issue.body=body("1234:5678",keyboard)
  await triage(input)
  assert.equal(comments.length,1)
  assert.deepEqual(issue.labels.map(l=>l.name).sort(),["bug","device-request","device:1234-5678","status:needs-capture"])
  issue.body=body("A8A5:2255",keyboard)
  await triage(input)
  assert.equal(comments.length,1)
  assert.match(comments[0].body,/Possible shared ID/)
  issue.state="closed"
  issue.body=body("342D:BEEF",sonix)
  assert.equal(await triage(input),undefined)
  assert.match(comments[0].body,/Possible shared ID/)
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
