import { useEffect, useRef, useState } from "react"
import { AlertDialog, Button, Tooltip, toast } from "@heroui/react"
import { Download, Upload } from "lucide-react"
import { call } from "./model"
import { mediaMessage, refreshStudioMedia } from "./StudioMedia"
import { t } from "./i18n"
import { decodeStyle, encodeStyle } from "./styleDocument"

type Props<T> = {
  kind: string
  data: unknown
  parse: (input: unknown) => T
  validate?: (value:T) => Promise<void>
  apply: (value: T) => Promise<void> | void
  disabled?: boolean
  editor?: boolean
  compact?: boolean
}

export function StyleFiles<T>({ kind, data, parse, validate, apply, editor, compact = editor, disabled }: Props<T>) {
  const [busy, setBusy] = useState<"import"|"export">()
  const [pending, confirm] = useState<ReturnType<typeof decodeStyle<T>>>()
  const active = useRef(true)
  useEffect(() => {
    active.current = true
    return () => { active.current = false }
  }, [])
  const invalid = () => toast.danger(t("样式文件无效或不适用于当前页面。"))
  const failed = (e:unknown) => String(e).includes("design_invalid") ? invalid() :
    toast.danger(t("未能读取或保存样式文件，请检查文件和素材。"))

  async function restore(input: ReturnType<typeof decodeStyle<T>>) {
    setBusy("import")
    try {
      await call<void>("import_design_assets", input.assets)
      if (!active.current) return
      if (input.assets.media.length) refreshStudioMedia(input.assets.media)
      if (validate) {
        try { await validate(input.data) }
        catch (e) {
          if (active.current) toast.danger(mediaMessage(e))
          return
        }
        if (!active.current) return
      }
      await apply(input.data)
      toast.success(t(editor ? "已载入编辑器，保存后生效。" : "样式已导入"))
    } catch(e) { failed(e) }
    finally { setBusy(undefined) }
  }

  async function run(action:"import"|"export") {
    if (disabled || busy || pending) return
    setBusy(action)
    try {
      if (action === "export") {
        const file = encodeStyle(kind,data,parse)
        if (await call<boolean>("export_design_file",file)) toast.success(t("样式已导出"))
      } else {
        const json = await call<string|null>("pick_design_file")
        if (!json || !active.current) return
        let input
        try { input = decodeStyle(kind,json,parse) }
        catch { invalid(); return }
        // Editors have an undo stack. A settings page writes through immediately
        // and needs confirmation before installing even the embedded media.
        if (editor) await restore(input)
        else confirm(input)
      }
    } catch(e) { failed(e) }
    finally { setBusy(undefined) }
  }
  return <div className="flex flex-wrap items-center justify-end gap-1" data-style-files={kind}>
    {(["import","export"] as const).map(action=>{
      const label = t(action==="import" ? "导入样式" : "导出样式")
      const Icon = action==="import" ? Upload : Download
      const button = <Button key={action} size="sm" variant="secondary" isIconOnly={compact} aria-label={label}
        isPending={busy===action} isDisabled={disabled || !!busy || !!pending} onPress={()=>void run(action)}>
        <Icon size={15} aria-hidden />{!compact && label}
      </Button>
      return compact ? <Tooltip key={action} delay={350}>{button}<Tooltip.Content>{label}</Tooltip.Content></Tooltip> : button
    })}
    {pending && <AlertDialog.Backdrop isOpen onOpenChange={open=>{if(!open)confirm(undefined)}}>
      <AlertDialog.Container>
        <AlertDialog.Dialog className="max-w-md">
          <AlertDialog.Header><AlertDialog.Heading>{t("应用导入的样式？")}</AlertDialog.Heading></AlertDialog.Header>
          <AlertDialog.Body><p>{t("仅替换当前页面的样式设置。")}</p></AlertDialog.Body>
          <AlertDialog.Footer>
            <Button slot="close" variant="tertiary">{t("取消")}</Button>
            <Button isDisabled={disabled} onPress={()=>{confirm(undefined);void restore(pending)}}>{t("导入样式")}</Button>
          </AlertDialog.Footer>
        </AlertDialog.Dialog>
      </AlertDialog.Container>
    </AlertDialog.Backdrop>}
  </div>
}
