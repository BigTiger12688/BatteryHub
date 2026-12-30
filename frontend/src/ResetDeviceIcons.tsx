import { useState } from "react"
import { Button } from "@heroui/react"
import { RotateCcw } from "lucide-react"
import { ConfirmAction, Feedback } from "./Feedback"
import { localizeMessage, t } from "./i18n"

export function ResetDeviceIcons({ dock, count, reset }: {
  dock?: boolean
  count: number
  reset: () => Promise<void>
}) {
  const [saving, setSaving] = useState(false)
  const [error, setError] = useState("")
  const label = t("恢复默认样式")
  const disabled = saving || !count
  async function apply() {
    if (disabled) return
    setSaving(true)
    setError("")
    try {
      await reset()
    } catch (e) {
      setError(localizeMessage(e))
    } finally {
      setSaving(false)
    }
  }
  return <>
    <ConfirmAction title={t(dock ? "任务栏图标" : "系统托盘图标") + " · " + label + " (" + count + ")"}
      description={t(dock ? "所有设备的任务栏图标将恢复默认样式，位置保持不变。" : "所有设备的独立托盘设计将被清除，重新跟随当前通用样式。")}
      accept={label} onConfirm={apply} disabled={disabled}>
      <Button variant="tertiary" isDisabled={disabled}
        className={"h-auto min-h-9 whitespace-normal py-2 max-w-full " + (dock ? "" : "w-full")}>
        <RotateCcw size={15} aria-hidden />{label}
      </Button>
    </ConfirmAction>
    <Feedback message={error} />
  </>
}
