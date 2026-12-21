import { useEffect, type ReactNode } from "react"
import { AlertDialog, Button, toast } from "@heroui/react"
import { Info } from "lucide-react"
import { t } from "./i18n"

// Render outside the scrollable page, even when the triggering action is below the fold.
export function Feedback({ message }: { message: string }) {
  useEffect(() => {
    if (!message) return
    const id = toast(<span className="block max-h-44 overflow-auto select-text wrap-anywhere text-sm leading-5">{message}</span>, {
      indicator: <Info size={18} aria-hidden />,
      timeout: 6000,
    })
    return () => { toast.close(id) }
  }, [message])
  return null
}

export function ConfirmAction({ children, title, description, accept, cancel, onConfirm, disabled }: {
  children: ReactNode
  title: string
  description?: string
  accept: string
  cancel?: string
  onConfirm: () => void
  disabled?: boolean
}) {
  return (
    <AlertDialog>
      {children}
      <AlertDialog.Backdrop>
        <AlertDialog.Container>
          <AlertDialog.Dialog className="max-w-md">
            <AlertDialog.Header>
              <AlertDialog.Heading>{title}</AlertDialog.Heading>
            </AlertDialog.Header>
            {description && <AlertDialog.Body>
              <p className="text-sm leading-6 text-muted">{description}</p>
            </AlertDialog.Body>}
            <AlertDialog.Footer>
              <Button slot="close" variant="tertiary">{cancel ?? t("取消")}</Button>
              <Button slot="close" isDisabled={disabled} onPress={onConfirm}>{accept}</Button>
            </AlertDialog.Footer>
          </AlertDialog.Dialog>
        </AlertDialog.Container>
      </AlertDialog.Backdrop>
    </AlertDialog>
  )
}
