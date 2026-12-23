import { useState } from "react"
import { Button, Input, Label, Modal, TextField } from "@heroui/react"
import { call } from "./model"
import { localizeMessage, t } from "./i18n"
import { Feedback } from "./Feedback"
import { IconPicker } from "./ProfileEditor"
export type NativeRule = {
  id: string
  name: string
  engine: string
  icon?: string | null
  baseName?: string
  enabled?: boolean
  product: string
  deleted?: boolean
  edited?: boolean
  release?: string
  issue?: number
}
const profiles = <T,>(action: string, data: unknown = {}) => call<T>("profiles", { action, data })
export function RuleDialog({ rule, close, done }: { rule: NativeRule; close: () => void; done: () => void }) {
  const [name, setName] = useState(rule.name)
  const [icon, setIcon] = useState(rule.icon ?? undefined)
  const [busy, setBusy] = useState(false)
  const [error, tell] = useState("")
  async function submit(action: string) {
    setBusy(true)
    try {
      const file = { batteryhubRule: 1, id: rule.id, engine: rule.engine, name: name.trim(), icon: icon ?? null }
      await profiles(action, { rule: rule.id, file })
      done()
    } catch (e) {
      tell(localizeMessage(e))
    } finally {
      setBusy(false)
    }
  }
  return (
    <Modal.Backdrop
      isOpen
      onOpenChange={(v) => {
        if (!v && !busy) close()
      }}
    >
      <Modal.Container scroll="inside">
        <Modal.Dialog className="sm:max-w-[510px]">
          <Modal.Header>
            <Modal.Heading>
              {t("编辑")} · {t("设备库规则")}
            </Modal.Heading>
          </Modal.Header>
          <Modal.Body className="flex flex-col gap-4">
            <p dir="ltr" className="text-sm text-muted wrap-anywhere">
              {rule.product} · {rule.engine}
            </p>
            <TextField value={name} onChange={setName} isDisabled={busy} maxLength={96}>
              <Label>{t("设备名称")}</Label>
              <Input />
            </TextField>
            <IconPicker value={icon} kind="other" change={setIcon} disabled={busy} />
            <p className="text-xs leading-5 text-muted">{t("此规则使用内置协议，修改仅在本机生效。")}</p>
            <Feedback message={error} />
          </Modal.Body>
          <Modal.Footer className="flex-wrap">
            {rule.edited && (
              <Button
                className="me-auto"
                variant="ghost"
                isDisabled={busy}
                onPress={() => void submit("ruleReset")}
              >
                {t("恢复默认")}
              </Button>
            )}
            <Button variant="secondary" isDisabled={busy} onPress={close}>
              {t("取消")}
            </Button>
            <Button isDisabled={busy || !name.trim()} onPress={() => void submit("ruleEdit")}>
              {t("保存")}
            </Button>
          </Modal.Footer>
        </Modal.Dialog>
      </Modal.Container>
    </Modal.Backdrop>
  )
}
