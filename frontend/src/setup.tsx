import "./styles.css"
import "./setup.css"
import { useEffect, useLayoutEffect, useRef, useState } from "react"
import { createRoot } from "react-dom/client"
import { Button, Checkbox, Switch, Typography } from "@heroui/react"
import { animateMini } from "motion/react"
import { invoke } from "@tauri-apps/api/core"
import { getCurrentWindow } from "@tauri-apps/api/window"
import { ArrowRight, Check, ChevronDown, Folder, Globe2, Grid2X2, Minus, Monitor, Power, Rocket, X } from "lucide-react"
import strings from "./setup-languages.tsv?raw"
import license from "../../LICENSE?raw"

type Info = {
  languages: [string, string][]
  preference: string | null
  systemLocale: string
  systemLabels: Record<string, string>
  existing: boolean
  managed: boolean
  remove: boolean
  retry?: boolean
  version: string
  desktop: boolean
  menu: boolean
  startup: boolean
  directory: string
}
const rows = Object.fromEntries(strings.trim().split(/\r?\n/).map(line => {
  const [locale, ...labels] = line.split("\t")
  return [locale, labels]
}))

function Wizard({ info }: { info: Info }) {
  const initial = info.preference ?? "system"
  const [choice, setChoice] = useState(initial)
  const lang = choice === "system" ? info.systemLocale : choice
  const [directory, setDirectory] = useState(info.directory)
  const [options, setOptions] = useState({ desktop: info.desktop, menu: info.menu, startup: info.startup, launch: true })
  const [busy, working] = useState(false)
  const [done, ready] = useState(false)
  const [error, warn] = useState(info.retry ? "failed" : "")
  const [purge, setPurge] = useState(false)
  const [confirm, setConfirm] = useState(false)
  const [legal, showLegal] = useState(false)
  const wordmark = useRef<HTMLDivElement>(null)
  useLayoutEffect(() => {
    if (!wordmark.current || matchMedia("(prefers-reduced-motion: reduce)").matches) return
    const entry = animateMini(wordmark.current, { opacity: [.55, 1], translate: ["0 3px", "0 0"] },
      { duration: .2, ease: "easeOut" })
    return () => entry.cancel()
  }, [legal])
  const rtl = ["ar","fa","he"].includes(lang)
  const [install, update, location, change, desktop, menu, startup, open, cancel, installing, complete, finish,
    remove, keep, invalid, failed, managed, locale, description, erase, warning, eraseAction, languageFailed] = rows[lang]
  const action = confirm ? eraseAction : info.remove ? remove : done ? finish : info.existing ? update : install
  useEffect(() => {
    document.documentElement.lang = lang
    document.documentElement.dir = rtl ? "rtl" : "ltr"
    document.title = "BatteryHub · " + action
  }, [lang, rtl, action])
  async function apply() {
    if (busy) return
    if (info.remove && purge && !confirm) {
      warn("")
      setConfirm(true)
      return
    }
    working(true)
    warn("")
    try {
      if (done || info.remove) {
        await invoke("setup_finish", { launch: !info.remove && options.launch, purge: info.remove && purge && confirm })
      } else {
        const saved = await invoke<boolean>("setup_apply", {
          directory, desktop: options.desktop, menu: options.menu, startup: options.startup,
          language: choice === initial ? null : choice,
        })
        if (!saved) warn("language")
        ready(true)
      }
    } catch (e) {
      warn(e === "invalid" ? "invalid" : "failed")
      if (done) setOptions({ ...options, launch: false })
    } finally {
      working(false)
    }
  }
  const entries = [
    ["desktop", Monitor, desktop],
    ["menu", Grid2X2, menu],
    ["startup", Power, startup],
    ["launch", Rocket, open],
  ] as const
  return <div className="installer" dir={rtl ? "rtl" : "ltr"}>
    <header data-tauri-drag-region>
      <label className="language-picker">
        <Globe2 size={15} /><bdi>{info.languages.find(([key]) => key === lang)?.[1]}</bdi><ChevronDown size={13} />
        <select aria-label={locale} value={choice} disabled={busy || done} onChange={e=>setChoice(e.target.value)}>
          <option value="system">{info.systemLabels[lang]} · {info.languages.find(([key]) => key === info.systemLocale)?.[1]}</option>
          {info.languages.map(([key,name])=><option key={key} value={key}>{name}</option>)}
        </select>
      </label>
      <div className="grow self-stretch" data-tauri-drag-region />
      <Button isIconOnly aria-label="−" variant="ghost" onPress={()=>void getCurrentWindow().minimize()}><Minus size={16}/></Button>
      <Button isIconOnly aria-label={done ? finish : cancel} variant="ghost" isDisabled={busy} onPress={()=>void getCurrentWindow().close()}><X size={17}/></Button>
    </header>
    {legal ? <main className="license-text" dir="ltr"><pre>{license}</pre></main> : <main>
      <div className="product">
        <img alt="" src="./batteryhub.svg" width="56" height="56" draggable={false} />
        <div>
          <div ref={wordmark} className="wordmark">
            <Typography type="h1">BatteryHub</Typography>
            <span dir="ltr">v{info.version}</span>
          </div>
          <p>{description}</p>
        </div>
      </div>
      {done || busy ? <div className="setup-result" role="status">
        {busy ? <div className="pending" /> : <Check size={32} strokeWidth={2}/>}
        <h2>{busy ? installing : complete}</h2><bdi dir="ltr">{directory}</bdi>
      </div> : <>
        <section className="folder-row">
          <Folder size={20}/>
          <div className="min-w-0 grow">
            <h2>{info.remove ? remove : location}</h2>
            <bdi dir="ltr" title={directory}>{directory}</bdi>
          </div>
          {!info.remove && <Button size="sm" variant="secondary" onPress={async()=>{
            const path = await invoke<string | null>("setup_folder")
            if (path) {setDirectory(path);warn("")}
          }}>{change}</Button>}
        </section>
        {info.remove ? <section className="remove-data">
          {confirm ? <h2>{erase}</h2> : (
            <Checkbox isSelected={purge} onChange={setPurge} aria-describedby="data-scope">
              <Checkbox.Content>
                <Checkbox.Control><Checkbox.Indicator /></Checkbox.Control>
                {erase}
              </Checkbox.Content>
            </Checkbox>
          )}
          <p id="data-scope" aria-live="polite">{purge ? warning : keep}</p>
        </section> : <section className="switches">
          {entries.map(([key, Icon, text])=>{
            const locked = key === "startup" && info.managed
            return <Switch key={key} aria-label={text} isDisabled={locked} isSelected={options[key]}
              onChange={v=>setOptions(prev=>({...prev,[key]:v}))}>
              <Switch.Content>
                <Icon size={18} className="shrink-0" />
                <span className="grow">{text}{locked && <small> · {managed}</small>}</span>
                <Switch.Control><Switch.Thumb /></Switch.Control>
              </Switch.Content>
            </Switch>
          })}
        </section>}
      </>}
      {error && <p role="alert">{error === "language" ? languageFailed : error === "invalid" ? invalid : failed}</p>}
    </main>}
    <footer>
      {legal ? <Button className="ms-auto" onPress={()=>showLegal(false)}>{finish}</Button> : <>
        <button className="license-link" onClick={()=>showLegal(true)} disabled={busy}>GPL-3.0</button>
        <div className="grow" />
        {!done && <Button variant="ghost" isDisabled={busy} onPress={()=>{
          if (confirm) { setConfirm(false); setPurge(false) }
          else void getCurrentWindow().close()
        }}>{cancel}</Button>}
        <Button key={confirm ? "erase" : "apply"} className="primary-action" variant="primary" isDisabled={busy} onPress={()=>void apply()}>
          {busy ? installing : action}{!info.remove && !done && !busy && <ArrowRight size={16} className={rtl ? "rotate-180" : ""} />}
        </Button>
      </>}
    </footer>
  </div>
}
const root = createRoot(document.getElementById("root")!)
invoke<Info>("setup_state").then(info=>root.render(<Wizard info={info} />))
