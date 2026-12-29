import {createHash} from "node:crypto"
import {selectTemplate,checkTrial} from "./device-templates.mjs"
import {trialStore} from "./device-trial-git.mjs"

const digest=value=>createHash("sha256").update(JSON.stringify(value)).digest("hex")
const marker="<!-- batteryhub-request-v1 -->"
const statePattern=/^<!-- trial-v1 ([a-f0-9]{64}) ([a-f0-9]{64}) ([a-f0-9]{40}) ([01]) -->$/m
const messages={
  builtin:["当前设备库已收录这一接口。请停用旧试读配置，使用包含该规则的版本核对电量和充电状态。","The current library includes this interface. Disable the old trial profile and compare readings and charging state on a build containing the rule."],
  wait:["请对照同一时刻的独立读数，至少测两个不同电量，并分别验证配置中列出的状态。","Compare two different battery levels against an independent source and test each mapped state."],
  retry:["上次读取超时，仅将等待时间增加到 1 秒。请重新导入下方配置，仍超时请停止试读。","The read timed out. Only the timeout changed to one second. Import the revised profile below. Stop if it still times out."],
  mismatch:["读数与对照不符。请暂停使用，核对接收器、连接方式和厂商读数，等待维护者复核。","Readings disagree. Stop testing and check the receiver, connection and vendor reading with a maintainer."],
  timeout:["读取超时。请唤醒设备，退出占用接收器的软件，只连接一个目标设备，等待复核。","Read timed out. Wake the device, close conflicting tools and check that only one receiver is connected."],
  failed:["未读取到有效数据。请检查设备是否已唤醒、接口是否被占用，暂勿启用监测。","Read failed. Check that the device is awake and the interface is available. Leave monitoring off."],
  ambiguous:["请只保留一个目标接收器，核对硬件版本和接口后再试。","Connect only one target receiver and recheck its revision and interfaces."],
  levels:["还需要两个不同的有效电量。请在电量变化后补测，保留同一时刻的对照读数。","Two different valid levels are required. Test again after the battery level changes and include a simultaneous reference."],
  unknown:["请补充独立对照读数。无法确认时保留待核实，不要勾选一致。","Please add an independent reference. Leave unconfirmed readings unverified."],
  review:["需要维护者复核。请暂停试读，勿启用此配置。","Maintainer review required. Stop testing and leave this profile disabled."],
  draft:["反馈已通过格式、读数和状态覆盖检查，已提交草稿 PR，等待人工审核。尚未正式收录。","Report and coverage checks passed. A draft PR is waiting for review. This device has not been released."],
  approve:["有一个相似的 SONiX 键盘协议。请等待维护者核对接收器和只读查询。","A similar SONiX keyboard protocol was found. A maintainer must review the receiver and read-only query first."],
  consent:["暂不请求试读。愿意协助且有独立读数时，可编辑申请中的测试意愿和读数来源。","No trial requested. If you can test against an independent reading, update the testing and reference choices in the form."]
}

function reports(comments,after,issue,data,fingerprint) {
  const found=[]
  for(const c of comments) {
    if (c.id<=after || c.user?.type!=="User" || !Number.isSafeInteger(c.user.id)) continue
    const blocks=[...c.body.matchAll(/^```json[ \t]*\r?\n([\s\S]+?)\r?\n```[ \t]*\r?$/gim)]
    if(blocks.length!==1) continue
    let r
    try {r=JSON.parse(blocks[0][1])} catch {continue}
    if (r?.trial!==1 || r.issue!==issue.number || r.device!==data.key || r.fingerprint!==fingerprint ||
        typeof r.version!=="string" || !r.version.trim() || r.version.length>64 ||
        !Array.isArray(r.samples) || !r.samples.length || r.samples.length>32 ||
        !r.samples.every(s=>s?.verdict==="failed" ? typeof s.failure==="string" && !!s.failure :
          ["match","mismatch","unknown"].includes(s?.verdict) && s.release===data.release &&
          Array.isArray(s.cells) && s.cells.length>0 && s.cells.length<=8 &&
          s.cells.every(cell=>typeof cell?.online==="boolean" && typeof cell.charging==="boolean"))) continue
    found.push({user:c.user.id,id:c.id,r})
  }
  return found
}

