import { Button, ColorSwatch, Input, ListBox, Select } from "@heroui/react"
import { Check } from "lucide-react"
import { useState } from "react"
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
