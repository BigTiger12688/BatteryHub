// Only the Git data API writes files. The runner never checks out a data branch
// or uses reports, issue titles or model strings as path/commit components.
const missing = async call => {
  try { return (await call()).data } catch (e) { if(e.status!==404) throw e }
}

export function trialStore(github,{owner,repo},base) {
  const {git,repos,pulls}=github.rest
  const repoArgs={owner,repo}
  const head=async branch=>(await missing(()=>git.getRef({...repoArgs,ref:"heads/"+branch})))?.object.sha
  const blob=async (sha,path)=>{
    const file=await missing(()=>repos.getContent({...repoArgs,ref:sha,path}))
    if (!file) return
    if (file.encoding!=="base64" || file.type!=="file") throw Error("Invalid trial file")
    return Buffer.from(file.content,"base64").toString("utf8")
  }
  async function commit(branch,parent,files,message,create) {
    const base_tree=parent && (await git.getCommit({...repoArgs,commit_sha:parent})).data.tree.sha
    const tree=Object.entries(files).map(([path,content])=>({path,content,mode:"100644",type:"blob"}))
    const created=await git.createTree({...repoArgs,base_tree,tree})
    const {data:{sha}}=await git.createCommit({...repoArgs,message,tree:created.data.sha,parents:parent?[parent]:[]})
    if (create) await git.createRef({...repoArgs,ref:"refs/heads/"+branch,sha})
    else await git.updateRef({...repoArgs,ref:"heads/"+branch,sha,force:false})
    return sha
  }
  const findDraft=async branch=>(await pulls.list({...repoArgs,head:owner+":"+branch,base:"main",state:"all",per_page:1})).data[0]
  return {
    async flagStale(number) {
      const pr=await findDraft("device-review/issue-"+number)
      if (pr?.state!=="open" || pr.user.login!=="github-actions[bot]" ||
          !pr.body?.startsWith("<!-- batteryhub-evidence ") || pr.labels.some(l=>l.name==="status:needs-review")) return
      await github.rest.issues.addLabels({...repoArgs,issue_number:pr.number,labels:["status:needs-review"]})
    },
    async current() { return await head("main")===base },
    async publish(number,trial,previous) {
      const path=number+"/"+trial.filename
      const branch="device-trials"
      const file=trial.json+"\n"
      const url=sha=>"https://raw.githubusercontent.com/"+owner+"/"+repo+"/"+sha+"/"+path
      if (previous && await blob(previous,path)===file) return url(previous)
      // Another request may append to the branch between the read and the fast-forward.
      for(let i=0;i<4;i++){
        const parent=await head(branch)
        const existing=parent && await blob(parent,path)
        if (existing===file) return url(parent)
        if (existing!==undefined) throw Error("Conflicting trial file")
        try {
          return url(await commit(branch,parent,{[path]:file},"Prepare device trial for #"+number,!parent))
        } catch(e) { if(![409,422].includes(e.status) || i===3) throw e }
      }
    },
    async draft(number,trial,evidence) {
      const {rule,metadata,fingerprint}=trial
      if(!/^issue-\d+-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}$/.test(rule.id) ||
          rule.review.issue!==number || rule.review.fingerprint!==fingerprint)
        throw Error("Invalid staged rule")
      const branch="device-review/issue-"+number
      const tag="<!-- batteryhub-evidence "+evidence+" -->"
      const prior=await findDraft(branch)
      if (prior) {
        if(prior.user.login!=="github-actions[bot]" || !prior.body?.startsWith(tag) || prior.state!=="open")
          return null
        return prior.number
      }
      const files={"device-library/metadata.json":JSON.stringify(metadata,null,2),
        ["device-library/rules/"+rule.id+".json"]:JSON.stringify(rule,null,2)}
      const existing=await head(branch)
      if (existing) {
        // Resume only our own exact two-file commit after an interrupted create.
        const {data:info}=await git.getCommit({...repoArgs,commit_sha:existing})
        if (info.parents.length!==1 || info.parents[0].sha!==base) return null
        const {data:tree}=await git.createTree({...repoArgs,
          base_tree:(await git.getCommit({...repoArgs,commit_sha:base})).data.tree.sha,
          tree:Object.entries(files).map(([path,content])=>({path,content,mode:"100644",type:"blob"}))})
        if (tree.sha!==info.tree.sha) return null
      } else {
        await commit(branch,base,files,"Stage reviewed template for device request #"+number,true)
      }
      const title="Review device trial #"+number+" · "+rule.id
      const body=[tag,"Refs #"+number,"Draft for human review. The bot checked the report format and replayed synthetic frames. Physical results are user-reported.",
        "**Profile** `"+fingerprint+"` · **HID release** `"+rule.release.toString(16).padStart(4,"0")+"` · **Samples** "+rule.review.samples,
        "- [ ] Verify the exact receiver, command purpose and hardware revision.",
        "- [ ] Compare the original report, two distinct readings, status changes and reconnects.",
        "- [ ] Check conflicting rules, library version, release notes and CI before merging.",
        "No release or signing was performed."].join("\n\n")
      const pr=await pulls.create({...repoArgs,head:branch,base:"main",title,body,draft:true})
      return pr.data.number
    }
  }
}
