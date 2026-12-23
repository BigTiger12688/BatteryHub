// Wire encoding used only for signed update delivery. Keep in sync with library_files.rs.
import {readFileSync,readdirSync,writeFileSync} from "node:fs"
import {pathToFileURL,fileURLToPath} from "node:url"
import {join} from "node:path"
const base=fileURLToPath(new URL("../device-library/",import.meta.url))
const read=file=>readFileSync(file,"utf8").split(/\r?\n/).map(line=>line.trim()).join("\n").trim()
function files(folder) {
  return readdirSync(join(base,folder)).filter(f=>f.endsWith(".json")).sort().map(name=>{
    if(!/^[a-z0-9_.-]+\.json$/i.test(name))throw Error("Invalid device library filename")
    return [name.slice(0,-5),read(join(base,folder,name))]
  })
}
export function document() {
  const rules=files("rules").map(([name,text])=>{
    const row=JSON.parse(text)
    if((row.product??row.id).replace(":","-").replace("*","any")!==name)throw Error("Wrong device library ID in "+name)
    return text
  })
  const text=read(join(base,"metadata.json")).slice(0,-1)+',"rules":['+rules.join(",")+']}\n'
  JSON.parse(text)
  return text
}
if(process.argv[1]&&import.meta.url===pathToFileURL(process.argv[1]).href){
  const value=document()
  if(process.argv[2]==="--check"){
    if(readFileSync(process.argv[3],"utf8")!==value)throw Error("Library differs from checkout")
  }else if(process.argv[2])writeFileSync(process.argv[2],value)
  else process.stdout.write(value)
}
