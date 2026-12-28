import { Options } from "./DeviceDisplay"
import { useEffect, useId, useMemo, useRef, useState } from "react"
import { Button, Card, Label, ListBox, NumberField, Select, Slider, Switch } from "@heroui/react"
import { AudioLines, BellRing, ChevronRight, Gamepad2, Headphones, Play, Square, Trash2, Upload, Volume2, VolumeX } from "lucide-react"
import { localizeMessage, t } from "./i18n"
import { call, type Device, type Preference, type Settings, type Snapshot, type SoundEvent, type SoundTones, type SoundProfile } from "./model"
import { deviceIcon } from "./Devices"
import { stages } from "./thresholds"
import { DeviceSearch } from "./DeviceSearch"
import { deviceMatcher } from "./deviceMatcher"
import { designNames } from "./designNames"
import { usePendingAppearance } from "./usePendingAppearance"
import { ConfirmAction } from "./Feedback"
import { pickSound, importSound, type Library, type SoundFile } from "./importSound"
import "./sounds.css"

const tones = [
  ["drop","水滴"], ["glass","玻璃轻响"], ["wood","木鱼"], ["pulse","柔和脉冲"], ["air","微风"], ["click","轻扣"],
] as const
const lowSoundEvents = ["low","critical","emergency"] as const
const soundEvents = [...lowSoundEvents,"today","full","likely_full","charge_limit"] as const satisfies readonly SoundEvent[]
const fields = ["normal_sound","game_sound"] as const
type Field = typeof fields[number]
const timing = { loop_enabled:false, play_count:3, interval_ms:500 }
const defaults = {
  normal_sound: { ...timing, enabled:true, volume:35, tone:"drop", charge:true },
  game_sound: { ...timing, enabled:false, volume:18, tone:"wood", charge:false },
}
const modeName = (k: Field) => t(k === "game_sound" ? "游戏模式" : "普通模式")
export function SoundShortcut({ field, settings, open }: {field:Field; settings:Settings; open:()=>void}) {
  const config = { ...defaults[field], ...settings[field] }
  const Icon = config.enabled && config.volume ? Volume2 : VolumeX
  const label = t("提示声音") + " · " + (config.enabled ? config.volume + "%" : t("已关闭"))
  return <Button size="sm" variant="secondary" className="sound-shortcut"
    aria-label={modeName(field) + " · " + t("设置提示声音")} onPress={open}>
    <Icon size={15} aria-hidden />{label}<ChevronRight size={14} aria-hidden />
  </Button>
}
const messages: Record<string,string> = {
  sound_picker:"无法打开文件选择窗口，请重试。",
  sound_missing:"声音文件不可用，请重新导入。",
  sound_invalid:"无法读取这段声音，请选择支持的非静音音频。",
  sound_write:"无法写入声音库，请检查应用数据目录。",
  sound_size:"请选择不超过 12 MB 的音频。",
  sound_used:"这个声音仍在使用，请先更换模式、状态或设备声音。",
  sound_output:"无法播放，请检查音频输出设备。",
}
type Entry = [string,string]
type Destination = { uid:string; apply:(id:string)=>void }
type Player = {
  playing:string
  play:(key:string, tone:string, volume:number) => void
  stop:()=>void
  choose:(destination?:Destination)=>void
  busy:boolean
  notice?:{uid:string;error:string;message:string}
}
type Props = { snap:Snapshot; save:(patch:Partial<Settings>) => Promise<void> }

function Waveform({ data, playing }: { data?:[number[],number]; playing:boolean }) {
  if(!data) return <AudioLines size={18} aria-hidden />
  const [samples,duration] = data
  const bars = samples.map((n,i) => {
    const height = Math.max(2,n*.22)
    return <rect key={i} x={i*3} y={12-height/2} width="2" height={height} rx="1" />
  })
  return <svg className="tone-wave" viewBox="0 0 72 24" aria-hidden>
    <g opacity={playing ? .35 : 1}>{bars}</g>
    {playing && <g className="tone-sweep" style={{animationDuration:duration+"ms"}}>{bars}</g>}
  </svg>
}

