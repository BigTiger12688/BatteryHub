import type { FileRule, Frame, NativeRule } from "./RuleDialog"
import type { Profile, MultiLayout } from "./multiProfile"
import { t } from "./i18n"

// A draft is not executable until it has passed the normal Profile checks,
// a one-shot read and an explicit enable. Keep alternative reply formats
// separate: only named fields describe simultaneous batteries.
function flag(tests: number[][] | undefined, shift: number) {
  if (tests?.length !== 1) return undefined
  const [i, lo, hi = lo, mask = 255] = tests[0]
  if (lo === 1 && hi === 1) return { offset: i + shift, mask: 1 }
  if (lo === 0 && hi === 0) return { offset: i + shift, mask, inverted: true }
  if ((lo === 1 && hi >= mask) || (lo === mask && hi === lo)) return { offset: i + shift, mask }
  return undefined
}
function battery(frame: Frame, shift: number, i: number): MultiLayout["batteries"][number] {
  return {
    name: frame.label ?? t("电池") + " " + (i + 1),
    offset: frame.percent + shift,
    mask: frame.mask,
    min: 0,
    max: Math.min(100, frame.mask),
    voltage: frame.voltage && Math.abs(frame.voltage[1]-frame.voltage[0])===1
      ? {offset:Math.min(...frame.voltage)+shift,bigEndian:frame.voltage[0]<frame.voltage[1]} : undefined,
    low: flag(frame.low,shift),
    full: flag(frame.full,shift),
    online: flag(frame.online, shift),
    charge: flag(frame.charging, shift),
    mute: flag(frame.muted, shift),
  }
}
export function libraryDraft(
  rule: NativeRule,
  file: FileRule,
  key: string | undefined,
  name: string,
  icon?: string | null,
): Profile {
  const [vid, pid] = rule.id.split(":").map((s) => parseInt(s, 16))
  const template = key ? file.templates[key] : undefined
  const spec = template?.transport
  const [usagePage, usage] = (template?.collection ?? "0000:0000").split(":").map((s) => parseInt(s, 16))
  const frame = template?.frames[0]
  const shift = spec?.shift ?? (template?.request[0] === 0 ? 1 : 0)
  const header = frame?.when.find((v) => v[0] === 0 && v.length === 2)
  const reportId = spec?.id ?? (shift ? 0 : (header?.[1] ?? 0))
  const prefix: number[] = []
  for (let i = 1 - shift; i < (frame?.percent ?? 0) && prefix.length < 16; i++) {
    const test = frame?.when.find((v) => v[0] === i && v.length === 2)
    if (!test) {
      // A range is not a constant. Start with a single valid reply variant for review.
      const range = frame?.when.find((v) => v[0] === i && v.length === 3)
      if (!prefix.length && range) prefix.push(range[1])
      break
    }
    prefix.push(test[1])
  }
  const bytes = template?.request.slice() ?? []
  while (bytes.length && bytes.length < (spec?.output ?? 0)) bytes.push(0)
  const charge = spec?.chargeReport ? file.templates[spec.chargeReport] : undefined
  const chargeSpec = charge?.transport
  const flagField = charge?.frames[0]
  if (spec?.echoEnd && bytes.length) prefix.push(...bytes.slice(prefix.length + 1, spec.echoEnd))
  const linked =
    charge && chargeSpec && flagField && chargeSpec.echoEnd && charge.frames[0].when[0]?.[0] === 1
      ? {
          type: chargeSpec.type,
          reportId: chargeSpec.id,
          length: chargeSpec.length,
          prefix: [charge.frames[0].when[0][1], ...charge.request.slice(2, chargeSpec.echoEnd)],
          query: { type: "feature" as const, bytes: charge.request.slice(), timeoutMs: 500 },
        }
      : undefined
  const configured = template?.frames.filter((f) => f.label)
  const parts = configured?.length ? configured : frame ? [frame] : []
  const kind = rule.defaultIcon ?? "other"
  const batteries = parts.map((part, i) => battery(part, shift, i))
  if (batteries[0] && linked && flagField) {
    batteries[0].max = file.config.rawMax ?? 100
    batteries[0].charge = {
      report: 1,
      offset: flagField.percent,
      mask: 1,
      inverted: file.config.chargingValue === 0,
    }
  }
  return {
    powerPolicy: file.powerPolicy,
    calibration: file.config.calibration || (file.source as {curve?:number[]})?.curve
      ? {curve:(file.source as {curve?:number[]})?.curve??undefined, ...file.config.calibration} : undefined,
    name: name.slice(0, 64),
    kind: ["mouse", "keyboard", "headset", "gamepad", "microphone", "speaker", "phone"].includes(kind)
      ? kind
      : "other",
    icon: icon ?? undefined,
    intervalSec: Math.max(3, file.config.intervalSec ?? 60),
    source: {
      libraryRule: rule.id,
      vid,
      pid,
      usagePage,
      usage,
      ...(rule.engine === "Scheduled" ? { connection: "2.4g" as const } : {}),
      type: spec?.type ?? "input",
      reportId,
      length: spec?.length ?? (frame?.exact ? frame.length + shift : 0),
      prefix,
      ...(bytes.length
        ? {
            query: {
              type: spec?.type === "feature" ? "feature" : "output",
              bytes,
              timeoutMs: Math.min(1000, Math.max(100, file.config.timeoutMs ?? (linked ? 500 : 750))),
            },
          }
        : {}),
      ...(linked ? { reports: [linked] } : {}),
      batteries,
    },
  }
}