// No mixing owners, software versions, revisions or fingerprints. Conflicting
// reports block automatic promotion. Only a validated rule can reach the Git API.
export function assess(rows) {
  const all=rows.flatMap(x=>x.r.samples)
  if (all.some(s=>s.verdict==="mismatch")) return "mismatch"
  const failed=all.filter(s=>s.verdict==="failed")
  if (failed.length) {
    if (failed.every(s=>s.failure==="timeout")) return "timeout"
    return failed.some(s=>["ambiguous","not-found"].includes(s.failure)) ? "ambiguous" : "failed"
  }
  if (all.some(s=>s.verdict!=="match")) return "unknown"
  if (all.length<2) return "levels"
  if (all.length>32 || rows.some(x=>x.user!==rows[0].user || x.r.version!==rows[0].r.version)) return "review"
  // No seed template can verify an all-zero reading independently.
  if (all.some(s=>s.cells.some(c=>c.value==="0%"))) return "review"
  return {...rows[0].r,samples:all}
}

const states={charging:["充电","charging"],normal:["正常未充电","normal"],offline:["离线","offline"],
  sleeping:["休眠","sleeping"],full:["充满","full"]}
function guidance(reason) {
  if (/needs two distinct levels/.test(reason)) return "levels"
  const state=reason.match(/needs an observation for (\w+)/)?.[1]
  if(Object.hasOwn(states,state)) return state
  return /contradicts/.test(reason) ? "mismatch" : "review"
}

function render({data,status,step,trial,binding,url,retry,pr,received,zh}) {
  const tr=(a,b)=>zh?a:b
  const text=messages[step] ? tr(...messages[step]) :
    tr("还需补测状态「"+states[step][0]+"」，请同时记录对照读数。","Please also test the "+states[step][1]+" state with a reference reading.")
  const labels=["device-request","status:"+status,data.key && "device:"+data.key.replace(":","-").toLowerCase()]
  if(received) labels.push("feedback-received")
  if(trial) labels.push("trial:managed")
  const body=[marker,"### BatteryHub · "+tr("设备试读","Device trial")+" "+data.key,text,pr && "PR #"+pr]
  if(trial) {
    const sha=url.split("/").at(-3)
    body.push("<!-- trial-v1 "+binding+" "+trial.fingerprint+" "+sha+" "+Number(retry)+" -->")
    if(["awaiting-hardware-test","needs-more-tests"].includes(status)){
      const profile=JSON.parse(trial.json)
      body.push("**"+profile.name+"** · HID "+data.release.toString(16).padStart(4,"0").toUpperCase()+" · "+profile.source.connection,
        tr("仅通过离线模拟，尚待实机核实。只连接一台目标设备，核对型号、硬件版本和完整指纹。请关闭实验性探测，勿启用后台监测。",
           "Simulation only. Connect one target, verify the model, revision and full fingerprint. Leave experimental detection and monitoring off."),
        "["+tr("下载试用配置","Download profile")+" · "+trial.filename+"]("+url+")",
        "SHA256 "+tick+trial.fingerprint+tick,
        tr("打开「申请设备支持 → 试用候选配置」，验证并导入。导入不会发送命令。确认厂商查询后点「读取一次」，核对参考值。0% 或不变的旧读数不能证明成功。",
           "Use Request device support → Try a proposed profile → Validate and import. Import sends no commands. Review the query before Read once. A zero or stale reading is inconclusive."),
        tr("**试完请回到本帖留言，无论是否成功。** 在「测试反馈」点「复制并打开申请」，检查后原样粘贴 JSON 代码块回复。如果没能生成反馈，简单说说停在哪一步即可。请勿公开序列号、日志或抓包。",
           "**After testing, please come back to this issue, whether it worked or not.** In Test report, select Copy and open issue, review and paste the JSON block here. If no report was generated, tell us where the test stopped. Keep serial numbers, logs and captures private."),
        "<details><summary>"+tr("直接复制 JSON","Copy JSON")+"</summary>\n\n"+tick.repeat(3)+"json\n"+trial.json+"\n"+tick.repeat(3)+"\n\n</details>")
    }
  }
  if (step==="builtin") body.push(tr(
    "**试完请回到本帖留言，无论是否成功。** 请写下软件版本、读数和对照结果，或描述遇到的问题。",
    "**After testing, please come back to this issue, whether it worked or not.** Share the version and both readings or describe what happened."
  ))
  body.push("["+tr("试读指南","Testing guide")+"](https://github.com/BigTiger12688/BatteryHub/blob/main/.github/DEVICE_REQUESTS.md)")
  return {labels:labels.filter(Boolean),body:body.filter(Boolean).join("\n\n")}
}
const tick=String.fromCharCode(96)