function Listen({ uid, name, tone, volume, player }: {
  uid:string; name:string; tone:string; volume:number; player:Player
}) {
  const active = uid === player.playing
  return <Button size="sm" variant={active ? "primary" : "secondary"} isIconOnly isDisabled={tone === "mute" || !volume}
    aria-label={t(active ? "停止试听" : "试听") + " · " + name}
    onPress={() => player.play(uid,tone,volume)}>
    {active ? <Square size={13} fill="currentColor" /> : <Play size={14} />}
  </Button>
}

function ToneSelect({ uid, name, value, fallback, inheritedLabel, followsEvents, volume, entries, set, player }: {
  uid:string; name:string; value:string; fallback?:string; inheritedLabel?:string; followsEvents?:boolean; volume:number
  entries:Entry[]; set:(id:string)=>void; player:Player
}) {
  const inherited = fallback && value === "inherit"
  const current = inherited ? fallback : value
  const label = entries.find(([id]) => id === current)?.[1]
  const choices: Entry[] = fallback ? [["inherit", followsEvents ? t("跟随状态设置") : (inheritedLabel ?? t("跟随默认")) + " · " +
    (fallback==="mute" ? t("静音") : entries.find(([id]) => id === fallback)?.[1] ?? t("声音缺失"))], ["mute", t("静音")], ...entries] : [...entries]
  if (!choices.some(([id]) => id === value)) choices.push([value,t("声音缺失")])
  const feedback = player.notice?.uid === uid ? player.notice : null
  return <div className="tone-choice">
    <Select value={value} aria-label={name} isDisabled={player.busy && !!feedback} onChange={v => {
      if (v === "import") player.choose({ uid, apply:set })
      else if (typeof v === "string") set(v)
    }}>
      <Select.Trigger className="w-full"><Select.Value /><Select.Indicator /></Select.Trigger>
      <Select.Popover className="sound-options"><ListBox>
        {choices.map(([id,title]) => <ListBox.Item key={id} id={id} textValue={title}>
          <span>{title}</span><ListBox.ItemIndicator />
        </ListBox.Item>)}
        <ListBox.Item id="import" textValue={t("导入并使用")} isDisabled={player.busy} className="tone-import-option">
          <Upload size={14} aria-hidden />{t("导入并使用")}…
        </ListBox.Item>
      </ListBox></Select.Popover>
    </Select>
    <Listen uid={uid} name={name} tone={label && !(inherited && followsEvents) ? current : "mute"} volume={volume} player={player} />
    {feedback && (feedback.error || feedback.message) && <p className={feedback.error?"text-danger":"sound-note"}
      role={feedback.error?"alert":"status"}>{feedback.error || feedback.message}</p>}
  </div>
}

