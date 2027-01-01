import test from "node:test"
import assert from "node:assert/strict"
import {mkdtempSync, mkdirSync, writeFileSync, rmSync} from "node:fs"
import {execFileSync} from "node:child_process"
import {tmpdir} from "node:os"
import {join} from "node:path"
import {createHash} from "node:crypto"
import {changes,review,record,verify} from "./integration-check.mjs"

function fixture(t) {
  const dir=mkdtempSync(join(tmpdir(),"integration-"))
  t.after(()=>rmSync(dir,{recursive:true,force:true}))
  const git=(...args)=>execFileSync("git",args,{cwd:dir})
  git("init","-q")
  writeFileSync(join(dir,".gitignore"),"/dist/\n/target/\n")
  git("add",".gitignore")
  git("-c","user.name=Test","-c","user.email=test@example.invalid","-c","commit.gpgsign=false","commit","-qm","initial")
  return {dir,git}
}
test("detects untracked and partially staged files without changing the index",t=>{
  const {dir,git}=fixture(t)
  writeFileSync(join(dir,"窗口 motion.ts"),"a")
  git("add",".")
  writeFileSync(join(dir,"窗口 motion.ts"),"b")
  writeFileSync(join(dir,"effects.ts"),"c")
  assert.throws(()=>review(dir),/remaining changes/)
  assert.deepEqual(changes(dir),{staged:["窗口 motion.ts"],unstaged:["窗口 motion.ts"],untracked:["effects.ts"]})
  git("add",".")
  review(dir)
  assert.throws(()=>record(dir,dir),/remaining changes/)
})
test("matches an ordinary portable build to the commit, ZIP and extracted executable",t=>{
  const {dir,git}=fixture(t)
  const dist=join(dir,"dist"), name="BatteryHub-1.3.1-windows-x64"
  mkdirSync(join(dist,name),{recursive:true})
  mkdirSync(join(dir,"target/release"),{recursive:true})
  const exe=join(dist,name,"BatteryHub.exe")
  writeFileSync(exe,"binary")
  writeFileSync(join(dir,"target/release/BatteryHub.exe"),"binary")
  writeFileSync(join(dist,name+".zstd.zip"),"other")
  writeFileSync(join(dist,name+".zip"),"archive")
  const digest=createHash("sha256").update("archive").digest("hex")
  writeFileSync(join(dist,name+".zip.sha256"),digest+"  "+name+".zip\r\n")
  assert.throws(()=>record(dir,dist,"obsolete"),/workflow commit/)
  record(dir,dist)
  verify(dir,dist,exe)
  writeFileSync(exe,"other")
  assert.throws(()=>verify(dir,dist,exe),assert.AssertionError)
  assert.throws(()=>record(dir,dist),/release build/)
  writeFileSync(exe,"binary")
  git("-c","user.name=Test","-c","user.email=test@example.invalid","-c","commit.gpgsign=false","commit","--allow-empty","-qm","new")
  assert.throws(()=>verify(dir,dist,exe),assert.AssertionError)
  writeFileSync(join(dist,name+".zip"),"other")
  assert.throws(()=>verify(dir,dist,exe),/checksum/)
})
