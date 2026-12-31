import { Button, ColorSwatch, Input, ListBox, Select } from "@heroui/react"
import { Check } from "lucide-react"
import { useState } from "react"
import { useSwatch } from "./usePendingAppearance"
import { t } from "./i18n"

// Save only the selected RGB value. Browsing a palette never edits the design.
const palettes = [
  ["常用色", ["#22c55e", "#34d4cf", "#58a6ff", "#9470ff", "#f472b6", "#ffb74d", "#f7f7f7"]],
  ["国风", ["#a52c35", "#d35039", "#dda844", "#96af81", "#208477", "#27678a", "#333c52"]],
  ["莫兰迪", ["#bd9295", "#cfab96", "#bbae92", "#8d9e92", "#749394", "#7e8da7", "#9586a0"]],
  ["马卡龙", ["#f795b8", "#ffa681", "#fbd572", "#a5db84", "#62d9c9", "#84baff", "#c4a0f8"]],
  ["穆夏", ["#78444a", "#b76046", "#d19455", "#d6ba79", "#98a166", "#54817b", "#5f5571"]],
  ["宫崎骏", ["#226ca5", "#44acde", "#82d5df", "#4caa70", "#99c651", "#ffc34e", "#e76752"]],
  ["浮世绘", ["#213d63", "#336da0", "#559f9f", "#8f9766", "#d8aa5b", "#cd5841", "#803751"]],
] as const

type Props = {
  label: string; color: string; disabled?: boolean; active?: boolean
  paint: (value: string, now?: boolean) => void
  flush?: () => void
  pickerLabel?: string
  immediate?: boolean
}