function Profile({ field, config, patch, entries, player }: {
  field:Field; config:SoundProfile; patch:(p:Partial<SoundProfile>)=>void; entries:Entry[]; player:Player
}) {
  const [level, set] = useState<number>()
  const game = field === "game_sound"
  const Icon = game ? Gamepad2 : Volume2
  return <Card className="personal-panel sound-profile" data-mode={field}>
    <div className="sound-heading">
      <Card.Title className="settings-title"><Icon size={17} />{modeName(field)}</Card.Title>
      <Switch aria-label={modeName(field) + " · " + t("提示声音")} isSelected={config.enabled}
        onChange={enabled => patch({enabled})}>
        <Switch.Content><Switch.Control><Switch.Thumb /></Switch.Control></Switch.Content>
      </Switch>
    </div>
    <ToneSelect name={modeName(field) + " · " + t("默认声音")} uid={field} value={config.tone}
      volume={level ?? config.volume} entries={entries} set={tone => patch({tone})} player={player} />
    <Slider aria-label={modeName(field) + " · " + t("提示音量")} value={level ?? config.volume} minValue={0} maxValue={100}
      onChange={v => { if (typeof v === "number") set(v) }}
      onChangeEnd={v => { set(undefined); if (typeof v === "number") patch({volume:v}) }}>
      <Label>{t("提示音量")}</Label>
      <Slider.Output>{({ state }) => state.values[0] + "%"}</Slider.Output>
      <Slider.Track><Slider.Fill /><Slider.Thumb /></Slider.Track>
    </Slider>
    {!game && <div className="sound-heading">
      <span className="min-w-0 wrap-anywhere">{t("分级音量")}</span>
      <Switch aria-label={t("分级音量")} isSelected={config.soften ?? false}
        onChange={soften => patch({soften})}>
        <Switch.Content><Switch.Control><Switch.Thumb /></Switch.Control></Switch.Content>
      </Switch>
    </div>}
    <div className="sound-heading">
      <span>{t("循环播放")}</span>
      <Switch aria-label={modeName(field) + " · " + t("循环播放")} isSelected={config.loop_enabled}
        onChange={loop_enabled => patch({loop_enabled})}>
        <Switch.Content><Switch.Control><Switch.Thumb /></Switch.Control></Switch.Content>
      </Switch>
    </div>
    {config.loop_enabled && <div className="sound-repeat">
      <NumberField minValue={2} maxValue={99} step={1} value={config.play_count}
        onChange={n=>{if (Number.isFinite(n)) patch({play_count:n})}}>
        <Label>{t("播放次数")}</Label>
        <NumberField.Group>
          <NumberField.DecrementButton />
          <NumberField.Input className="min-w-0 flex-1 text-center tabular-nums" />
          <NumberField.IncrementButton />
        </NumberField.Group>
      </NumberField>
      <NumberField minValue={0} maxValue={7.9} step={0.1} value={config.interval_ms/1000}
        formatOptions={{minimumFractionDigits:1, maximumFractionDigits:1}}
        onChange={n=>{if (Number.isFinite(n)) patch({interval_ms:Math.round(n*1000)})}}>
        <Label>{t("播放间隔")} ({t("秒")})</Label>
        <NumberField.Group>
          <NumberField.DecrementButton />
          <NumberField.Input className="min-w-0 flex-1 text-center tabular-nums" />
          <NumberField.IncrementButton />
        </NumberField.Group>
      </NumberField>
      <p className="sound-note">{t("循环和间隔合计最多 8 秒，达到上限会停止播放。")}</p>
    </div>}
    {game ? <p className="sound-note">{t("只在触发低电提醒时播放，不弹窗。关闭后游戏中保持静音。")}</p> :
      <div className="sound-heading">
        <span>{t("充满或达到充电目标时也播放")}</span>
        <Switch aria-label={t("充满或达到充电目标时也播放")} isSelected={config.charge}
          onChange={charge => patch({charge})}><Switch.Content><Switch.Control><Switch.Thumb /></Switch.Control></Switch.Content></Switch>
      </div>}
  </Card>
}

const eventField = { normal_sound:"normal_event_tones", game_sound:"game_event_tones" } as const

