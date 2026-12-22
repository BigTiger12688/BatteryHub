const repo='https://github.com/BigTiger12688/BatteryHub'
const sum=p=>p.installer+p.portable
const count=p=>sum(p.github)+sum(p.r2)
const row=cells=>'| '+cells.join(' | ')+' |'
const channels=p=>[sum(p.github),sum(p.r2),p.github.installer+p.r2.installer,p.github.portable+p.r2.portable,count(p)]
const columns='GitHub | R2 | Installer / 安装包 | ZIP / 便携版 | Total / 合计'
const table=title=>['| '+title+' | '+columns+' |','| --- | ---: | ---: | ---: | ---: | ---: |']
const fmt=n=>n.toLocaleString('en-US')

function trend(stats, entries) {
  const data=entries.slice(-30)
  const max=Math.max(4,...data.map(([,p])=>count(p)))
  const step=Math.ceil(max/4)
  const plot=[]
  const text=(x,y,label,size=13,color='#b8c7db',anchor='start',weight=500)=>
    plot.push(`<text x="${x}" y="${y}" fill="${color}" font-size="${size}" font-weight="${weight}" text-anchor="${anchor}">${label}</text>`)
  const rect=(x,y,w,h,color,r=0)=>plot.push(`<rect x="${x}" y="${y}" width="${w}" height="${h}" rx="${r}" fill="${color}"/>`)
  const blue='#76b4ff',green='#50d8b0',white='#f7faff'
  rect(0,0,960,356,'#101b2b',16)
  text(32,38,'Daily downloads · 每日下载量',19,white,'start',650)
  text(32,65,data[0][0]+' — '+stats.through+'    UTC',14)
  rect(679,29,12,12,blue,3);text(699,40,'GitHub',15,white)
  rect(784,29,12,12,green,3);text(804,40,'Cloudflare R2',15,white)
  for(let i=0;i<=4;i++) {
    const y=285-i*44
    rect(64,y,864,1,'#33445b')
    text(54,y+4,fmt(i*step),12,'#aabed6','end')
  }
  const stride=864/data.length, w=Math.min(65,stride*.61)
  data.forEach(([d,p],i)=>{
    const x=64+(i+.5)*stride, a=sum(p.github),b=sum(p.r2)
    const height=count(p)*44/step, h=a*44/step
    rect(x-w/2,285-h,w,h,blue)
    rect(x-w/2,285-height,w,height-h,green)
    text(x,276-height,fmt(a+b)+(!p.observed || i===0 && sum(stats.baseline)?'*':''),data.length>18?11:14,white,'middle',600)
    if(i===data.length-1 || (data.length-1-i)%Math.ceil(data.length/12)===0)
      text(x,308,d.slice(5),13,'#bacbe3','middle')
  })
  text(32,338,'* Partial data / 部分数据      Today is ongoing / 今日尚未结束',12)
  text(926,338,'BatteryHub',13,white,'end',700)
  return '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 960 356" width="960" height="356" font-family="Segoe UI,Arial,Microsoft YaHei,sans-serif" role="img"><title>BatteryHub · Daily downloads / 每日下载趋势</title>\n'+plot.join('\n')+'\n</svg>\n'
}

export function render(stats) {
  const entries=Object.entries(stats.days).sort(([a],[b])=>a.localeCompare(b))
  const versions=Object.entries(stats.versions).sort(([a],[b])=>b.localeCompare(a,'en',{numeric:true}))
  const byDate=entries.map(([d,p],i)=>{
    const partial=!p.observed || i===0 && sum(stats.baseline)>0
    const values=channels(p)
    if(!p.observed) values[0]='—'
    return row([d+(partial?' *':''),...values])
  }).reverse()
  const csv=['date_utc,version,github_installer,github_zip,r2_installer,r2_zip,observed_total,coverage']
  for(const [d,p] of entries) {
    for(const [tag,v] of versions) {
      if(v.published>d) continue
      const {installer,portable}=v.assets
      const gh=a=>p.observed ? a?.byDate[d]??0 : ''
      const a=gh(installer), b=gh(portable)
      const r=stats.cloud[d]?.[tag] || {installer:0,portable:0}
      const partial=!p.observed || d===entries[0][0] && (installer?.baseline || portable?.baseline)
      csv.push([d,tag,a,b,r.installer,r.portable,Number(a)+Number(b)+sum(r),partial?'partial':d===stats.through?'ongoing':'observed'].join(','))
    }
  }
  const markdown=[
    '# BatteryHub · Downloads / 下载统计','',
    '**'+fmt(stats.total)+' downloads / 次下载**　 · 　'+versions.length+' releases / 个正式版　 · 　'+stats.through+' UTC','',
    '![Daily downloads by channel / 分渠道每日下载趋势](trend.svg)','',
    '## Releases / 各版本下载量','',
    ...table('Version / 版本'),
    ...versions.map(([tag,v])=>row(['['+tag+']('+repo+'/releases/tag/'+tag+')',...channels(v)])),
    row(['**Total / 合计**',...channels(stats).map(n=>'**'+n+'**')]),'',
    '## Daily activity / 每日下载量','',
    '[Daily CSV / 每日分版本明细](daily.csv) · [JSON](counts.json) · [Refresh history / 更新记录]('+repo+'/actions/workflows/download-stats.yml)','',
    ...table('Date / 日期 · UTC'),...byDate.slice(0,30),'',
    ...(entries.length>30?['<details><summary>Earlier days / 更早日期</summary>','',...table('UTC'),...byDate.slice(30),'','</details>','']:[]),
    'GitHub reports cumulative asset counts. Daily changes use the UTC date observed. * indicates partial coverage. The current day is still in progress.','',
    'GitHub 按 UTC 采集日记录附件累计值的变化，跨日时可能有偏差。星号表示部分数据，今日仍在更新。','',
    ...(sum(stats.baseline)?['**'+fmt(sum(stats.baseline))+' earlier GitHub downloads / 早期 GitHub 下载** · Included in release totals only. 首次统计前无法确定日期的下载只计入版本合计。','']:[]),
    '## Exclusions / 已排除的自动验证','',
    ...table('Source / 来源'),row(['[Workflow checks / 验证记录](checks.json)',...channels(stats.excluded)]),'',
    'Only stable Windows installers and portable ZIPs count. Verified publishing, mirror and Store checks are deducted by file. Cloudflare R2 uses GET 200 responses since 2026-12-22 UTC. Sampling, retries and range requests can affect totals.','',
    '仅统计正式版安装包和便携版。按工作流记录扣除发布同步、镜像回读和商店部署验证。R2 从 2026-12-22 UTC 起统计 GET 200，采样、重试及分段下载可能造成偏差。手动下载和自动更新可能计入，次数不等于独立用户数。',''
  ].join('\n')
  return {markdown,chart:trend(stats,entries),csv:csv.join('\n')+'\n'}
}
