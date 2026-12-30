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
import { DisplaySleep } from "./Energy"
import { prepare, t } from "./i18n"
import { palettes } from "./palettes"
import { useAppTheme } from "./useAppTheme"
import "./styles.css"
const root=createRoot(document.getElementById("root"))
function Panel({theme}) {
  useAppTheme({dark:theme.dark,theme_dark:theme.id,theme_light:theme.id})
  return <div className="shell" style={{display:"block",width:310}} dir={document.documentElement.dir}>
    <DisplaySleep stats={{quietQueries:120,inputMatches:3,pausedCycles:22,deferred:2,firstLiveMs:600,lastReason:"displayOff"}}/>
  </div>
}
window.check=async rows=>{
  const codes=["zh-CN",...rows[0].map((key,i)=>i?key.split("=")[0]:"en")]
  for(const [i,code] of codes.entries()){
    const dict=new Map(rows.slice(1).map(row=>[row[0],row[i-1]]))
    window.__TAURI_INTERNALS__={invoke:async (cmd,{labels})=>{
      if(cmd==="phrases")return labels.map(([,en])=>i===1?en:dict.get(en)??en)
      throw Error(cmd)
    }}
    await prepare(code)
    for(const theme of palettes){
      flushSync(()=>root.render(<Panel theme={theme}/>))
      const node=document.querySelector("section")
      if(!node?.innerText.includes(t("屏幕休眠保护")) || !node.innerText.includes(t("屏幕已关闭")) || node.querySelectorAll("dd").length!==6 ||
        !node.innerText.includes(t("查询后系统记录了输入，无法确认来源。")) ||
        !node.innerText.includes(" ms") || node.scrollWidth>node.clientWidth+2) throw Error([code,theme.id,node?.innerText])
    }
  }
  return [codes.length,palettes.length]
}
`
const server=await createServer({root:fileURLToPath(new URL("../",import.meta.url)),logLevel:"error",
  server:{host:"127.0.0.1",port:0,hmr:false},
  plugins:[{name:"screen-view",enforce:"pre",load(id){if(id.endsWith("/src/main.tsx"))return entry}}]})
let browser
try{
  await server.listen()
  browser=await chromium.launch()
  const page=await browser.newPage({viewport:{width:480,height:640},deviceScaleFactor:1.5})
  await page.goto(server.resolvedUrls.local[0])
  await page.waitForFunction(()=>!!window.check,null,{timeout:10000})
  const [languages,themes]=await page.evaluate(rows=>window.check(rows),labels)
  assert.equal(languages,26)
  console.log("Display sleep diagnostics",languages,"languages",themes,"themes")
}finally{
  await browser?.close()
  await server.close()
}
