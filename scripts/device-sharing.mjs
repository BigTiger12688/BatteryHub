// Share the immutable file that already passed the Windows import and replay
// checks. No user-authored text or attachment is used to construct the post.
const home="BigTiger12688/BatteryHub"
const root="https://github.com/"+home
const categoryQuery=`query TrialCategory($owner:String!,$repo:String!) {
  repository(owner:$owner,name:$repo){ id discussionCategory(slug:"show-and-tell"){ id } }
}`
const discussionsQuery=`query FindTrial($owner:String!,$repo:String!,$category:ID!,$after:String) {
  repository(owner:$owner, name:$repo) {
    discussions(first:30, categoryId:$category, after:$after, orderBy:{field:CREATED_AT, direction:DESC}) {
      pageInfo { hasNextPage endCursor }
      nodes { id url author { __typename login } title body closed locked }
    }
  }
}`
const create=`mutation ShareTrial($input:CreateDiscussionInput!) {
  createDiscussion(input:$input){ discussion { url } }
}`
const update=`mutation ReviseTrial($input:UpdateDiscussionInput!) {
  updateDiscussion(input:$input){ discussion { url } }
}`

// GitHub's GraphQL API spells the Actions bot's login without "[bot]".
const byActions=author=>author?.__typename==="Bot" && author.login==="github-actions"
const byOwner=author=>author?.__typename==="User" && author.login==="BigTiger12688"
const code=x=>String.fromCharCode(96)+x+String.fromCharCode(96)
const hex=n=>n.toString(16).toUpperCase().padStart(4,"0")
const issueTag=number=>"<!-- batteryhub-share-v1 "+number+" "

function postFor({number,key,release,trial,url,status,retry}) {
  const {fingerprint,filename,json}=trial
  const {name,source}=JSON.parse(json)
  const sha=url.split("/").at(-3)
  const path=sha+"/"+number+"/"+filename
  if (!Number.isSafeInteger(number) || number<=0 || !Number.isInteger(release) || release<=0 || release>=65535 ||
      !/^[a-f0-9]{64}$/.test(fingerprint) || filename!=="BatteryHub-"+number+"-"+fingerprint.slice(0,16)+".json" ||
      !/^[a-f0-9]{40}$/.test(sha) || url!=="https://raw.githubusercontent.com/"+home+"/"+path ||
      !/^[A-F0-9]{4}:[A-F0-9]{4}$/.test(key) || key!==source.vid+":"+source.pid ||
      !/^[A-F0-9]{4}$/.test(source.usagePage) || !/^[A-F0-9]{4}$/.test(source.usage) ||
      !/^[\p{L}\p{N} .()+:-]{1,100}$/u.test(name)) throw Error("Invalid trial attachment")
  const mode=new Map([["2.4g","2.4 GHz"],["usb","USB HID"]]).get(source.connection)
  if (!mode) throw Error("Unsupported trial connection")
  const model=name.replace(/ \(Issue \d+ trial\)$/,"").replace(/ 2\.4 GHz$/i,"")
  const label=issueTag(number)+fingerprint+" -->"
  const issue=root+"/issues/"+number
  const review=status==="awaiting-merge"
  const active=status==="awaiting-hardware-test" || status==="needs-more-tests"
  const title="[Profile] "+(active?"[待实测] ":review?"[待审核] ":"[暂停试读] ")+model+" · "+mode+" · "+key
  const body=[label,
    "**"+model+"** · "+mode+" · "+code(key)+" · HID "+code(hex(release))+" · "+code(source.usagePage+":"+source.usage),
    active?"**候选配置，尚未完成实机验证。** 仅供同型号、同接口和相同硬件版本的设备试读。\n\n**Hardware verification pending.** Match the model, interface and revision before testing.":
      review?"**已收到反馈，等待人工审核。** 请查看原申请的进展。\n\n**Feedback received, awaiting review.** See the issue for updates.":
        "**已暂停试读。** 请勿继续使用这份配置。\n\n**Testing paused.** Please stop using this profile.",
    retry && "本次仅调整了查询超时，请以新指纹为准。 / The timeout changed. Check the new fingerprint.",
    active && "[下载配置 / Download JSON · "+filename+"]("+root+"/raw/"+path+") · [查看文件 / View file]("+root+"/blob/"+path+")",
    "配置指纹 / Profile fingerprint "+code(fingerprint),
    active && "在「申请设备支持 → 试用候选配置」填 "+code(number)+"，导入文件并核对指纹。核对查询后只试读一次，先不要启用后台监测。",
    active && "In **Request device support → Try a proposed profile**, enter "+code(number)+", import the file and verify the fingerprint. Review the query and read once. Leave monitoring off.",
    active && "无论能否读到电量，请[回到原申请反馈]("+issue+")，附上对照读数或失败步骤。请勿公开序列号、抓包或日志。",
    active ? "Whether it worked or not, [reply to the original issue]("+issue+") with both readings or where the test stopped. Keep serial numbers, captures and logs private.":
      "[原申请 / Original issue]("+issue+")"
  ].filter(Boolean).join("\n\n")
  return {title,body,label}
}

export async function shareTrial(github,{owner,repo},proposal) {
  if (owner+"/"+repo!==home) return
  const {number}=proposal
  const {title,body,label}=postFor(proposal)
  const {repository}=await github.graphql(categoryQuery,{owner,repo})
  const category=repository?.discussionCategory?.id
  if (!category) throw Error("Missing profile sharing category")
  let after=null
  // The review job is serialized per issue. Check the entire category on
  // retries, including retries after a successful mutation lost its response.
  do {
    const page=(await github.graphql(discussionsQuery,{owner,repo,category,after})).repository.discussions
    for (const row of page.nodes) {
      if (!row || !row.body?.startsWith(issueTag(number))) continue
      // Manual attachments remain under the maintainer's control.
      if (byOwner(row.author) && row.body.startsWith(label)) return row.url
      if (!byActions(row.author)) continue
      if (row.closed || row.locked || (row.title===title && row.body===body)) return row.url
      const result=await github.graphql(update,{input:{discussionId:row.id,title,body}})
      return result.updateDiscussion.discussion.url
    }
    if (!page.pageInfo.hasNextPage) break
    if (!page.pageInfo.endCursor || page.pageInfo.endCursor===after) throw Error("Incomplete profile search")
    after=page.pageInfo.endCursor
  } while (after)
  // A negative report on a legacy trial must not create a new invitation.
  if (proposal.status!=="awaiting-hardware-test" && proposal.status!=="needs-more-tests") return
  const result=await github.graphql(create,{input:{repositoryId:repository.id,categoryId:category,title,body}})
  return result.createDiscussion.discussion.url
}
