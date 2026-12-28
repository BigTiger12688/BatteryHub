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
import { BluetoothInfo } from "./ReceptionInfo"
import { prepare, t } from "./i18n"
import { palettes } from "./palettes"
import { useAppTheme } from "./useAppTheme"
import "./styles.css"
const root=createRoot(document.getElementById("root"))
function Panel({theme, conflict}) {
  useAppTheme({dark:theme.dark,theme_dark:theme.id,theme_light:theme.id})
  return <div style={{width:288}}><BluetoothInfo d={{live:!conflict,bluetoothSources:{
    classic:true,ble:conflict,conflict,sources:[
      {transport:"BLE",level:100,online:false,selected:false},
      {transport:"Classic",hfp:true,level:90,online:false,selected:!conflict}
    ]}}}/></div>
}
window.check=async rows=>{
  const codes=["zh-CN",...rows[0].map((key,i)=>i?key.split("=")[0]:"en")]
  for(const [i,code] of codes.entries()){
    const dict=new Map(rows.slice(1).map(row=>[row[0],row[i-1]]))
    window.__TAURI_INTERNALS__={invoke:async (cmd,{labels})=>labels.map(([,en])=>i===1?en:dict.get(en)??en)}
    await prepare(code)
    for(const theme of palettes){
      for(const conflict of [false,true]){
        flushSync(()=>root.render(<Panel theme={theme} conflict={conflict}/>))
        const node=document.querySelector("section")
        if (!node || node.scrollWidth>node.clientWidth+1 || !node.innerText.includes("HFP") ||
          !node.innerText.includes(t(conflict?"电量读数冲突":"使用中")) ||
          (conflict && [...node.querySelectorAll("strong")].some(n=>n.textContent===t("使用中")))) throw Error(code+" "+theme.id+" layout or selection")
      }
    }
  }
  return [codes.length,palettes.length]
}
`
const server=await createServer({root:fileURLToPath(new URL("../",import.meta.url)),logLevel:"error",
  server:{host:"127.0.0.1",port:0,hmr:false},
  plugins:[{name:"bluetooth-view",enforce:"pre",load(id){if(id.endsWith("/src/main.tsx"))return entry}}]})
let browser
try{
  await server.listen()
  browser=await chromium.launch()
  const page=await browser.newPage({viewport:{width:360,height:640},deviceScaleFactor:1.5})
  await page.goto(server.resolvedUrls.local[0])
  await page.waitForFunction(()=>!!window.check,null,{timeout:10000})
  const [languages,themes]=await page.evaluate(rows=>window.check(rows),labels)
  assert.equal(languages,26)
  console.log("Bluetooth selected + conflict views",languages,"languages",themes,"themes")
}finally{
  await browser?.close()
  await server.close()
}
