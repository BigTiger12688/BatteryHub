import { Description, ListBox, Select } from "@heroui/react"
import type { ReactNode } from "react"
export function RuleChoice({
  label,
  value,
  options,
  description,
  change,
  disabled = false,
}: {
  label: string
  value: string
  options: [string, string][]
  description?: ReactNode
  change: (v: string) => void
  disabled?: boolean
}) {
  return (
    <Select
      aria-label={label}
      className="min-w-0"
      value={value}
      isDisabled={disabled}
      onChange={(v) => {
        if (typeof v === "string") change(v)
      }}
    >
      <Select.Trigger className="min-w-0 shadow-none border border-separator">
        <Select.Value className="min-w-0 truncate" />
        <Select.Indicator />
      </Select.Trigger>
      <Select.Popover className="max-h-64">
        <ListBox>
          {options.map(([id, title]) => (
            <ListBox.Item key={id} id={id} textValue={title}>
              {title}
              <ListBox.ItemIndicator />
            </ListBox.Item>
          ))}
        </ListBox>
      </Select.Popover>
      {description && <Description className="ps-0 leading-5">{description}</Description>}
    </Select>
  )
}