export function IconPalette({label, color, disabled, active = true, paint, flush, immediate, pickerLabel}: Props) {
  const value = color.toLowerCase()
  const [browse, setBrowse] = useState<{index: number; value: string}>()
  const [typing, setTyping] = useState<string>()
  const index = browse?.value === value ? browse.index : Math.max(0, palettes.findIndex(([, tones]) => tones.some(c => c === value)))
  const [name, tones] = palettes[index]
  function commit() {
    const hex = typing?.trim().replace(/^#/, "").toLowerCase()
    setTyping(undefined)
    // Entering the stored color explicitly can switch a classic or image face to color.
    if (hex && /^[0-9a-f]{6}$/.test(hex) && (!active || "#" + hex !== value)) {
      setBrowse(undefined)
      paint("#" + hex, true)
    }
  }
  return <div className="icon-palette">
    <div className="display-field">
      <span>{label}</span>
      <div className="icon-custom-color">
        <label title={t("自定义颜色")}>
          {t("自定义")}<ColorSwatch color={value} aria-hidden />
          <Input type="color" aria-label={pickerLabel ?? t("自定义颜色")} value={value} disabled={disabled}
            onChange={e => {setBrowse(undefined); paint(e.target.value, immediate)}} onBlur={flush} />
        </label>
        <Input type="text" aria-label={label + " · HEX"} value={typing ?? color.toUpperCase()} disabled={disabled}
          dir="ltr" autoComplete="off" spellCheck={false} onFocus={e => e.target.select()}
          onChange={e => setTyping(e.target.value)} onBlur={commit}
          onKeyDown={e => {
            if (e.key === "Enter" || e.key === "Escape") {
              e.preventDefault()
              e.stopPropagation()
              if (e.key === "Escape") setTyping(undefined)
              else e.currentTarget.blur()
            }
          }} />
      </div>
    </div>
    <div className="icon-palette-row">
      <Select aria-label={t("色系")} isDisabled={disabled} value={name} className="min-w-0"
        onChange={id => {
          const i = palettes.findIndex(([key]) => key === id)
          if (i >= 0) setBrowse({ index:i, value })
        }}>
        <Select.Trigger className="w-full min-w-0">
          <Select.Value className="truncate">{t(name)}</Select.Value><Select.Indicator />
        </Select.Trigger>
        <Select.Popover className="icon-palette-menu">
          <ListBox>
            {palettes.map(([key, colors]) => <ListBox.Item key={key} id={key} textValue={t(key)}>
              <span className="min-w-0 break-words">{t(key)}</span>
              <span aria-hidden className="palette-strip">{colors.map(c => <i key={c} style={{background:c}} />)}</span>
              <ListBox.ItemIndicator />
            </ListBox.Item>)}
          </ListBox>
        </Select.Popover>
      </Select>
      <div className="tray-swatches" role="group" aria-label={pickerLabel ? label + " · " + t(name) : label}>
        {tones.map(c => {
          const chosen = active && value === c
          const [r,g,b] = [1,3,5].map(i=>parseInt(c.slice(i,i+2),16))
          return <Button key={c} type="button" variant="ghost" isIconOnly isDisabled={disabled} aria-label={c}
            aria-pressed={chosen} style={{background:c}} onPress={() => paint(c,true)}>
            <span title={c.toUpperCase()} className="grid size-full place-items-center">
              {chosen && <Check size={15} color={r*.299+g*.587+b*.114 > 148 ? "#14181b" : "#fff"} strokeWidth={3} />}
            </span>
          </Button>
        })}
      </div>
    </div>
  </div>
}

export type Foregrounds = {
  symbolColor?: string | null
  digitColor?: string | null
  showDigits?: boolean
  inheritedSymbol?: boolean
  inheritedDigits?: boolean
  setSymbol: (ink: string | null) => void
  setDigits: (ink: string | null) => void
}

type Part = "base" | "symbol" | "digits"

// Keep one color editor, with independent swatches for the visible parts.
// The original accent still controls the meter or the number plate.
export function PresetPalette({ symbolColor, digitColor, showDigits, inheritedSymbol, inheritedDigits, setSymbol, setDigits, style, light, ...base }:
    Props & Foregrounds & {style: string; light: boolean}) {
  const [part, select] = useState<Part>("base")
  const parts: Part[] = ["base"]
  if (style === "halo" || style === "device" || style === "inline") parts.push("symbol")
  if (style === "number" || showDigits) parts.push("digits")
  const selected = parts.includes(part) ? part : parts[0]
  const labels = {base:style === "number" ? t("背景颜色") : base.label, symbol:t("图标颜色"), digits:t("数字颜色")}
  const colors = {base:base.color, symbol:symbolColor, digits:digitColor}
  const rgb = [1,3,5].map(i => parseInt(base.color.slice(i,i+2),16) / 255)
  const [r,g,b] = rgb.map(v => v <= .04045 ? v / 12.92 : ((v + .055) / 1.055) ** 2.4)
  const lightSurface = style === "number" ? .2126*r + .7152*g + .0722*b >= .19 : light
  const automatic = style === "number" ? (lightSurface ? "#0f1520" : "#fcfdff")
    : selected === "digits" ? (light ? "#19212d" : "#f8faff") : (light ? "#141921" : "#fafbfe")
  const inherited = selected === "digits" ? inheritedDigits : inheritedSymbol
  const reset = selected === "digits" ? setDigits : setSymbol
  const value = colors[selected]
  const [color, paint, flush] = useSwatch(value ?? automatic, reset)
  const label = labels[selected]
  return <div className="grid min-w-0 gap-2">
    {parts.length > 1 && <div className="preset-parts" role="group" aria-label={t("自定义颜色")}>
      {parts.map(key => <Button key={key} size="sm" variant={selected === key ? "secondary" : "ghost"}
        aria-label={labels[key]} aria-pressed={selected === key} isDisabled={base.disabled} onPress={() => select(key)}>
        {colors[key] ? <ColorSwatch color={colors[key]!} aria-hidden /> : <span className="preset-auto" aria-hidden />}
        {labels[key]}
      </Button>)}
    </div>}
    {selected === "base" ? <IconPalette {...base} label={label} /> : <>
      <IconPalette key={selected} label={label} color={color} paint={paint} flush={flush}
        active={!!value} disabled={base.disabled} immediate={base.immediate} />
      <Button className="justify-self-start" size="sm" variant="ghost" isDisabled={base.disabled || !value || inherited}
        onPress={() => reset(null)}>{t(inherited ? "跟随通用" : "恢复自动")}</Button>
    </>}
  </div>
}
