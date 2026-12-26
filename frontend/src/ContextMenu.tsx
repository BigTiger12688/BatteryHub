import { useContext, useEffect, useEffectEvent, useLayoutEffect, useRef, useState } from "react"
import { createPortal } from "react-dom"
import { AlertDialog, Button, Input, Modal } from "@heroui/react"
import {
  Activity, Bell, BellOff, ChartNoAxesCombined, Clipboard, Copy, Download, Eye, EyeOff,
  Info, PencilLine, PencilRuler, Pin, PinOff, Plus, RefreshCw, Scissors, Settings, Share2,
  TextSelect, Trash2, Undo2, type LucideIcon,
} from "lucide-react"
import { t, localizeMessage } from "./i18n"
import { action, call, type Device, type Snapshot, type Preference } from "./model"
import { deviceIcon } from "./Devices"
import { PixelContext, PixelDevice } from "./PixelMark"
import { deviceSymbol, type DeviceSymbol } from "./deviceSymbols"
import { formatReading } from "./reading"
import { copy } from "./clipboard"
import "./context-menu.css"

type Props = {
  snap: Snapshot
  busy: boolean
  refresh: () => void
  analyze: (key: string) => void
  inspect: (key: string) => void
  history: (key: string) => void
  route: (page: string) => void
  notify: (message: string) => void
}
type Item = {
  label: string
  icon: LucideIcon
  shortcut?: string
  disabled?: boolean
  run: () => void | Promise<void>
}
type Items = (Item | null)[]
type Target = {
  x: number
  y: number
  keyboard: boolean
  owner: HTMLElement
  host: HTMLElement
  title?: string
  symbol?: LucideIcon
  pixelSymbol?: DeviceSymbol
  items: Items
}
type Field = HTMLInputElement | HTMLTextAreaElement

function textItems(field: Field): Items {
  field.focus({ preventScroll: true })
  const start = field.selectionStart, end = field.selectionEnd
  const selected = start !== null && end !== null && end > start
  const secret = field.type === "password"
  const restore = () => {
    field.focus({ preventScroll: true })
    if (start != null && end != null) field.setSelectionRange(start, end)
  }
  function edit(command: string, value?: string) {
    restore()
    // Chromium's editing commands preserve native undo and emit the input
    // event needed by controlled React fields. Never write to field.value.
    return document.execCommand(command, false, value)
  }
  const items: Items = []
  if (!field.readOnly) {
    items.push({ label: t("撤销"), icon: Undo2, shortcut: "Ctrl+Z",
      disabled: !document.queryCommandEnabled("undo"), run: () => { edit("undo") } }, null)
    if (!secret) items.push({ label: t("剪切"), icon: Scissors, shortcut: "Ctrl+X",
      disabled: !selected, run: () => { edit("cut") } })
  }
  if (!secret) items.push({ label: t("复制"), icon: Copy, shortcut: "Ctrl+C",
    disabled: !selected, run: () => { edit("copy") } })
  if (!field.readOnly) items.push({ label: t("粘贴"), icon: Clipboard, shortcut: "Ctrl+V",
    run: async () => {
      const value = field.value
      try {
        const text = await navigator.clipboard.readText()
        if (!text || !field.isConnected || field.value !== value) return
        if (edit("insertText", text)) return
      } catch { /* WebView2 may deny clipboard read permission. */ }
      restore()
      throw Error(t("请按 Ctrl+V 粘贴。"))
    } })
  if (items.length) items.push(null)
  items.push({ label: t("全选"), icon: TextSelect, shortcut: "Ctrl+A",
    disabled: !field.value, run: () => { field.focus(); field.select() } })
  return items
}

// Delegate to the same HeroUI triggers as the visible row. In particular,
// sharing goes through the attachment flow and deleting still needs confirmation.
function ruleItems(owner: HTMLElement): Items {
  function command(id: string, label: string, icon: LucideIcon): Item {
    const button = owner.querySelector<HTMLButtonElement>('button[data-rule-action="' + id + '"]')
    return { label, icon, disabled: !button || button.disabled || button.ariaDisabled === "true",
      run: () => { if (button?.isConnected && !button.disabled) button.click() } }
  }
  return [command("edit", t("编辑"), PencilLine), command("export", t("导出配置文件"), Download),
    command("share", t("分享"), Share2), null, command("delete", t("删除"), Trash2)]
}

