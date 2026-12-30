import assert from "node:assert/strict"
import { readFileSync } from "node:fs"
import { fileURLToPath } from "node:url"
import { createRequire } from "node:module"
import { createServer } from "vite"

const { chromium } = createRequire(import.meta.url)(process.env.PLAYWRIGHT_MODULE || "playwright")
const labels = readFileSync(new URL("../../src/lang/labels.tsv",import.meta.url),"utf8")
  .trim().split(/\r?\n/).map(row=>row.split("\t"))
const entry = `
import { createRoot } from "react-dom/client"
import { flushSync } from "react-dom"
import { DeviceLibrary } from "./Library"
import { prepare, t } from "./i18n"
import { palettes } from "./palettes"
import { useAppTheme } from "./useAppTheme"
import "./styles.css"
const root=createRoot(document.getElementById("root"))
function Panel({theme}) {
  useAppTheme({dark:theme.dark,theme_dark:theme.id,theme_light:theme.id})
  return <div className="shell" data-page="library" style={{display:'block',width:'100%'}}>
    <DeviceLibrary demo={false} request={()=>{}}/>
  </div>
}
window.check=async rows=>{
  const codes=["zh-CN",...rows[0].map((key,i)=>i?key.split("=")[0]:"en")]
  const calls=[]
  const row={id:"F91D:0001",product:"F91D:0001",name:"Receiver",engine:"HID",ruleRevision:3,hasPrevious:true}
  for(const [i,code] of codes.entries()){
    const dict=new Map(rows.slice(1).map(row=>[row[0],row[i-1]]))
    window.__TAURI_INTERNALS__={invoke:async (cmd,{labels,action})=>{
      if(cmd==="phrases")return labels.map(([,en])=>i===1?en:dict.get(en)??en)
      if(cmd==="profiles"){
        calls.push(action)
        if(action==="libraryCompatibility")return {version:11,issues:[{id:row.id,revision:4,kept:3,missing:["future.transport@2"]}]}
        if(action==="ruleIndex")return [row]
        if(action==="list")return []
      }
      throw Error(cmd+" "+action)
    }}
    await prepare(code)
    for(const theme of palettes){
      flushSync(()=>root.render(<Panel theme={theme}/>))
      if(!document.querySelector("li.library-row"))await new Promise(resolve=>setTimeout(resolve,30))
      const details=document.querySelector("details")
      if(!details)throw Error("missing compatibility details")
      details.open=true
      const node=document.querySelector("li.library-row")
      const items=[node,details,...document.querySelectorAll(".library-buttons button")]
      if(!node?.innerText.includes("R3")||!node.innerText.includes(t("比较并恢复上一版"))||
          !details.innerText.includes(t("沿用兼容版本"))||!details.innerText.includes("future.transport@2")||
          items.some(n=>n.scrollWidth>n.clientWidth+2)){
        throw Error([code,theme.id,node?.innerText,...items.map(n=>n.className+" "+n.scrollWidth+"/"+n.clientWidth)].join(" "))
      }
    }
  }
  if(calls.some(c=>!["list","ruleIndex","libraryCompatibility"].includes(c)))throw Error("unexpected write")
  return [codes.length,palettes.length]
}
`
const server=await createServer({root:fileURLToPath(new URL("../",import.meta.url)),logLevel:"error",
  server:{host:"127.0.0.1",port:0,hmr:false},
  plugins:[{name:"library-view",enforce:"pre",load(id){if(id.endsWith("/src/main.tsx"))return entry}}]})
let browser
try{
  await server.listen()
  browser=await chromium.launch()
  const page=await browser.newPage({viewport:{width:480,height:640},deviceScaleFactor:1.5})
  await page.goto(server.resolvedUrls.local[0])
  await page.waitForFunction(()=>!!window.check,null,{timeout:10000})
  const [languages,themes]=await page.evaluate(rows=>window.check(rows),labels)
  assert.equal(languages,26)
  console.log("Rule revision and fallback display",languages,"languages",themes,"themes")
}finally{
  await browser?.close()
  await server.close()
}