function DeviceSound({ d, name, profiles, settings, entries, player, report }: {
  d:Device; name:string; profiles:Record<Field,SoundProfile>; settings:Settings
  entries:Entry[]; player:Player; report:(e:unknown,uid?:string)=>void
}) {
  const [expanded, expand] = useState(false)
  const panel = useId()
  const [base, stage] = usePendingAppearance(d.pref)
  const [normal,stageNormal] = useEventTones(d.pref.normal_event_tones)
  const [game,stageGame] = useEventTones(d.pref.game_event_tones)
  const pref = {...base, normal_event_tones:normal, game_event_tones:game}
  const count = Object.keys(normal).length + Object.keys(game).length
  const Icon = deviceIcon(d)
  async function save(patch:Partial<Preference>) {
    player.stop()
    report("")
    const undo = stage(patch)
    const undoNormal = patch.normal_event_tones && stageNormal(patch.normal_event_tones)
    const undoGame = patch.game_event_tones && stageGame(patch.game_event_tones)
    try { await call("device",{key:d.key,patch}) }
    catch (e) { undo(); undoNormal?.(); undoGame?.(); throw e }
  }
  function assign(k:Field,v:string) {
    void save({[k]:v==="inherit"?null:v}).catch(e=>report(e,k+":"+d.key))
  }
  const title = t("设备状态声音")+" · "+name
  return <div className="sound-row" data-sound-device={d.key}>
    <div className="sound-name"><Icon size={18} aria-hidden /><span>{name}</span></div>
    {fields.map(k => <div key={k} className="sound-cell">
      <span>{modeStatus(k,profiles[k])}</span>
      <ToneSelect name={name + " · " + modeName(k) + " · " + t("设备默认声音")}
        uid={k + ":" + d.key} value={pref[k] ?? "inherit"}
        fallback={profiles[k].tone} followsEvents={!!Object.keys(profiles[k].event_tones ?? {}).length}
        volume={profiles[k].volume} entries={entries} player={player} set={v=>assign(k,v)} />
    </div>)}
    <Button className="sound-expand" size="sm" variant={expanded?"secondary":"ghost"}
      aria-label={title} aria-expanded={expanded} aria-controls={expanded?panel:undefined}
      isDisabled={player.busy} onPress={()=>{ player.stop(); expand(!expanded) }}>
      <span>{t("设备状态声音")}</span>{count>0 && <b>{count}</b>}<ChevronRight size={15} aria-hidden />
    </Button>
    {expanded && <section className="sound-device-events" id={panel} aria-label={title}>
      <EventSounds profiles={profiles} settings={settings} entries={entries} player={player}
        device={{key:d.key,name,pref}}
        assign={(field,tones,uid)=>void save({[eventField[field]]:tones}).catch(e=>report(e,uid))}
        />
    </section>}
  </div>
}

function modeStatus(field:Field, profile:SoundProfile) {
  return modeName(field) + (profile.enabled && profile.volume ? "" : " · " + t(profile.enabled?"静音":"已关闭"))
}

const eventNames: Record<SoundEvent,string> = {
  low:stages[0], critical:stages[1], emergency:stages[2], today:"预计续航不足 8 小时",
  full:"已充满", likely_full:"可能已充满", charge_limit:"已达到充电目标",
}

type EventDevice = {key:string; name:string; pref:Preference}

function EventSounds({ profiles, settings, entries, player, assign, device }: {
  profiles:Record<Field,SoundProfile>; settings:Settings; entries:Entry[]; player:Player
  device?:EventDevice
  assign:(field:Field, choices:SoundTones, uid:string)=>void
}) {
  const [field, select] = useState<Field>("normal_sound")
  const profile = profiles[field]
  const events = field === "game_sound" ? lowSoundEvents : soundEvents
  const specific = device?.pref[field]
  const choices = device ? device.pref[eventField[field]] : profile.event_tones
  const latest = useRef(choices)
  latest.current = choices
  const low = settings.low_alerts && !device?.pref.levels?.every(n=>n===0)
  function available(event:SoundEvent) {
    if (!profile.enabled || !profile.volume || specific==="mute") return false
    switch (event) {
      case "today": return low && settings.warn_today && settings.record
      case "full": case "likely_full": return profile.charge && settings.full
      case "charge_limit": return profile.charge && (!device || (device.pref.charge_limit>0 && device.pref.charge_limit<100))
      default: return low
    }
  }
  function edit(event:SoundEvent, tone:string, uid:string) {
    const next = {...latest.current}
    if (tone === "inherit") delete next[event]
    else next[event] = tone
    assign(field,next,uid)
  }
  const title = device ? device.name : t("全局状态声音")
  return <>
    <div className="sound-heading">
      {device ? <strong>{title}</strong> : <Card.Title className="settings-title"><BellRing size={17} />{title}</Card.Title>}
      <Options label={title} value={field} disabled={player.busy}
        choices={[["normal_sound","普通模式"],["game_sound","游戏模式"]]}
        select={next=>{ if (next!==field) { player.stop(); select(next) } }} />
    </div>
    <p className="sound-note">{device ? specific==="mute"
      ? t("该设备已静音。更改设备默认声音后，状态声音才会生效。") : t("为这台设备单独设置各类提醒的声音。")
      : t("按提醒类型播放不同的声音。单独设置的设备声音优先。")}</p>
    <div className="sound-events-list" data-mode={field}>
      {events.map(event=>{
        const label = t(eventNames[event])
        const uid=field+":event:"+event+(device?":"+device.key:"")
        const volume = field === "normal_sound" && profile.soften && profile.volume > 0 && (event === "critical" || event === "charge_limit")
          ? Math.max(1, Math.round(profile.volume * 5 / 7)) : profile.volume
        const fallback=device ? specific ?? profile.event_tones?.[event] ?? profile.tone : profile.tone
        return <div key={event} className="sound-event" data-event={event}>
          <span>{label}{!available(event) ? <small>{t("已关闭")}</small>
            : (choices?.[event] ?? fallback) !== "mute" && volume !== profile.volume && <small>{volume}%</small>}</span>
          <ToneSelect uid={uid} name={(device ? device.name+" · " : "")+modeName(field)+" · "+label}
            value={choices?.[event] ?? "inherit"} fallback={fallback} inheritedLabel={device?t("跟随上级"):undefined}
            volume={volume} entries={entries} player={player} set={tone=>edit(event,tone,uid)} />
        </div>
      })}
    </div>
  </>
}