function patch(d: Device, changes: Partial<Preference>) {
  return call("device", { key: d.key, patch: changes })
}

export function ContextMenu({ snap, refresh, busy, route, inspect, analyze, history, notify }: Props) {
  const [menu, show] = useState<Target>()
  const [dialog, ask] = useState<{ key: string; type: "rename" | "hide" }>()
  const [saving, setSaving] = useState(false)
  const current = snap.devices.find(d => d.key === dialog?.key)
  const close = () => show(undefined)
  const error = (e: unknown) => notify(localizeMessage(e))

  const open = useEffectEvent((el: HTMLElement, x: number, y: number, keyboard: boolean) => {
    function deviceItems(d: Device): Items {
      const muted = d.pref.levels?.[0] === 0
      return [
        { label: t("设备详情"), icon: Info, run: () => inspect(d.key) },
        { label:t("电量分析"),icon:Activity,run:()=>analyze(d.key) },
        { label: t("电量历史"), icon: ChartNoAxesCombined, run: () => history(d.key) },
        null,
        { label: t("设计这张卡片"), icon: PencilRuler, run: () => route("card:" + d.key) },
        { label: t("修改别名…"), icon: PencilLine, run: () => ask({ key: d.key, type: "rename" }) },
        { label: d.live ? t("复制电量") : t("复制上次电量"), icon: Copy,
          disabled: d.percent < 0 || d.percent > 100,
          run: async () => {
            await copy([d.title, !d.live && t("上次电量"), formatReading(d)].filter(Boolean).join(" · "))
            notify(t("已复制"))
          } },
        null,
        { label: muted ? t("恢复低电提醒") : t("静音低电提醒"), icon: muted ? Bell : BellOff,
          disabled: d.pref.hidden || !snap.settings.low_alerts,
          run: () => patch(d, { levels: muted ? d.pref.previous_levels ?? null : [0, 0, 0] }) },
        d.pref.hidden
          ? { label: t("取消隐藏"), icon: Eye, run: () => patch(d, { hidden: false }) }
          : { label: t("隐藏设备…"), icon: EyeOff, run: () => ask({ key: d.key, type: "hide" }) },
      ]
    }
    if (el.closest(".bh-context")) return
    const modal = el.closest<HTMLElement>('[role="dialog"],[role="alertdialog"]')
    const field = el.closest<Field>("input,textarea")
    const rule = el.closest<HTMLElement>("[data-personal-rule]")
    const card = el.closest<HTMLElement>("[data-device-key]")
    const selected = document.getSelection()
    let owner = el, title: string | undefined, symbol: LucideIcon | undefined, items: Items
    let pixelSymbol: DeviceSymbol | undefined
    if (field && !field.disabled && !/^(checkbox|radio|range|file|button|submit|color|hidden)$/.test(field.type)) {
      owner = field
      items = textItems(field)
    } else if (selected && !selected.isCollapsed && selected.containsNode(el, true) && selected.toString()) {
      const text = selected.toString()
      items = [{ label: t("复制"), shortcut: "Ctrl+C", icon: Copy, run: () => copy(text) }]
    } else if (modal || el.closest('[role="listbox"],[role="menu"],[data-overlay-container],.window-controls')) {
      close()
      return
    } else if (card) {
      const d = snap.devices.find(row => row.key === card.dataset.deviceKey)
      if (!d) return
      owner = card
      title = d.title
      symbol = deviceIcon(d)
      pixelSymbol = deviceSymbol(d.pref.display_icon ?? d.icon ?? d.kind) ?? "battery"
      items = deviceItems(d)
    } else if (rule) {
      owner = rule
      title = rule.dataset.personalRule
      items = ruleItems(rule)
    } else {
      const pinned = snap.settings.pinned
      items = [
        { label: t("刷新设备"), icon: RefreshCw, shortcut: "F5", disabled: snap.polling || busy, run: refresh },
        { label: t("添加设备"), icon: Plus, run: () => route("profiles") },
        null,
        { label: pinned ? t("取消固定") : t("固定浮窗"), icon: pinned ? PinOff : Pin, run: () => action("pin") },
        { label: t("设置"), icon: Settings, run: () => route("settings") },
      ]
    }
    show({ owner, x, y, keyboard, items, title, symbol, pixelSymbol, host: modal ?? document.body })
  })
  useEffect(() => {
    function mouse(e: MouseEvent) {
      if (e.target instanceof HTMLElement || e.target instanceof SVGElement) {
        const target = e.target instanceof HTMLElement ? e.target : e.target.parentElement
        if (target) open(target, e.clientX, e.clientY, false)
      }
    }
    function keys(e: KeyboardEvent) {
      if (e.key !== "ContextMenu" && !(e.shiftKey && e.key === "F10")) return
      e.preventDefault()
      if (!(e.target instanceof HTMLElement)) return
      const rect = e.target.getBoundingClientRect()
      open(e.target, rect.left + 20, rect.top + Math.min(36, rect.height), true)
    }
    document.addEventListener("contextmenu", mouse, true)
    document.addEventListener("keydown", keys, true)
    return () => {
      document.removeEventListener("contextmenu", mouse, true)
      document.removeEventListener("keydown", keys, true)
    }
  }, [])
  useEffect(() => {
    if (menu && !menu.owner.isConnected) close()
    if (dialog && !current) ask(undefined)
  })
  async function save(changes: Partial<Preference>) {
    if (saving || !current) return
    setSaving(true)
    try { await patch(current, changes); ask(undefined) }
    catch (e) { error(e) }
    finally { setSaving(false) }
  }
  const dismiss = (value: boolean) => { if (!value && !saving) ask(undefined) }
  return <>
    {menu && createPortal(<Popup menu={menu} close={close} error={error} />, menu.host)}
    {current && dialog?.type === "rename" && <Modal>
      <Modal.Backdrop isOpen onOpenChange={dismiss}>
        <Modal.Container><Modal.Dialog className="max-w-sm">
          <Modal.Header><Modal.Heading>{t("设备别名")}</Modal.Heading></Modal.Header>
          <form onSubmit={e => {
            e.preventDefault()
            void save({ alias: String(new FormData(e.currentTarget).get("alias") ?? "").trim() })
          }}>
            <Modal.Body>
              <Input autoFocus aria-label={t("设备别名")} name="alias" className="w-full" maxLength={64}
                defaultValue={current.pref.alias} placeholder={current.name} onFocus={e => e.target.select()} />
            </Modal.Body>
            <Modal.Footer>
              <Button type="button" variant="tertiary" onPress={() => dismiss(false)}>{t("取消")}</Button>
              <Button type="submit" isDisabled={saving}>{t("保存")}</Button>
            </Modal.Footer>
          </form>
        </Modal.Dialog></Modal.Container>
      </Modal.Backdrop>
    </Modal>}
    {current && dialog?.type === "hide" && <AlertDialog>
      <AlertDialog.Backdrop isOpen onOpenChange={dismiss}>
        <AlertDialog.Container><AlertDialog.Dialog className="max-w-sm">
          <AlertDialog.Header><AlertDialog.Heading>{t("隐藏设备并停用提醒")}</AlertDialog.Heading></AlertDialog.Header>
          <AlertDialog.Body><p className="wrap-anywhere">{current.title}</p></AlertDialog.Body>
          <AlertDialog.Footer>
            <Button variant="tertiary" onPress={() => dismiss(false)}>{t("取消")}</Button>
            <Button isDisabled={saving} onPress={() => void save({ hidden: true })}>{t("隐藏")}</Button>
          </AlertDialog.Footer>
        </AlertDialog.Dialog></AlertDialog.Container>
      </AlertDialog.Backdrop>
    </AlertDialog>}
  </>
}

