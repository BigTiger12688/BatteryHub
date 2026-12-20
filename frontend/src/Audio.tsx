import { t } from "./i18n"
import { useCallback, useEffect, useRef, useState } from "react"
import { Button, Card, Chip, ListBox, Select, Slider, Spinner, Switch } from "@heroui/react"
import { invoke } from "@tauri-apps/api/core"
import {
  AudioLines,
  CircleAlert,
  Headphones,
  Mic,
  MicOff,
  Music2,
  Pause,
  Play,
  RefreshCw,
  SkipBack,
  SkipForward,
  Volume1,
  Volume2,
  VolumeX,
} from "lucide-react"
import type { Settings } from "./model"

type Session = { name: string; key: string; volume: number; muted: boolean }
type Endpoint = { id: string; name: string; selected: boolean }
type Track = { label: string; source: string; paused: boolean; art: number[] | null }
type Sound = {
  sessions: Session[]
  mic: boolean | null
  outputs: Endpoint[]
  inputs: Endpoint[]
  track: Track | null
}
type Props = {
  demo: boolean
  settings: Settings
  save: (patch: Partial<Settings>) => Promise<void>
}
type Action = "mute" | "volume" | "endpoint" | "media"
type Send = (action: Action, key: string, value?: number) => Promise<void>

const samples = ["夜航", "雨后散步", "清晨的海"]
const example: Sound = {
  sessions: [
    { name: "主音量", key: "master", volume: 68, muted: false },
    { name: "音乐播放器", key: "music", volume: 52, muted: false },
    { name: "浏览器", key: "web", volume: 30, muted: false },
    { name: "系统声音", key: "system", volume: 12, muted: true },
  ],
  outputs: [
    { id: "a", name: "无线耳机", selected: true },
    { id: "b", name: "桌面扬声器", selected: false },
  ],
  inputs: [
    { id: "c", name: "USB 麦克风", selected: true },
    { id: "d", name: "内置麦克风", selected: false },
  ],
  mic: false,
  track: { label: samples[0], source: "音乐播放器", paused: false, art: null },
}

// Demo controls update this view only. Live edits stay visible until Windows
// returns a fresh list, even if a background read was already in flight.
function apply(sound: Sound, action: Action, key: string, value: number): Sound {
  if (action === "endpoint") {
    const select = (list: Endpoint[]) =>
      list.some((item) => item.id === key)
        ? list.map((item) => ({ ...item, selected: item.id === key }))
        : list
    return { ...sound, inputs: select(sound.inputs), outputs: select(sound.outputs) }
  }
  if (action === "media") {
    if (!sound.track) return sound
    const track = { ...sound.track }
    if (key === "toggle") track.paused = !track.paused
    else if (samples.includes(track.label)) {
      const index = samples.indexOf(track.label) + (key === "next" ? 1 : -1)
      track.label = samples[(index + samples.length) % samples.length]
    }
    return { ...sound, track }
  }
  if (key === "mic") return { ...sound, mic: !sound.mic }
  const sessions = sound.sessions.map((s) =>
    s.key !== key
      ? s
      : {
          ...s,
          ...(action === "volume" ? { volume: value } : { muted: !s.muted }),
        },
  )
  return { ...sound, sessions }
}

function Cover({ data }: { data?: number[] | null }) {
  const canvas = useRef<HTMLCanvasElement>(null)
  const valid = data?.length === 48 * 48 * 4
  useEffect(() => {
    const ctx = canvas.current?.getContext("2d")
    if (!ctx || !data || !valid) return
    const pixels = ctx.createImageData(48, 48)
    for (let i = 0; i < data.length; i += 4) {
      pixels.data[i] = data[i + 2]
      pixels.data[i + 1] = data[i + 1]
      pixels.data[i + 2] = data[i]
      pixels.data[i + 3] = data[i + 3]
    }
    ctx.putImageData(pixels, 0, 0)
  }, [data, valid])
  return valid ? (
    <canvas ref={canvas} width={48} height={48} className="size-12 shrink-0 rounded-xl" aria-hidden />
  ) : (
    <div className="grid size-12 shrink-0 place-items-center rounded-xl bg-accent-soft text-accent-soft-foreground">
      <Music2 size={22} aria-hidden />
    </div>
  )
}

