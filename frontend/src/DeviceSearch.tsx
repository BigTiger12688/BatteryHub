import { SearchField } from "@heroui/react"
import { t } from "./i18n"

export function DeviceSearch({ value, onChange, autoFocus }: {
  value?: string; onChange?: (s: string) => void; autoFocus?: boolean
}) {
  return <SearchField aria-label={t("搜索设备")} value={value} onChange={onChange} autoFocus={autoFocus}>
    <SearchField.Group>
      <SearchField.SearchIcon />
      <SearchField.Input placeholder={t("搜索设备")} />
      <SearchField.ClearButton />
    </SearchField.Group>
  </SearchField>
}
