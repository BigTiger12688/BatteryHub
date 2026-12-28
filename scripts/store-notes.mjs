import {existsSync,readFileSync} from 'node:fs'
import {pathToFileURL} from 'node:url'

const scripts={ar:'Arabic',fa:'Arabic',he:'Hebrew',ru:'Cyrillic',uk:'Cyrillic',th:'Thai',ja:'Han Hiragana Katakana',zh:'Han',ko:'Hangul'}
export function validate(notes, languages) {
  if(!notes || Object.keys(notes).sort().join(',')!==[...languages].sort().join(',')) throw Error('Store translation set does not match published languages')
  for(const lang of languages) {
    const s=notes[lang]
    const required=(scripts[lang.split('-')[0]] || 'Latin').split(' ')
    if(typeof s!=='string' || s.trim().length<8 || s.length>1500 || /https?:|www\.|[<>{}\x00-\x09\x0b-\x1f]|::|^\s*#/im.test(s)
      || !required.some(name=>new RegExp('\\p{Script='+name+'}','u').test(s))) throw Error('Invalid Store notes for '+lang)
    if(lang!=='en-us' && !lang.startsWith('en-') && s===notes['en-us']) throw Error('Untranslated notes for '+lang)
  }
  return notes
}

const topics={
  game:/game mode|gaming overlay|游戏模式|游戏浮窗/i,
  island:/dynamic island|灵动岛/i,
  keys:/hotkey|shortcut key|keyboard shortcut|hold to view|快捷键/i,
  display:/multi[- ]?(monitor|display|screen)|dpi scaling|多屏|多显示器|显示缩放/i,
  battery:/charging|charge status|battery (level|reading|calibration)|充电状态|电量读数|电量校准|满电判断/i,
  connection:/reconnect|device (discovery|detection)|wake event|连接状态|重连|设备识别|设备唤醒/i,
  library:/device library|device support|设备库|新增设备支持/i,
  profiles:/custom device|personal rule|community profile|自定义设备|个人规则|社区配置/i,
  polling:/polling|power consumption|redundant requests|轮询|耗电|功耗/i,
  tray:/system tray|tray icon|taskbar|托盘|任务栏/i,
  alerts:/notification|alert sound|low.battery alert|低电提醒|提示音|桌面通知/i,
  history:/battery history|runtime estimat|charging and history|电量历史|续航预估|预估续航/i,
  design:/layout|themes?|appearance|界面布局|卡片设计|主题样式/i,
  desktop:/pc battery|laptop battery|电脑电池|本机电池/i,
  language:/translations?|localization|语言翻译|本地化|多语言/i,
  stability:/stability|performance|crash|freez|稳定性|崩溃|性能优化|卡顿/i
}

function render(body,tag,languages){
  // Never echo user-authored Markdown, links, HTML or download tables into Store fields.
  const changes=body.replace(/<!--[\s\S]*?-->|```[\s\S]*?```/g,'')
    .replace(/\[[^\]]*\]\([^)]+\)|https?:\/\/\S+/g,'').split(/\r?\n/)
    .filter(s=>!s.trim().startsWith('|') && !/unchanged|not changed|no changes|没有变化|未更改|保持不变/i.test(s)).join('\n')
  const found=Object.keys(topics).filter(k=>topics[k].test(changes))
  if(!found.length) throw Error('No recognized Store changes. Provide reviewed notes for '+tag)
  const [header,...lines]=readFileSync(new URL('./store-notes/topics.tsv',import.meta.url),'utf8').trim().split(/\r?\n/).map(s=>s.split('\t'))
  const notes={}
  for(const lang of languages){
    const row=lines.find(r=>r[0]===lang)
    if(!row || row.length!==header.length || row.some(s=>!s.trim())) throw Error('Missing Store vocabulary for '+lang)
    notes[lang]=[tag+' · '+row[1],...found.map(k=>'• '+row[header.indexOf(k)])].join('\n')
  }
  return validate(notes,languages)
}

async function releaseFor(tag){
  const headers=process.env.GH_TOKEN ? {Authorization:'Bearer '+process.env.GH_TOKEN} : {}
  const r=await fetch('https://api.github.com/repos/BigTiger12688/BatteryHub/releases/tags/'+tag,
    {headers,redirect:'error',signal:AbortSignal.timeout(30000)})
  if(!r.ok) throw Error('Release lookup failed (HTTP '+r.status+')')
  return r.json()
}

export async function prepare(tag,languages,lookup=releaseFor,preview=false) {
  if(!/^V[1-9]\d*\.\d+\.\d+$/.test(tag)|| !languages.length || languages.some(l=>!/^[-a-z0-9]+$/.test(l))) throw Error('Invalid release or locale')
  const file=new URL('./store-notes/'+tag+'.json',import.meta.url)
  if(!preview && existsSync(file)) return validate(JSON.parse(readFileSync(file,'utf8')),languages)
  const release=await lookup(tag)
  if(release.tag_name!==tag||release.draft||release.prerelease||!release.published_at||!release.body?.trim()) throw Error('Expected a published stable release with notes')
  return render(release.body,tag,languages)
}

if(process.argv[1] && import.meta.url===pathToFileURL(process.argv[1]).href) {
  if(process.argv[2]==='--preview') {
    const codes=Object.keys(JSON.parse(readFileSync(new URL('./store-notes/V1.3.0.json',import.meta.url))))
    const notes=await prepare('V1.3.0',codes,releaseFor,true)
    console.log('Validated '+Object.keys(notes).length+' localized summaries of a published release without contacting Partner Center.')
    console.log(notes['en-us'])
  } else process.stdout.write(JSON.stringify(await prepare(process.argv[2],process.argv.slice(3))))
}
