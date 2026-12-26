import { useState } from "react"
import { Button, ComboBox, Input, Label, ListBox, ListLayout, Virtualizer } from "@heroui/react"
import { t } from "./i18n"
import { fontLength, fontName, fontStyle } from "./StudioFonts"
import { useStudioFonts } from "./useStudioFonts"
import "./StudioFontPicker.css"

const listOptions = { rowHeight: 36 }

export function StudioFontPicker({ value, reset = "", change }: {
  value?: string; reset?: string; change: (font: string) => void
}) {
  const { choices, faces } = useStudioFonts(true)
  // A search query isn't a sequence of design edits. Only commit a choice
  // or a finished family name, so undo never restores half a word.
  const [query, setQuery] = useState<string>()
  const shown = query ?? value ?? ""
  function commit(raw = shown) {
    setQuery(undefined)
    const font = raw.trim() ? fontName(raw) : reset
    if (font != null && font !== (value ?? "")) change(font)
  }
  return <div className="studio-fonts" onKeyDownCapture={e => {
    if (!(e.target instanceof HTMLInputElement) || e.nativeEvent.isComposing) return
    if (e.key === "Escape") setQuery(undefined)
    if (e.key === "Enter" && !e.target.getAttribute("aria-activedescendant")) commit()
  }}>
    {/* WebView2 may deliver the accepted family as a second input event.
        Don't reopen suggestions when reflecting an already committed value. */}
    <ComboBox fullWidth allowsCustomValue menuTrigger={query == null ? "manual" : "input"} defaultItems={choices}
      inputValue={shown} value={value || null} onInputChange={setQuery}
      onChange={key => { if (key != null) commit(String(key)) }}
      onBlur={() => { if (query != null) commit() }}>
      <Label>{t("字体")}</Label>
      <ComboBox.InputGroup>
        <Input placeholder={t("系统默认")} maxLength={fontLength} spellCheck={false}
          onFocus={e => e.currentTarget.select()} />
        <ComboBox.Trigger />
      </ComboBox.InputGroup>
      <ComboBox.Popover className="studio-font-list">
        <Virtualizer layout={ListLayout} layoutOptions={listOptions}>
          <ListBox<{ name: string }>>
            {({name}) => <ListBox.Item id={name} textValue={name} aria-label={name}>
              <span className="truncate" title={name}>{name}</span>
              <span aria-hidden className="studio-type-sample" style={fontStyle(faces, name)}>Aa 76</span>
            </ListBox.Item>}
          </ListBox>
        </Virtualizer>
      </ComboBox.Popover>
    </ComboBox>
    <Button variant="ghost" size="sm" className="studio-font-reset" isDisabled={(value || "") === reset}
      onPress={() => commit(reset)}>{t("恢复默认字体")}</Button>
  </div>
}