function Popup({ menu, close, error }: { menu: Target; close: () => void; error: (e: unknown) => void }) {
  const pixel = useContext(PixelContext)
  const ref = useRef<HTMLDivElement>(null)
  const invoke = (item: Item) => {
    close()
    if (menu.owner.isConnected) void Promise.resolve().then(item.run).catch(error)
  }
  useLayoutEffect(() => {
    const box = ref.current!
    const owner = menu.owner
    const anchor = owner.closest<HTMLElement>(".tile,.studio-tile,[data-personal-rule]")
    anchor?.classList.add("bh-context-target")
    // The top layer escapes clipping inside scrollable HeroUI dialogs.
    box.showPopover?.()
    const rect = box.getBoundingClientRect()
    box.style.left = Math.max(8, Math.min(innerWidth - rect.width - 8, menu.x)) + "px"
    box.style.top = Math.max(8, Math.min(innerHeight - rect.height - 8, menu.y)) + "px"
    const buttons = [...box.querySelectorAll<HTMLButtonElement>("button:enabled")]
    if (menu.keyboard) buttons[0]?.focus({ preventScroll: true })
    const outside = (e: Event) => {
      if (!box.contains(e.target as Node)) close()
    }
    // WebView2 can deliver a scroll queued by focus/scrollIntoView *after*
    // the menu is open. Dismiss only if the owner has actually scrolled
    // since opening, not when receiving a delayed notification or scrolling
    // another panel (including the menu itself).
    const offsets = new Map<Element, [number,number]>()
    for (let el: Element | null = owner; el; el = el.parentElement) {
      offsets.set(el,[el.scrollLeft,el.scrollTop])
    }
    const scroll = (e:Event) => {
      const scroller = e.target === document ? document.scrollingElement : e.target
      if (!(scroller instanceof Element)) return
      const start = offsets.get(scroller)
      if (start && (start[0] !== scroller.scrollLeft || start[1] !== scroller.scrollTop)) close()
    }
    // WebView2 can stay blurred after an accessibility focus handoff.
    // Only check native activation while this menu is open and blurred.
    let blurTimer: number | undefined
    let focusChange = 0
    function refocus() {
      focusChange++
      window.clearTimeout(blurTimer)
    }
    function blur() {
      refocus()
      const change = focusChange
      const verify = async () => {
        const foreground = await call<boolean>("window_in_foreground").catch(() => false)
        if (change !== focusChange) return
        if (!foreground) close()
        else blurTimer = window.setTimeout(verify, 250)
      }
      blurTimer = window.setTimeout(verify, 40)
    }
    function visibility() {
      if (document.hidden) close()
    }
    const key = (e: KeyboardEvent) => {
      if (["Escape", "Tab", "ArrowDown", "ArrowUp", "Home", "End"].includes(e.key)) {
        e.stopPropagation()
        if (e.key !== "Tab") e.preventDefault()
        if (e.key === "Escape" || e.key === "Tab") {
          if (menu.keyboard || box.contains(document.activeElement)) {
            const focus = owner.matches("[data-personal-rule]") ? owner.querySelector("button") : owner
            focus?.focus({ preventScroll: true })
          }
          close()
        } else {
          const i = buttons.indexOf(document.activeElement as HTMLButtonElement)
          const n = buttons.length
          const index = e.key === "Home" ? 0 : e.key === "End" ? n - 1
            : e.key === "ArrowUp" ? (i < 0 ? n - 1 : (i + n - 1) % n) : (i + 1) % n
          buttons[index]?.focus()
        }
      } else if (!box.contains(document.activeElement) && !["Shift", "Control", "Alt"].includes(e.key)) close()
    }
    document.addEventListener("pointerdown", outside, true)
    document.addEventListener("scroll", scroll, true)
    document.addEventListener("keydown", key, true)
    document.addEventListener("visibilitychange", visibility)
    window.addEventListener("blur", blur)
    window.addEventListener("focus", refocus)
    window.addEventListener("resize", close)
    return () => {
      anchor?.classList.remove("bh-context-target")
      box.hidePopover?.()
      document.removeEventListener("pointerdown", outside, true)
      document.removeEventListener("scroll", scroll, true)
      document.removeEventListener("keydown", key, true)
      refocus()
      document.removeEventListener("visibilitychange", visibility)
      window.removeEventListener("blur", blur)
      window.removeEventListener("focus", refocus)
      window.removeEventListener("resize", close)
    }
  }, [menu])
  return <div ref={ref} role="menu" popover="manual" aria-label={menu.title || t("设备总览")}
    dir={/^(ar|fa|he)\b/.test(document.documentElement.lang) ? "rtl" : "ltr"}
    className="bh-context" onMouseDown={e => e.preventDefault()}>
    {menu.title && <header>
      {pixel && menu.pixelSymbol ? <PixelDevice kind={menu.pixelSymbol} size={16} /> :
        menu.symbol && <menu.symbol size={15} aria-hidden />}
      <strong title={menu.title} dir="auto">{menu.title}</strong>
    </header>}
    {menu.items.map((item, i) => item ? (
      <button type="button" key={i} role="menuitem" tabIndex={-1} disabled={item.disabled} onClick={() => invoke(item)}>
        <item.icon size={16} strokeWidth={1.75} aria-hidden />
        <span>{item.label}</span>
        {item.shortcut && <kbd dir="ltr">{item.shortcut}</kbd>}
      </button>
    ) : <hr role="separator" key={i} />)}
  </div>
}