const noTones:SoundTones={}
function useEventTones(current:SoundTones=noTones) {
  // Reconcile each status separately, even when snapshots coalesce quick edits.
  const [choices, stage] = usePendingAppearance(current)
  const tones:SoundTones = {}
  for(const event of soundEvents) if(choices[event]) tones[event]=choices[event]
  function update(next:SoundTones) {
    const changes:SoundTones={}
    for(const event of soundEvents)
      if (tones[event] !== next[event]) changes[event]=next[event]
    return stage(changes)
  }
  return [tones,update] as const
}

function useSoundProfile(current:SoundProfile) {
  const [profile, stage] = usePendingAppearance(current)
  const [event_tones, stageChoices] = useEventTones(current.event_tones)
  function update(next:Partial<SoundProfile>) {
    return next.event_tones ? stageChoices(next.event_tones) : stage(next)
  }
  return [{...profile,event_tones},update] as const
}

export function SoundSettings({ snap, save, focusField }: Props & { focusField?: Field }) {
  // Cross-page shortcuts can arrive before the settings snapshot and tabs mount.
  useEffect(() => {
    if (!focusField) return
    const frame = requestAnimationFrame(() => {
      const panel = document.querySelector<HTMLElement>('.sound-profile[data-mode="' + focusField + '"]')
      panel?.scrollIntoView({ block: "nearest" })
      panel?.querySelector<HTMLElement>(".select__trigger")?.focus({ preventScroll: true })
    })
    return () => cancelAnimationFrame(frame)
  }, [focusField])
  const [library, show] = useState<Library>({folder:null,entries:[]})
  const [busy, wait] = useState(false)
  const [error, fail] = useState("")
  const [result, explain] = useState("")
  const [playing, setPlaying] = useState("")
  const [query, search] = useState("")
  const sequence = useRef(0)
  const importing = useRef(false)
  const [recipient, setRecipient] = useState("")
  const timer = useRef<number | undefined>(undefined)
  const audition = useRef(false)
  const currentNormal = useMemo(() => ({ ...defaults.normal_sound, ...snap.settings.normal_sound }), [snap.settings.normal_sound])
  const currentGame = useMemo(() => ({ ...defaults.game_sound, ...snap.settings.game_sound }), [snap.settings.game_sound])
  const [normal, stageNormal] = useSoundProfile(currentNormal)
  const [game, stageGame] = useSoundProfile(currentGame)
  const profiles = { normal_sound:normal, game_sound:game }
  const report = (e:unknown,uid = "") => {
    if (e) setRecipient(uid)
    explain("")
    fail(e ? messages[String(e)] ? t(messages[String(e)]) : localizeMessage(e) : "")
  }
  function patch(field:Field,next:Partial<SoundProfile>) {
    report("")
    stop()
    const undo = (field === "normal_sound" ? stageNormal : stageGame)(next)
    void save({[field]:next}).catch(e=>{undo(); report(e,field)})
  }
  function stop() {
    if (!audition.current) return
    audition.current = false
    sequence.current++
    clearTimeout(timer.current)
    timer.current = undefined
    setPlaying("")
    void call("audition_sound",{id:null,volume:0}).catch(()=>{})
  }
  useEffect(() => {
    let closed = false
    void call<Library>("sound_library").then(data => { if (!closed && data) show(data) }, report)
    const hidden = () => { if (document.hidden) stop() }
    document.addEventListener("visibilitychange", hidden)
    return () => {
      closed = true
      document.removeEventListener("visibilitychange", hidden)
      stop()
    }
  },[])
  useEffect(() => { stop() },[snap.gameActive])
  const player: Player = { playing, stop, busy,
    choose: next => void upload(next),
    notice: recipient ? {uid:recipient,error,message:busy ? t("正在导入声音…") : result} : undefined,
    play:(key,id,volume) => {
    if (key === playing) { stop(); return }
    const token = ++sequence.current
    report("")
    clearTimeout(timer.current)
    timer.current = undefined
    audition.current = true
    setPlaying(key)
    const {loop_enabled,play_count,interval_ms} = key.split(":")[0] === "game_sound" ? game : normal
    void call<number>("audition_sound", { id, volume, playback:{loop_enabled,play_count,interval_ms} }).then(duration => {
      if (token !== sequence.current) return
      timer.current = window.setTimeout(() => {
        timer.current = undefined
        audition.current = false
        setPlaying("")
      }, Math.max(duration,240))
    },e=>{ if (token === sequence.current) {stop(); report(e,key.includes(":") || key.endsWith("_sound") ? key : "")} })
  }}
  const files = library.entries
  const entries:Entry[] = tones.map(([id,name])=>[id,t(name)])
  const labels = new Map(files.map(f=>[f.id,files.some(o=>o.name===f.name && o.id!==f.id)
    ? f.name + " · " + f.id.slice(6,12) : f.name]))
  for (const f of files) entries.push([f.id,labels.get(f.id)!])
  const used = new Set([normal.tone,game.tone,...Object.values(normal.event_tones),
    ...Object.values(game.event_tones),...snap.devices.flatMap(({pref})=>[
      pref.normal_sound,pref.game_sound,...Object.values(pref.normal_event_tones ?? {}),
      ...Object.values(pref.game_event_tones ?? {})])])
  async function upload(target?:Destination) {
    if (importing.current) return
    importing.current = true
    stop()
    setRecipient(target?.uid ?? "")
    wait(true)
    report("")
    try {
      const file = await pickSound()
      if (!file) return
      const {item,clipped} = await importSound(file)
      const duplicate = files.some(f=>f.id === item.id)
      show(await call<Library>("sound_library"))
      target?.apply(item.id)
      const note = item.repaired ? t("声音副本已修复，原有设置已保留")
        : target ? "" : duplicate ? t("声音已在库中") : t("已加入声音库")
      explain([note, target ? "" : item.name, clipped ? t("提示时播放前 8 秒") : ""].filter(Boolean).join(" · "))
    } catch (e) { report(e,target?.uid) }
    finally { importing.current=false; wait(false) }
  }
  async function remove(item:SoundFile) {
    setRecipient("")
    report("")
    if (playing === item.id) stop()
    try {
      await call("remove_sound",{id:item.id})
      show(await call<Library>("sound_library"))
    } catch(e) { report(e) }
  }
  const names = designNames(snap.devices)
  const test = deviceMatcher(query,t)
  const visible = snap.devices.filter(d => !d.pref.hidden)
  const rows = visible.filter(d => test(d,names.get(d.key)))
  return <>
    {fields.map(k => <Profile key={k} field={k} config={profiles[k]} entries={entries}
      patch={next=>patch(k,next)} player={player} />)}
    <Card className="personal-panel sound-devices">
      <div className="sound-heading">
        <Card.Title className="settings-title"><Headphones size={17} />{t("设备提示音")}</Card.Title>
        {visible.length > 4 && <DeviceSearch value={query} onChange={search} />}
      </div>
      <p className="sound-note">{t("展开设备后，可为每种提醒单独选音或静音。")}</p>
      {snap.settings.low_alerts === false && <p className="sound-note">{t("低电量通知已关闭。若要播放低电提示音，请先在「低电提醒」中开启通知。")}</p>}
      {rows.length ? <div className="sound-table">
        <div className="sound-row sound-head"><span>{t("设备")}</span>
          {fields.map(k=><span key={k}>{modeStatus(k,profiles[k])}</span>)}
          <span aria-hidden />
        </div>
        {rows.map(d=><DeviceSound key={d.key} d={d} name={names.get(d.key) ?? d.title} profiles={profiles}
          player={player} entries={entries} settings={snap.settings} report={report}
          />)}
      </div> : <p className="sound-note">{t(query?"没有匹配的设备":"暂无设备")}</p>}
    </Card>
    <Card className="personal-panel sound-events">
      <EventSounds profiles={profiles} settings={snap.settings} entries={entries} player={player}
        assign={(k,event_tones)=>patch(k,{event_tones})} />
    </Card>
    <Card className="personal-panel sound-library">
      <div className="sound-heading">
        <Card.Title className="settings-title"><AudioLines size={17} />{t("声音库")}</Card.Title>
        <Button size="sm" variant="secondary" isPending={busy} isDisabled={busy} onPress={()=>player.choose()}>
          <Upload size={15} aria-hidden />{t("导入声音")}
        </Button>
      </div>
      <div className="builtins">
        {tones.map(([id,name])=><Button key={id} variant="ghost" className="sound-clip"
          aria-label={t(playing===id ? "停止试听" : "试听") + " · " + t(name)} data-playing={playing===id}
          isDisabled={!normal.volume} onPress={()=>player.play(id,id,normal.volume)}>
          <span aria-hidden><Waveform data={library.waves?.[id]} playing={playing===id} />
            {playing===id ? <Square size={11} fill="currentColor" /> : <Play size={11} />}</span>
          <span>{t(name)}</span>
        </Button>)}
      </div>
      {files.map(f=><div key={f.id} className="sound-import">
        <Listen uid={f.id} name={f.name} tone={f.id} player={player} volume={normal.volume} />
        <div><strong>{labels.get(f.id)}</strong><p className="sound-note">{(f.duration/1000).toFixed(2)} {t("秒")} · {Math.ceil(f.bytes/1024)} KB
          {used.has(f.id) && " · " + t("使用中")}</p></div>
        <div className="sound-assign">
          {fields.map(k=><Button variant="secondary" size="sm" key={k}
            aria-label={t("设为默认") + " · " + modeName(k) + " · " + f.name}
            aria-pressed={profiles[k].tone===f.id} onPress={() => patch(k,{tone:f.id})}>{modeName(k)}</Button>)}
        </div>
        <ConfirmAction title={t("从声音库删除") + " · " + f.name} description={t("仅删除 BatteryHub 保存的副本，原文件不会改变。")}
          accept={t("删除")} disabled={used.has(f.id)} onConfirm={()=>void remove(f)}>
          <Button variant="ghost" size="sm" isIconOnly aria-label={t("从声音库删除") + " · " + f.name}
            isDisabled={used.has(f.id)}><Trash2 size={15} /></Button>
        </ConfirmAction>
      </div>)}
      {!recipient && busy && <p role="status" className="sound-note">{t("正在导入声音…")}</p>}
      {!recipient && !busy && (error || result) && <p role={error?"alert":"status"} className={error?"text-danger":"text-success"}>{error || result}</p>}
      <p className="sound-note">{t("支持 WAV、MP3、FLAC、OGG 等音频，最大 12 MB。保留原文件副本，提示时最多播放前 8 秒。")}</p>
      {snap.demo ? <p className="sound-note">{t("演示模式仅在本次运行中保留声音。")}</p>
        : library.folder && <p className="sound-folder">{t("副本位置")} · <span>{library.folder}</span></p>}
    </Card>
  </>
}