function EndpointPicker({ items, label, send }: { items: Endpoint[]; label: string; send: Send }) {
  const current = items.find((item) => item.selected)
  return (
    <Select
      aria-label={label}
      className="w-full min-w-0"
      isDisabled={items.length === 0}
      placeholder={items.length ? t("选择设备") : t("未检测到设备")}
      value={current?.id ?? null}
      onChange={(id) => {
        if (typeof id === "string" && id !== current?.id) void send("endpoint", id)
      }}
    >
      <Select.Trigger className="w-full min-w-0">
        <Select.Value className="truncate" />
        <Select.Indicator />
      </Select.Trigger>
      <Select.Popover>
        <ListBox>
          {items.map((item) => (
            <ListBox.Item key={item.id} id={item.id} textValue={item.name}>
              <span className="min-w-0 break-words">{item.name}</span>
              <ListBox.ItemIndicator />
            </ListBox.Item>
          ))}
        </ListBox>
      </Select.Popover>
    </Select>
  )
}

function Volume({ session, send }: { session: Session; send: Send }) {
  // An active drag owns its draft. A list refresh should never move the
  // thumb under the pointer, and only the final level is sent to Core Audio.
  const [draft, setDraft] = useState<number | null>(null)
  const volume = draft ?? session.volume
  const label = (session.muted ? t("取消静音") : t("静音")) + " · " + session.name
  const Icon = session.muted ? VolumeX : volume < 50 ? Volume1 : Volume2
  return (
    <div className="flex min-w-0 flex-1 items-center gap-3">
      <Button
        isIconOnly
        size="sm"
        variant={session.muted ? "secondary" : "ghost"}
        aria-label={label}
        aria-pressed={session.muted}
        onPress={() => void send("mute", session.key)}
      >
        <Icon size={18} aria-hidden />
      </Button>
      <Slider
        aria-label={session.name + " · " + t("音量")}
        className="min-w-0 flex-1"
        minValue={0}
        maxValue={100}
        value={volume}
        step={1}
        onChange={(v) => {
          if (typeof v === "number") setDraft(v)
        }}
        onChangeEnd={(v) => {
          if (typeof v === "number") void send("volume", session.key, v)
          setDraft(null)
        }}
      >
        <Slider.Track>
          <Slider.Fill />
          <Slider.Thumb />
        </Slider.Track>
      </Slider>
      <span className="w-12 shrink-0 text-right text-sm font-medium tabular-nums">{volume}%</span>
    </div>
  )
}

function Preference({
  label,
  checked,
  change,
}: {
  label: string
  checked: boolean
  change: (v: boolean) => void
}) {
  return (
    <Switch size="sm" isSelected={checked} onChange={change} aria-label={label}>
      <Switch.Content>
        <span className="text-sm text-muted">{label}</span>
        <Switch.Control>
          <Switch.Thumb />
        </Switch.Control>
      </Switch.Content>
    </Switch>
  )
}

function Player({ track, send }: { track: Track | null; send: Send }) {
  return (
    <div className="flex flex-wrap items-center justify-between gap-4">
      <div className="flex min-w-0 flex-1 basis-48 items-center gap-3">
        <Cover data={track?.art} />
        <div className="min-w-0">
          <div className="truncate text-sm font-medium" title={track?.label}>
            {track?.label || (track ? t("未命名媒体") : t("暂无正在播放的媒体"))}
          </div>
          <div className="mt-1 truncate text-xs text-muted">
            {track
              ? [track.source, track.paused ? t("已暂停") : t("正在播放")].filter(Boolean).join(" · ")
              : t("在播放器中打开音乐或视频")}
          </div>
        </div>
      </div>
      <div className="flex items-center gap-1" aria-label={t("播放控制")} role="group">
        <Button
          isIconOnly
          aria-label={t("上一首")}
          variant="ghost"
          isDisabled={!track}
          onPress={() => void send("media", "previous")}
        >
          <SkipBack size={17} aria-hidden />
        </Button>
        <Button
          isIconOnly
          aria-label={track && !track.paused ? t("暂停") : t("播放")}
          isDisabled={!track}
          onPress={() => void send("media", "toggle")}
        >
          {track && !track.paused ? <Pause size={18} aria-hidden /> : <Play size={18} aria-hidden />}
        </Button>
        <Button
          isIconOnly
          aria-label={t("下一首")}
          variant="ghost"
          isDisabled={!track}
          onPress={() => void send("media", "next")}
        >
          <SkipForward size={17} aria-hidden />
        </Button>
      </div>
    </div>
  )
}

