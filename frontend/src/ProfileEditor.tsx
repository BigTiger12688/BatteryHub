import { useState } from "react"
import { Button, Input, Label, Modal, TextField } from "@heroui/react"
import { Battery, Laptop, Tablet, Pencil, SlidersHorizontal } from "lucide-react"
import { localizeMessage, t } from "./i18n"
import { deviceKinds } from "./PartsPicker"
import { deviceSymbol } from "./deviceSymbols"
import { PixelDevice } from "./PixelMark"
import { type PowerPolicy, type Profile } from "./multiProfile"
import { PowerEditor } from "./Energy"

function icons() {
  return [
    ...deviceKinds().filter(([key]) => key !== "other"),
    ["laptop", t("笔记本"), Laptop],
    ["tablet", t("平板"), Tablet],
    ["battery", t("电池"), Battery],
  ] as const
}

export function RuleIcon({ profile }: { profile: Pick<Profile,"kind"|"icon"> }) {
  const Icon = icons().find(([key]) => key === (profile.icon ?? profile.kind))?.[2] ?? Battery
  return <span className="grid size-10 shrink-0 place-items-center rounded-xl bg-surface-secondary">
    <Icon size={21} strokeWidth={1.75} aria-hidden />
  </span>
}

export function IconPicker({ value, kind, change, disabled, layer = false, pixel, setPixel }: {
  value?: string; kind: string; change: (icon?: string) => void; disabled: boolean; layer?: boolean
  pixel?: boolean; setPixel?: (v: boolean) => void
}) {
  const available = icons()
  const fallback = deviceSymbol(kind) ?? "battery"
  const Auto = available.find(([key]) => key === fallback)?.[2] ?? Battery
  const selected = value ?? (layer ? undefined : fallback)
  const symbol = deviceSymbol(selected) ?? fallback
  const SelectedIcon = available.find(([key]) => key === symbol)?.[2] ?? Auto
  return <fieldset className="rule-icon-picker min-w-0">
    <legend className="mb-2 text-sm font-medium">{t("设备图标")}</legend>
    {setPixel && <div className="grid grid-cols-2 gap-1 mb-2" role="group" aria-label={t("图案风格")}>
      <Button size="sm" variant={!pixel ? "secondary" : "ghost"} aria-pressed={!pixel} isDisabled={disabled} onPress={() => setPixel(false)}>
        <SelectedIcon size={16} aria-hidden />{t("线条")}
      </Button>
      <Button size="sm" variant={pixel ? "secondary" : "ghost"} aria-pressed={!!pixel} isDisabled={disabled} onPress={() => setPixel(true)}>
        <PixelDevice kind={symbol} size={16} tinted />{t("像素")}
      </Button>
    </div>}
    {layer && <Button size="sm" className="mb-1 w-full" variant={!value ? "primary" : "secondary"}
      aria-pressed={!value} isDisabled={disabled} onPress={() => change(undefined)}>
      {pixel ? <PixelDevice kind={fallback} size={16} tinted /> : <Auto size={16} aria-hidden />}{t("跟随设备")}
    </Button>}
    <div className="rule-icons">
      {available.map(([key, label, Icon]) => (
        <Button key={key} type="button" isIconOnly size="sm" variant={selected === key ? "primary" : "secondary"}
          aria-label={label} aria-pressed={selected === key} isDisabled={disabled}
          onPress={() => change(!layer && key === fallback ? undefined : key)}>
          <span title={label}>{pixel ? <PixelDevice kind={deviceSymbol(key) ?? "battery"} size={18} tinted />
            : <Icon size={18} strokeWidth={1.75} aria-hidden />}</span>
        </Button>
      ))}
    </div>
  </fieldset>
}

import {CalibrationEditor, type Calibration} from "./Calibration"
type Settings = { powerPolicy?: PowerPolicy; calibration: Calibration|null; original: Profile; name: string; icon: string | null; intervalSec: number; parts: string[] }
type Props = {
  profile: Profile; disabled: boolean
  onSave: (settings: Settings) => Promise<void>
  advanced?: () => void
}

export function ProfileEditor(props: Props) {
  const [original, open] = useState<Profile>()
  return <>
    <Button data-rule-action="edit" size="sm" variant="secondary" isDisabled={props.disabled} onPress={() => open(props.profile)}>
      <Pencil size={14} aria-hidden />{t("编辑")}
    </Button>
    {original && <Editor {...props} profile={original} close={() => open(undefined)} />}
  </>
}

