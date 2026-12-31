import { RuntimeGuidance } from "./RuntimeGuidance"
import { Analysis } from "./Analysis"
import { ConfirmAction } from "./Feedback"
import { useRef, useState, type KeyboardEvent } from "react"
import { cellName, cellReading, cellReporting, cellUnavailable, formatReading, presentation } from "./reading"
import { EnergyDetails } from "./Energy"
import { BluetoothInfo, ReceptionInfo } from "./ReceptionInfo"
import { DeviceAppearance, Placement } from "./DeviceDisplay"
import { IconPicker } from "./ProfileEditor"
import { AlertDialog, Button, Input, Modal, Switch } from "@heroui/react"
import { saveShortcut } from "./useDesignDrag"
import { useNavigationGuard } from "./NativeNavigation"
import { Activity, ChartSpline, Check, ChevronDown, ChevronRight, MicOff, PencilRuler, Trash2, Usb, Zap } from "lucide-react"
import { action, call, type Device, type Preference, type Snapshot } from "./model"
import { t, localizeMessage } from "./i18n"
import { deviceLevels, LevelEditor } from "./Levels"
import type { Levels } from "./model"

import { lastReadingTime, status, SymbolIcon } from "./Devices"
import { designNames } from "./designNames"


export function Details({
  capture,
  captureBusy,
  snap,
  d: observation,
  close,
  history,
}: {
  snap: Snapshot
  d: Device
  close: () => void
  capture?: () => void
  captureBusy?: boolean
  history: () => void
}) {
  const d = presentation(observation)
  const [showStudy,study]=useState(false)
  // Position can change from the taskbar while this dialog remains open.
  // Save only the fields explicitly edited in this session.
  const [edits, set] = useState<Partial<Preference>>({})
  const [designing, design] = useState(false)
  const pref = { ...d.pref, ...edits }
  const mode = !pref.levels ? "global" : pref.levels[0] ? "custom" : "off"
  const [custom, editCustom] = useState<Levels>(() => d.pref.previous_levels ?? deviceLevels(d, snap.settings))
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState("")
  const [pending, ask] = useState<() => void>()
  const saveButton = useRef<HTMLButtonElement>(null)
  const dirty = Object.keys(edits).length > 0
  const iconDirty = "tray_layout" in edits || "dock_layout" in edits
  useNavigationGuard((to, next) => {
    if (to === "device:" + d.key) return
    if (showStudy && dirty) study(false)
    leave(next)
  })
  const deviceStatus = status(d, deviceLevels(d, snap.settings))
  const previous = d.previousPairings?.length
    ? snap.devices.filter(row => !row.connected && d.previousPairings!.includes(row.key))
    : []
  const pairingNames = previous.length ? designNames(snap.devices) : undefined
  const subtitle = d.via + " · " + deviceStatus
  if(showStudy) return <Analysis d={observation} back={()=>study(false)} close={() => { study(false); leave(close) }}
    record={snap.settings.record} subtitle={subtitle}/>
  const reading = d.live
    ? formatReading(d)
    : d.percent >= 0
      ? t("上次电量") + " " + formatReading(d)
      : d.connected && !d.asleep ? t("等待读数") : ""
  function patch(p: Partial<Preference>) {
    set(old => {
      const next = { ...old, ...p }
      for (const key of Object.keys(p) as (keyof Preference)[]) {
        const value = next[key], saved = d.pref[key]
        if (value === saved || (value == null && saved == null) ||
            (typeof value === "object" && JSON.stringify(value) === JSON.stringify(saved))) delete next[key]
      }
      return next
    })
  }
  function leave(next: () => void) {
    if (busy || pending) return
    if (dirty) ask(() => next)
    else next()
  }
  function save(next: () => void) {
    void run(async () => {
      await call("device", { key: d.key, patch: edits })
      next()
    })
  }
  function shortcut(e: KeyboardEvent) {
    if (e.currentTarget.contains(e.target as Node)) saveShortcut(e, saveButton, busy || !!pending)
  }
  async function run(fn: () => Promise<void>) {
    setError("")
    setBusy(true)
    try {
      await fn()
    } catch (e) {
      setError(localizeMessage(e))
    } finally {
      setBusy(false)
    }
  }
  return (
    <Modal>
      <Modal.Backdrop
        isOpen
        isDismissable={!busy && !pending}
        isKeyboardDismissDisabled={busy || !!pending}
        onOpenChange={(v) => {
          if (!v) leave(close)
        }}
      >
        <Modal.Container scroll="inside">
          <Modal.Dialog className="device-dialog sm:max-w-[510px]">
            <Modal.CloseTrigger isDisabled={busy} />
            <Modal.Header>
              <div className="device-heading flex gap-4 items-center min-w-0 pr-5">
                <SymbolIcon d={{ ...d, pref }} />
                <div className="min-w-0">
                  <Modal.Heading className="truncate">{d.name}</Modal.Heading>
                  <div className="text-sm text-muted flex gap-2 items-center mt-1">
                    {subtitle}{reading && reading !== deviceStatus && " " + reading}
                  </div>
                </div>
                <span aria-hidden className="year-art" />
              </div>
            </Modal.Header>
            <Modal.Body onKeyDown={shortcut}>
              <div className="flex flex-col gap-4 text-sm py-1" inert={busy}>
                {previous.map(old => {
                  const label = [pairingNames?.get(old.key) ?? old.title, lastReadingTime(old) ?? t("未连接")].join(" · ")
                  return <div key={old.key} className="flex flex-wrap items-center gap-2 rounded-xl bg-default p-3">
                    <span className="min-w-0 flex-1 basis-44 text-xs wrap-anywhere">{label}</span>
                    <ConfirmAction title={t("这是同一台设备吗？")}
                      description={label + " — " + t("接续后会合并电量历史，沿用旧配对的设置，并移除重复记录。同型号的另一台设备请取消。")}
                      accept={t("接续旧配对")} disabled={busy || dirty}
                      onConfirm={() => void run(async () => {
                        await action("reconnectPairing", { key: d.key, previous: old.key })
                        close()
                      })}>
                      <Button size="sm" variant="tertiary" className="h-auto max-w-full py-2 whitespace-normal"
                        aria-label={t("接续旧配对") + " · " + label} isDisabled={busy || dirty}>
                        {t("接续旧配对")}
                      </Button>
                    </ConfirmAction>
                  </div>
                })}
                <Button className="w-full justify-start" variant="tertiary" onPress={()=>study(true)}><Activity size={16}/>{t("电量分析")}<ChevronRight size={15} className="ms-auto"/></Button>
                {snap.settings.record && d.live && !d.holding && <RuntimeGuidance forecast={d.forecast} part={cellName(d.forecast?.part ?? "", d.kind)} />}
                {d.canCapture && capture && <Button variant="tertiary" className="w-full justify-start" isDisabled={captureBusy} onPress={() => leave(capture)}><Usb size={16}/>{t("USB 抓包")}<ChevronRight size={15} className="ms-auto"/></Button>}
                {d.cachedAt != null && <span className="text-xs text-muted">{lastReadingTime(d)}</span>}
                {d.batteries?.length || d.detail || d.health != null ? (
                  <div className="bg-surface-secondary rounded-xl px-4 py-3 space-y-1">
                    {d.batteries?.map((cell) => {
                      const unavailable = d.connected ? cellUnavailable(cell) : "离线"
                      const reporting = cellReporting(cell)
                      return <div className="flex flex-wrap items-center justify-between gap-3 [overflow-wrap:anywhere]" key={cell.name}>
                        <strong>{cellName(cell.name, d.kind)}</strong>
                        {!unavailable ? (
                          <div className="flex flex-wrap gap-2 items-center">
                            {cell.muted && (
                              <span className="inline-flex gap-1 items-center">
                                <MicOff size={14} />
                                {t("已静音")}
                              </span>
                            )}
                            {reporting && !cell.full && cell.inferred_full && <span>{t("可能已充满")}</span>}
                            {reporting && cell.full && cell.level !== "Full" && <span className="inline-flex gap-1 items-center"><Check size={14} />{t("已充满")}</span>}
                            {reporting && !cell.full && !cell.inferred_full && cell.charging && cell.level !== "Charging" && (
                              <span className="inline-flex gap-1 items-center">
                                <Zap size={14} />
                                {t("充电中")}
                              </span>
                            )}
                            {cellReading(cell)}
                          </div>
                        ) : (
                          <span className="text-muted">{t(unavailable)}</span>
                        )}
                      </div>
                    })}
                    {d.detail && (
                      <p className="text-xs text-muted">
                        {localizeMessage(d.detail).replace("Noise reduction", () => t("降噪档位"))}
                      </p>
                    )}
                    {d.health != null && (
                      <p className="text-xs text-muted">
                        {t("电池健康度")} {d.health}% · {d.fullMwh} / {d.designMwh} mWh
                      </p>
                    )}
                  </div>
                ) : null}
                {d.systemPower
                  ? <p className="text-xs text-muted">{t("多块电池由 Windows 汇总。这里直接显示系统电量，不做二次校准。")}</p>
                  : <EnergyDetails energy={d.energy} access={d.hidAccess} saved={d.pref.query_mode} draft={pref.query_mode}
                      disabled={busy} change={query_mode => patch({ query_mode })} />}
                {d.bluetoothSources && <BluetoothInfo d={d} />}
                {d.reception && <ReceptionInfo data={d.reception} kind={d.kind} />}
                <div className="grid grid-cols-[1.65fr_1fr] gap-3">
                  <label className="field">
                    {t("设备别名")}
                    <Input
                      value={pref.alias}
                      placeholder={d.name}
                      maxLength={64}
                      onChange={(e) => patch({ alias: e.target.value })}
                    />
                  </label>
                  <label className="field">
                    {t("排序")}
                    <Input
                      type="number"
                      className="w-full"
                      min={-999}
                      max={999}
                      value={String(pref.order)}
                      onChange={(e) =>
                        patch({ order: Math.max(-999, Math.min(999, Math.trunc(+e.target.value))) })
                      }
                    />
                  </label>
                </div>
                <div className="flex min-w-0 flex-col gap-2">
                  <span className="font-medium">{t("显示位置")}</span>
                  <Placement d={{ ...d, pref }} disabled={busy} patch={patch} />
                  <Button variant="secondary" size="sm" aria-expanded={designing} isDisabled={busy}
                    className="display-design-toggle" onPress={() => design(!designing)}>
                    <PencilRuler size={14} />{t("独立图标设计")}<ChevronDown size={14} />
                  </Button>
                  {designing && <>
                    <p className="text-xs text-muted">{t("图标设置随设备详情一起保存。隐藏图标不影响监控，设备重新连接或唤醒后会自动恢复显示。")}</p>
                    <DeviceAppearance d={{ ...d, pref }} devices={snap.devices} settings={snap.settings}
                      taskbarLight={snap.taskbarLight} patch={patch} disabled={busy}
                      positionDraft={"dock_position" in edits || "dock_floating" in edits} />
                  </>}
                </div>
                <div className="flex flex-col gap-2">
                  <IconPicker kind={d.icon ?? d.kind} value={pref.display_icon ?? undefined}
                    disabled={busy} change={icon => patch({ display_icon: icon ?? null })} />
                  <div className="flex items-center justify-between gap-2 text-xs text-muted">
                    <span>{t("默认设备图标用于卡片，也用于未单独更改图案的托盘和任务栏。")}</span>
                    <Button size="sm" variant="ghost" isDisabled={busy || !pref.display_icon}
                      onPress={() => patch({ display_icon: null })}>{t("恢复自动")}</Button>
                  </div>
                </div>
                <div className="flex flex-col gap-3">
                  <div className="flex items-center justify-between flex-wrap gap-2">
                    <span className="font-medium">{t("低电提醒")}</span>
                    <div role="group" aria-label={t("低电提醒")} className="mode-buttons grid grid-cols-3 items-stretch">
                      {(
                        [
                          ["global", t("跟随全局")],
                          ["custom", t("自定义")],
                          ["off", t("静音提醒")],
                        ] as const
                      ).map(([key, label]) => (
                        <Button
                          key={key}
                          className="w-full"
                          aria-pressed={mode === key}
                          variant="ghost"
                          size="sm"
                          onPress={() =>
                            patch({
                              levels: key === "global" ? null : key === "off" ? [0, 0, 0] : custom,
                            })
                          }
                        >
                          {label}
                        </Button>
                      ))}
                    </div>
                  </div>
                  {mode === "custom" && (
                    <LevelEditor
                      compact
                      settings={snap.settings}
                      deviceKey={d.key}
                      draft={pref}
                      levels={custom}
                      deviceName={pref.alias || d.name}
                      onChange={(levels) => {
                        editCustom(levels)
                        patch({ levels })
                      }}
                    />
                  )}
                  {mode !== "custom" && (
                    <p className="text-xs text-muted">
                      {mode === "off"
                        ? t("仅关闭此设备的低电通知，图标仍显示全局档位。")
                        : t("全局阈值") + " · " + snap.settings.levels.map((n) => n + "%").join(" / ")}
                    </p>
                  )}
                  {!snap.settings.low_alerts && mode !== "off" && (
                    <p className="text-xs text-muted">{t("全局低电通知已关闭，图标仍会更新。")}</p>
                  )}
                </div>
                <label className="flex justify-between items-center gap-3">
                  <span className="font-medium">
                    {t("充电目标提醒")} (%)
                    <small className="block mt-1 font-normal text-muted">
                      {t("填 0 关闭充电目标提醒。")}
                    </small>
                  </span>
                  <Input
                    type="number"
                    className="w-24"
                    min={0}
                    max={99}
                    value={String(pref.charge_limit)}
                    onChange={(e) =>
                      patch({ charge_limit: Math.max(0, Math.min(99, Math.trunc(+e.target.value))) })
                    }
                  />
                </label>
                {(
                  [
                    ["hidden", t("隐藏设备并停用提醒")],
                    ...(d.idleSupported
                      ? [["keep_connected", t("空闲时保持连接")]]
                      : []),
                  ] as const
                ).map(([key, text]) => (
                  <Switch
                    key={key}
                    aria-label={text}
                    className="w-full flex-row! justify-between"
                    isSelected={!!pref[key as keyof Preference]}
                    onChange={(value) => patch({ [key]: value })}
                  >
                    <Switch.Content className="w-full justify-between">
                      <span>{text}</span>
                      <Switch.Control>
                        <Switch.Thumb />
                      </Switch.Control>
                    </Switch.Content>
                  </Switch>
                ))}
              </div>
            </Modal.Body>
            {error && !pending && <p role="alert" className="text-danger text-sm mx-1 wrap-anywhere">{error}</p>}
            <Modal.Footer className="flex-wrap" onKeyDown={shortcut}>
              {iconDirty && <p role="status" className="text-xs text-muted w-full text-end">{t("图标设计尚未保存")}</p>}
              {!d.connected && !d.key.startsWith("custom:") && (
                <ConfirmAction title={t("从列表中移除此设备？历史记录会保留。")} accept={t("移除设备")}
                  disabled={busy} onConfirm={() => void run(async () => {
                    await action("forget", { key: d.key })
                    close()
                  })}>
                  <Button variant="danger-soft" isDisabled={busy} isIconOnly aria-label={t("移除设备")}>
                    <Trash2 size={16} />
                  </Button>
                </ConfirmAction>
              )}
              <Button variant="ghost" isDisabled={busy} onPress={() => leave(history)}>
                <ChartSpline size={16} />
                {t("电量历史")}
              </Button>
              <div className="flex-1" />
              <Button variant="tertiary" isDisabled={busy} slot="close">
                {t("取消")}
              </Button>
              <Button
                ref={saveButton}
                isDisabled={busy}
                isPending={busy}
                onPress={() => save(close)}
              >
                <Check size={16} />
                {t("保存")}
              </Button>
            </Modal.Footer>
            <AlertDialog.Backdrop isOpen={!!pending} isKeyboardDismissDisabled={busy}
              onOpenChange={open => { if (!open && !busy) ask(undefined) }}>
              <AlertDialog.Container>
                <AlertDialog.Dialog className="max-w-md">
                  <AlertDialog.Header>
                    <AlertDialog.Heading>{t("要保存对这台设备的修改吗？")}</AlertDialog.Heading>
                  </AlertDialog.Header>
                  <AlertDialog.Body>
                    <p className="text-sm text-muted wrap-anywhere">{d.title}</p>
                    {error && <p role="alert" className="text-danger text-sm wrap-anywhere">{error}</p>}
                  </AlertDialog.Body>
                  <AlertDialog.Footer className="flex-wrap">
                    <Button variant="tertiary" isDisabled={busy} slot="close">{t("继续编辑")}</Button>
                    <Button variant="danger-soft" isDisabled={busy} onPress={() => pending?.()}>{t("放弃修改")}</Button>
                    <Button isDisabled={busy} isPending={busy} onPress={() => pending && save(pending)}>{t("保存并继续")}</Button>
                  </AlertDialog.Footer>
                </AlertDialog.Dialog>
              </AlertDialog.Container>
            </AlertDialog.Backdrop>
          </Modal.Dialog>
        </Modal.Container>
      </Modal.Backdrop>
    </Modal>
  )
}
