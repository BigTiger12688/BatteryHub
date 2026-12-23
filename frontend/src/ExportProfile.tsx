import { Button } from "@heroui/react"
import { Download } from "lucide-react"
import { useState } from "react"
import { Feedback } from "./Feedback"
import { localizeMessage, t } from "./i18n"
import { call } from "./model"

// Read editor state at click time. A saved record only needs its ID.
export function ExportProfile({ source, disabled }: {
  source: () => { rule: string } | { id: string } | { profile: unknown }
  disabled?: boolean
}) {
  const [saving, setSaving] = useState(false)
  const [message, setMessage] = useState("")
  async function save() {
    setSaving(true)
    setMessage("")
    try {
      const saved = await call<boolean | null>("profiles", { action: "exportFile", data: source() })
      if (saved) setMessage(t("已导出配置文件"))
    } catch (error) {
      setMessage(localizeMessage(error))
    } finally {
      setSaving(false)
    }
  }
  return <>
    <Button data-rule-action="export" type="button" size="sm" variant="secondary" isDisabled={disabled || saving} onPress={() => void save()}>
      <Download size={15} aria-hidden />{t("导出配置文件")}
    </Button>
    <Feedback message={message} />
  </>
}