function Editor({ profile, onSave, disabled, advanced, close }: Props & {close: () => void}) {
  const src = profile.source
  const hex = (n: number, width = 4) => n.toString(16).toUpperCase().padStart(width, "0")
  const [name, rename] = useState(profile.name)
  const [powerPolicy, setPowerPolicy] = useState(profile.powerPolicy)
  const [calibration,setCalibration]=useState(profile.calibration)
  const [icon, choose] = useState(profile.icon)
  const [interval, setInterval] = useState(String(profile.intervalSec))
  const [parts, setParts] = useState(() => profile.source.batteries?.map(p => p.name) ?? [])
  const [busy, setBusy] = useState(false)
  const [error, show] = useState("")
  const trimmed = parts.map(p => p.trim())
  const invalidParts = trimmed.some(p => !p || Array.from(p).length > 24) ||
    new Set(trimmed.map(p => p.toLowerCase())).size !== parts.length
  const invalidInterval = !/^\d{1,4}$/.test(interval) || +interval < 3 || +interval > 3600
  const invalidName = !name.trim() || Array.from(name.trim()).length > 64
  const dirty = JSON.stringify(powerPolicy) !== JSON.stringify(profile.powerPolicy) ||
    JSON.stringify(calibration)!==JSON.stringify(profile.calibration) || name !== profile.name || icon !== profile.icon || +interval !== profile.intervalSec ||
    parts.some((p,i) => p !== profile.source.batteries?.[i].name)
  async function save() {
    if (busy || disabled || invalidName || invalidInterval || invalidParts) return
    setBusy(true)
    try {
      await onSave({ original: profile, powerPolicy, calibration:calibration??null, name: name.trim(), icon: icon ?? null, intervalSec: +interval, parts: trimmed })
      close()
    } catch (e) {
      show(localizeMessage(e))
      setBusy(false)
    }
  }
  return <Modal.Backdrop isOpen onOpenChange={v => { if (!v && !busy) close() }}>
    <Modal.Container scroll="inside">
      <Modal.Dialog className="sm:max-w-[520px]" dir="auto">
        <Modal.Header><Modal.Heading>{t("编辑")} · {t("个人规则")}</Modal.Heading></Modal.Header>
        <Modal.Body className="flex flex-col gap-4">
          <p dir="ltr" className="font-mono text-xs text-muted">
            VID:PID {hex(src.vid)}:{hex(src.pid)} · Usage {hex(src.usagePage)}:{hex(src.usage)} · ID {hex(src.reportId, 2)}
          </p>
          <TextField value={name} onChange={rename} isDisabled={busy} isInvalid={invalidName}>
            <Label>{t("设备名称")}</Label><Input autoFocus />
          </TextField>
          <IconPicker kind={profile.kind} value={icon} change={choose} disabled={busy} />
          <CalibrationEditor value={calibration} change={setCalibration} disabled={busy}/>
          {!!parts.length && <fieldset className="min-w-0">
            <legend className="mb-2 text-sm font-medium">{t("部件名称")}</legend>
            <div className="grid grid-cols-[repeat(auto-fit,minmax(min(100%,190px),1fr))] gap-2">
              {parts.map((p,i) => <TextField key={i} aria-label={t("部件名称")+" "+(i+1)} value={p}
                isDisabled={busy} onChange={v => setParts(prev => prev.map((s,j) => j === i ? v : s))}>
                <Input placeholder={profile.source.batteries?.[i].name} />
              </TextField>)}
            </div>
          </fieldset>}
          <TextField value={interval} onChange={setInterval} isDisabled={busy} isInvalid={invalidInterval}>
            <Label>{t("读取间隔（秒）")}</Label><Input inputMode="numeric" />
          </TextField>
          <p className="text-xs leading-5 text-muted">{t("范围为 3 至 3600 秒。间隔越长，唤醒设备的次数越少。")}</p>
          <PowerEditor value={powerPolicy} change={setPowerPolicy} disabled={busy || disabled} />
          {(invalidName || invalidParts || invalidInterval || error) && <p role="alert" className="text-sm">
            {invalidName ? t("请填写设备名称")+" (1–64)" : invalidParts ? t("部件名称需为 1 至 24 个字符，不能含控制字符或重复") :
              invalidInterval ? t("读取间隔须为 3 至 3600 秒。") : error}
          </p>}
        </Modal.Body>
        <Modal.Footer className="flex-wrap">
          {advanced && <Button className="me-auto" variant="ghost" isDisabled={busy || dirty} onPress={() => { close(); advanced() }}>
            <SlidersHorizontal size={15} aria-hidden />{t("高级设置")}
          </Button>}
          <Button variant="tertiary" isDisabled={busy} onPress={close}>{t("取消")}</Button>
          <Button onPress={() => void save()} isDisabled={!dirty || disabled || busy || invalidName || invalidParts || invalidInterval}>
            {t("保存")}
          </Button>
        </Modal.Footer>
      </Modal.Dialog>
    </Modal.Container>
  </Modal.Backdrop>
}