export async function automate({github,context,issue,data,result,old,comments,offered,fresh,approved,store,templates}) {
  const previous=old?.body.match(statePattern)
  const managed=issue.labels.some(l=>l.name==="trial:managed")
  const template=selectTemplate(data,result,templates)
  const binding=digest([issue.number,data.key,data.release,data.layouts,data.type,data.model,data.product,data.connection])
  const zh=/[\u3400-\u9fff]/.test([data.model,data.connection,issue.body.split(/^### Readings and symptoms.*$/mi)[1]?.split(/^### /m)[0]].join(" "))
  const reply=(status,step,extra={})=>render({status,step,zh,data,binding,...extra})
  // A native rule supersedes a managed profile only on the original, unchanged form.
  if (managed && previous?.[1]===binding && result.status==="layout-match") return reply("layout-match","builtin")
  if (managed && (!previous || previous[1]!==binding || !template)) return reply("needs-review","review")
  if (!template) return
  if (!managed && offered && !template.automatic) return
  if (!offered && (!result.willing || !result.reference)) {
    if (managed) return reply("needs-review","review")
    return reply(result.limited?"awaiting-tester":"needs-reference","consent")
  }
  if (!template.automatic && !approved && !managed && !offered) return reply("needs-review","approve")
  let retry=previous?.[4]==="1"
  const number=issue.number
  let trial
  try { trial=checkTrial(template,number,retry) }
  catch {
    console.warn("Trial validation failed. Withholding profile for maintainer review.")
    return reply("needs-review","review")
  }
  if (previous && trial.fingerprint!==previous[2]) return reply("needs-review","review")
  if (offered && !offered.body.includes(trial.filename) && !retry) return
  const after=managed ? Math.max(old.id,offered?.id??0) : offered?.id
  const rows=after ? reports(comments,after,issue,data,trial.fingerprint) : []
  if (offered && !managed && !rows.length) return
  let step=retry?"retry":"wait",pr
  const git=store??trialStore(github,context.repo,context.sha)
  if (rows.length) {
    const assessment=assess(rows)
    if(typeof assessment==="string") step=assessment
    else {
      try {
        trial=checkTrial(template,number,retry,assessment)
        step=trial.rule?"draft":guidance(trial.reason||"")
      } catch {
        console.warn("Unable to stage evidence. Withholding the proposal.")
        step="review"
      }
    }
    if(step==="timeout" && !retry && template.retryTimeoutMs===1000 && template.profile.source.query.timeoutMs===500 &&
        rows.every(x=>x.user===issue.user.id && x.r.samples.every(s=>s.verdict==="failed"))) {
      retry=true
      trial=checkTrial(template,number,true)
      step="retry"
    }
  }
  if (!(await fresh()) || !(await git.current())) throw Error("Stale trial input. Recheck on main.")
  const url=await git.publish(number,trial,previous?.[3])
  if(step==="draft") {
    if (!(await fresh())) throw Error("Feedback changed before draft creation")
    pr=await git.draft(number,trial,digest(rows))
    if (!pr) step="review"
  }
  const status=pr?"awaiting-merge":step==="review"?"needs-review":
    ["wait","retry"].includes(step)?"awaiting-hardware-test":
    ["levels","unknown"].includes(step)||Object.hasOwn(states,step)?"needs-more-tests":"trial-failed"
  const proposal=reply(status,step,{trial,url,retry,pr,received:rows.length>0 && step!=="retry"})
  // Keep user reports, PR evidence and draft library data out of Discussions.
  const {filename,json,fingerprint}=trial
  proposal.share={number,key:data.key,release:data.release,trial:{filename,json,fingerprint},url,status,retry}
  return proposal
}