export function Audio(props: Props) {
  // Drop any previous native keys as soon as the user enters demo mode.
  return <Panel key={props.demo ? "demo" : "live"} {...props} />
}

function Panel({ demo, settings, save }: Props) {
  const [rawSound, setSound] = useState<Sound | null>(demo ? example : null)
  // Translate the demo only at presentation time. Preserve the raw track
  // titles used to step through the playlist and all live Windows app names.
  const sound =
    demo && rawSound
      ? {
          ...rawSound,
          sessions: rawSound.sessions.map((item) => ({ ...item, name: t(item.name) })),
          inputs: rawSound.inputs.map((item) => ({ ...item, name: t(item.name) })),
          outputs: rawSound.outputs.map((item) => ({ ...item, name: t(item.name) })),
          track: rawSound.track && {
            ...rawSound.track,
            label: t(rawSound.track.label),
            source: t(rawSound.track.source),
          },
        }
      : rawSound
  const [readError, setReadError] = useState(false)
  const [error, setError] = useState("")
  const [preview, setPreview] = useState<Partial<Settings>>({})
  const preferences = demo ? { ...settings, ...preview } : settings
  const loading = useRef(false)
  const revision = useRef(0)
  const pending = useRef(0)
  const mounted = useRef(false)
  const queue = useRef(Promise.resolve())

  const refresh = useCallback(async () => {
    if (demo || !mounted.current || loading.current || pending.current || document.hidden) return
    const current = revision.current
    loading.current = true
    try {
      const result = await invoke<Sound>("sound", { action: "list", key: "", value: 0 })
      if (mounted.current && current === revision.current) {
        setSound(result)
        setReadError(false)
      }
    } catch {
      if (mounted.current && current === revision.current) setReadError(true)
    } finally {
      loading.current = false
      if (current !== revision.current && mounted.current && !pending.current) void refresh()
    }
  }, [demo])

  useEffect(() => {
    mounted.current = true
    void refresh()
    const timer = window.setInterval(refresh, 2500)
    document.addEventListener("visibilitychange", refresh)
    return () => {
      mounted.current = false
      revision.current++
      window.clearInterval(timer)
      document.removeEventListener("visibilitychange", refresh)
    }
  }, [refresh])

  const send: Send = async (action, key, value = 0) => {
    setError("")
    if (demo || action !== "media" || key === "toggle") {
      setSound((state) => (state ? apply(state, action, key, value) : null))
    }
    if (demo) return
    revision.current++
    pending.current++
    // Apply successive mouse/keyboard edits in order and re-read the actual
    // endpoint once, irrespective of whether the command succeeded.
    queue.current = queue.current.then(async () => {
      try {
        if (!mounted.current) return
        const ok = await invoke<unknown>("sound", { action, key, value })
        if (ok === false) throw new Error()
      } catch {
        if (mounted.current) setError(t("未能完成操作，请检查设备或播放器是否仍可用。"))
      } finally {
        pending.current--
        if (mounted.current && pending.current === 0) void refresh()
      }
    })
    return queue.current
  }
  function change(patch: Partial<Settings>) {
    if (demo) setPreview((last) => ({ ...last, ...patch }))
    else
      void save(patch)
        .then(refresh)
        .catch(() => setError(t("音频偏好保存失败，请重试。")))
  }

  const master = sound?.sessions.find((s) => s.key === "master")
  const apps = sound?.sessions.filter((s) => s.key !== "master") ?? []
  return (
    <div className="flex min-w-0 flex-col gap-4">
      {demo && <p className="text-sm text-muted">{t("演示模式中的调整只在当前页面生效。")}</p>}
      {(readError || error) && (
        <div
          role="alert"
          className="flex items-center gap-3 rounded-xl bg-danger-soft p-3 text-sm text-danger-soft-foreground"
        >
          <CircleAlert size={17} className="shrink-0" aria-hidden />
          <span className="flex-1">{readError ? t("无法读取系统音频设备。") : error}</span>
          <Button
            size="sm"
            variant="ghost"
            onPress={() => {
              setError("")
              void refresh()
            }}
          >
            <RefreshCw size={14} aria-hidden />
            {t("重新读取")}
          </Button>
        </div>
      )}
      {!sound && !readError && (
        <div className="flex items-center justify-center gap-3 py-12 text-sm text-muted">
          <Spinner size="sm" />
          {t("正在读取音频设备")}
        </div>
      )}
      {sound && (
        <>
          <div className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,17rem),1fr))] gap-4">
            <Card className="min-w-0 gap-4 p-5">
              <div className="flex items-center gap-2">
                <Headphones size={18} className="text-muted" aria-hidden />
                <Card.Title>{t("输出设备")}</Card.Title>
              </div>
              <EndpointPicker items={sound.outputs} label={t("默认输出设备")} send={send} />
              {master ? (
                <Volume session={master} send={send} />
              ) : (
                <p className="text-sm text-muted">{t("主音量暂不可用")}</p>
              )}
            </Card>
            <Card className="min-w-0 gap-4 p-5">
              <div className="flex items-center gap-2">
                <Mic size={18} className="text-muted" aria-hidden />
                <Card.Title>{t("输入设备")}</Card.Title>
              </div>
              <EndpointPicker items={sound.inputs} label={t("默认输入设备")} send={send} />
              <div className="flex min-h-8 items-center justify-between gap-2">
                {sound.mic === null ? (
                  <span className="text-sm text-muted">{t("麦克风暂不可用")}</span>
                ) : (
                  <Chip size="sm" color={sound.mic ? "default" : "success"} variant="soft">
                    {sound.mic ? t("已静音") : t("麦克风已开启")}
                  </Chip>
                )}
                <Button
                  size="sm"
                  variant="secondary"
                  isDisabled={sound.mic === null}
                  onPress={() => void send("mute", "mic")}
                >
                  {sound.mic ? <Mic size={15} aria-hidden /> : <MicOff size={15} aria-hidden />}
                  {sound.mic ? t("取消静音") : t("静音")}
                </Button>
              </div>
            </Card>
          </div>
          <Card className="gap-4 p-5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <Card.Title>{t("媒体播放")}</Card.Title>
              <Preference
                label={t("显示播放控制")}
                checked={preferences.media}
                change={(media) => change({ media })}
              />
            </div>
            {preferences.media && <Player track={sound.track} send={send} />}
          </Card>
          <Card className="gap-3 p-5">
            <div className="flex flex-wrap items-center justify-between gap-2">
              <Card.Title>{t("应用音量")}</Card.Title>
              <Preference
                label={t("记住应用音量")}
                checked={preferences.remember_volumes}
                change={(remember_volumes) => change({ remember_volumes })}
              />
            </div>
            {apps.length === 0 ? (
              <div className="flex items-center justify-center gap-2 py-6 text-sm text-muted">
                <AudioLines size={17} aria-hidden />
                {t("暂无使用音频的应用")}
              </div>
            ) : (
              <div className="divide-y divide-separator">
                {apps.map((session) => (
                  <div
                    key={session.key}
                    className="flex flex-wrap items-center gap-x-5 gap-y-1 py-3 last:pb-0"
                  >
                    <div className="flex min-w-0 flex-1 basis-36 items-center gap-2">
                      <span className="truncate text-sm font-medium" title={session.name}>
                        {session.name}
                      </span>
                      {session.muted && (
                        <span className="shrink-0 text-xs text-muted">{t("已静音")}</span>
                      )}
                    </div>
                    <div className="flex min-w-0 flex-[2] basis-60">
                      <Volume session={session} send={send} />
                    </div>
                  </div>
                ))}
              </div>
            )}
          </Card>
        </>
      )}
    </div>
  )
}
