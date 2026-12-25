import { RuntimeEstimate } from "./RuntimeEstimate"
import { Analysis } from "./Analysis"
import { ConfirmAction } from "./Feedback"
import { useState } from "react"
import { cellName, formatReading, formatCellStatus, lowReading, stateLabel } from "./reading"
import { EnergyDetails } from "./Energy"
import { ReceptionInfo } from "./ReceptionInfo"
import { motion } from "motion/react"
import { Button, Card, Input, Modal, Switch } from "@heroui/react"
import {
  Activity,
  Battery,
  CircleAlert,
  Bluetooth,
  ChartSpline,
  History as HistoryIcon,
  Check,
  ChevronRight,
  CircleDashed,
  Gamepad2,
  Headphones,
  Keyboard,
  Laptop,
  Mic,
  MicOff,
  MonitorSmartphone,
  Moon,
  Mouse,
  Pin,
  PinOff,
  Radio,
  RefreshCw,
  Search,
  Settings2,
  Smartphone,
  Speaker,
  Trash2,
  Unplug,
  Usb,
  WifiOff,
  Zap,
  type LucideIcon,
} from "lucide-react"
import { action, call, type Device, type Preference, type Snapshot } from "./model"
import { t, localizeMessage, dateLocale } from "./i18n"
import { deviceLevels, LevelEditor, warningLabel } from "./Levels"
import type { Levels } from "./model"

const glyphs: Record<string, LucideIcon> = {
  mouse: Mouse,
  keyboard: Keyboard,
  headset: Headphones,
  gamepad: Gamepad2,
  microphone: Mic,
  phone: Smartphone,
  speaker: Speaker,
  laptop: Laptop,
  tablet: MonitorSmartphone,
}
export function deviceIcon(d: Device) {
  return glyphs[d.icon ?? d.kind] ?? Battery
}
function SymbolIcon({ d, small = false }: { d: Device; small?: boolean }) {
  const Icon = deviceIcon(d)
  return (
    <span className={"device-symbol" + (small ? " compact" : "") + (!d.live && !d.holding ? " quiet" : "")}>
      <Icon size={small ? 19 : 26} strokeWidth={1.75} aria-hidden />
    </span>
  )
}
const phase = (d: Device) => (!d.connected ? "offline" : d.asleep ? "sleep" : "online")
function status(d: Device, levels: Levels, compact = false) {
  if (!d.connected) return t("未连接")
  if (d.asleep) return t("休眠")
  if (!d.live) {
    const only = d.batteries?.filter((cell) => cell.online)
    if (only?.length === 1 && only[0].status) return formatCellStatus(only[0])
    return compact && d.cachedAt == null ? t("等待读数") : t("已连接")
  }
  if (d.hardwareLow) {
    if (!d.charging && !stateLabel(d.level) && d.percent <= levels[1]) return warningLabel(d.percent, levels)
    return t("硬件低电信号")
  }
  if (d.inferredFull) return t("可能已充满")
  if (d.full) return t("已充满")
  if (d.charging) return t("充电中")
  if (stateLabel(d.level)) return compact ? formatReading(d) : t("已连接")
  return d.percent <= levels[0] ? warningLabel(d.percent, levels) : t("已连接")
}
function color(d: Device, low: number) {
  if (!d.live && !d.holding) return "faded"
  if (d.hardwareLow) return "critical"
  if (d.charging) return "charging"
  return lowReading(d, low) ? "critical" : "normal"
}
function Connection({ d }: { d: Device }) {
  const Icon = /bluetooth|^bt|ble/i.test(d.via) ? Bluetooth : /usb|hid/i.test(d.via) ? Usb : Radio
  return d.via ? (
    <span className="via">
      <Icon size={14} aria-hidden />
      {d.via}
    </span>
  ) : null
}
function Cells({ d, percent = true, compact = false }: { d: Device; percent?: boolean; compact?: boolean }) {
  const all = d.batteries ?? []
  const summary = compact && (all.length > 3 || all.some((c) => cellName(c.name, d.kind).length > 9))
  const lowest = all.find((c) => c.online && c.percent === d.percent && (c.level ?? "") === d.level && c.charging === d.charging)
    ?? all.find((c) => c.online)
    ?? all[0]
  const shown = summary ? [lowest] : all
  const title = summary ? all.map((cell) => cellName(cell.name, d.kind) + " " +
    (!cell.online ? t("离线") : percent && cell.percent >= 0 ? formatReading(cell) : formatCellStatus(cell))).join(" · ") : undefined
  return (
    <span className={summary ? "cells cells-summary" : "cells"} title={title}>
      {shown.map((cell, i) => {
        const linked = cell.online && d.connected
        return (
          <span key={i} className={linked ? "" : "cell-off"}>
            <span className="cell-name" title={cellName(cell.name, d.kind)}>{cellName(cell.name, d.kind)}</span>{" "}
            <b>{linked ? (percent && cell.percent >= 0 ? formatReading(cell) : formatCellStatus(cell)) : t("离线")}</b>
            {linked && cell.full && !cell.charging && (!cell.level ? cell.percent !== 100 : cell.level !== "Full") && <Check size={12} aria-label={t("已充满")} />}
            {linked && cell.charging && (
              <Zap size={12} className="text-success" fill="currentColor" aria-label={t("充电中")} />
            )}
            {linked && cell.muted && <MicOff size={13} aria-label={t("已静音")} />}
          </span>
        )
      })}
      {summary && all.length > 1 && <b>+{all.length-1}</b>}
    </span>
  )
}

function lastReadingTime(d: Device) {
  if (d.cachedAt == null) return undefined
  return t("上次更新") + " " + new Date(d.cachedAt * 1000).toLocaleString(dateLocale())
}

function MiniReading({ d, show }: { d: Device; show: boolean }) {
  const known = d.percent >= 0 && d.percent <= 100
  const value = known ? formatReading(d) : ""
  // Keep the gauge during the bounded sleep transition only.
  if (!d.live && !d.holding) {
    const StateIcon = !d.connected ? Unplug : d.asleep ? Moon : CircleDashed
    const last = value && show
    return (
      <span className="last-reading" title={lastReadingTime(d)}>
        {last ? (
          <>
            <strong>{value}</strong>
            <small>{t("上次电量")}</small>
          </>
        ) : (
          <>
            <StateIcon size={18} strokeWidth={1.7} aria-hidden />
          </>
        )}
      </span>
    )
  }
  // A binary state such as Normal conveys no fill ratio.
  if (show && (stateLabel(d.level) || value.length > 5))
    return <span className="last-reading"><strong>{value}</strong></span>
  const useText = d.level && d.level !== d.percent + "%"
  return (
    <span className={"gauge" + (useText ? " approximate" : "")} title={lastReadingTime(d)} aria-label={show ? value : undefined}>
      <svg viewBox="0 0 80 80" aria-hidden>
        <circle className="gauge-track" cx="40" cy="40" r="35" />
        {d.percent > 0 && (
          <motion.circle
            className="gauge-fill"
            cx="40"
            cy="40"
            r="35"
            initial={false}
            animate={{ pathLength: d.percent / 100 }}
            transition={{ duration: 0.34 }}
          />
        )}
      </svg>
      {show ? (
        <span>
          {useText ? (
            formatReading(d)
          ) : (
            <>
              {d.percent}
              <small>%</small>
            </>
          )}
        </span>
      ) : (
        <Battery size={16} aria-hidden />
      )}
    </span>
  )
}
function CardReading({ d, estimate }: { d: Device; estimate: boolean }) {
  if (!d.live && !d.holding) {
    const last = d.percent >= 0 && d.percent <= 100
    const Icon = last ? HistoryIcon : !d.connected ? Unplug : d.asleep ? Moon : CircleDashed
    return (
      <span className="previous" title={lastReadingTime(d)}>
        <Icon size={16} strokeWidth={1.7} aria-hidden />
        {last ? t("上次电量") : !d.connected ? t("等待重连") : d.asleep ? t("休眠") : t("等待读数")}
        {last && <strong>{formatReading(d)}</strong>}
      </span>
    )
  }
  const approximate = d.level && d.level !== d.percent + "%"
  return (
    <span className="current" title={lastReadingTime(d)}>
      <span className="readout">
        <span className="runtime-reading">
          <strong className={approximate ? "label-value" : undefined}>
            {approximate ? (
              formatReading(d)
            ) : (
              <>
                {d.percent}
                <small>%</small>
              </>
            )}
          </strong>
          {estimate && <RuntimeEstimate d={d} part={cellName(d.forecast?.part ?? "", d.kind)} />}
        </span>
        {d.batteries?.length ? (
          <Cells d={d} />
        ) : d.health != null ? (
          <span>
            {t("电池健康度")} {d.health}%
          </span>
        ) : d.millivolts > 0 ? (
          <span>{(d.millivolts / 1000).toFixed(2)} V</span>
        ) : null}
      </span>
      {!stateLabel(d.level) && (
        <span className="charge-track" aria-hidden>
          <motion.span
            initial={false}
            animate={{ width: d.percent + "%" }}
            transition={{ duration: 0.3 }}
          />
        </span>
      )}
    </span>
  )
}

function Tile({ d, snap, open }: { d: Device; snap: Snapshot; open: () => void }) {
  const limits = deviceLevels(d, snap.settings)
  const low = limits[0]
  return (
    <Card className={"tile " + color(d, low)}>
      <button className="tile-inner" data-device-key={d.key} onClick={open}>
        <span className="device-head">
          <SymbolIcon d={d} />
          <span className="title-copy">
            <strong title={d.title}>{d.title}</strong>
            <span className="device-meta">
              <Connection d={d} />
              <span className="state">
                {!d.connected ? (
                  <Unplug size={13} />
                ) : d.asleep ? (
                  <Moon size={13} />
                ) : d.live && d.charging ? (
                  <Zap size={13} fill="currentColor" />
                ) : (d.live || d.holding) && (d.hardwareLow || lowReading(d, low)) ? (
                  <CircleAlert size={14} strokeWidth={2.3} />
                ) : (
                  <i />
                )}
                {status(d, limits)}
              </span>
            </span>
          </span>
          <ChevronRight className="open-detail" size={16} strokeWidth={1.8} aria-hidden />
        </span>
        <CardReading d={d} estimate={snap.settings.record && snap.settings.card_runtime} />
      </button>
    </Card>
  )
}

export function Overview({ snap, inspect }: { snap: Snapshot; inspect: (key: string) => void }) {
  const [query, setQuery] = useState("")
  const [filter, setFilter] = useState("all")
  const all = snap.devices
  const visible = all.filter((d) => !d.pref.hidden)
  const by = (key: string) =>
    key === "hidden"
      ? all.filter((d) => d.pref.hidden)
      : visible.filter((d) => key === "all" || phase(d) === key)
  const shown = by(filter).filter((d) =>
    [d.title, d.name, d.via, d.kind].join(" ").toLowerCase().includes(query.trim().toLowerCase()),
  )
  const tabs = [
    ["all", t("全部")],
    ["online", t("已连接")],
    ["sleep", t("休眠")],
    ["offline", t("未连接")],
  ]
  if (by("hidden").length || filter === "hidden") tabs.push(["hidden", t("已隐藏")])
  return (
    <>
      <section className="filters">
        <div className="states">
          {tabs.map(([key, label]) => (
            <button key={key} aria-pressed={filter === key} onClick={() => setFilter(key)}>
              {label}
              <span>{by(key).length}</span>
            </button>
          ))}
        </div>
        <label className="find">
          <Search size={16} aria-hidden />
          <input
            type="search"
            aria-label={t("搜索设备")}
            placeholder={t("搜索设备")}
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
        </label>
      </section>
      {shown.length ? (
        <div className="devices">
          {shown.map((d) => (
            <Tile d={d} snap={snap} key={d.key} open={() => inspect(d.key)} />
          ))}
        </div>
      ) : (
        <div className="grid place-content-center justify-items-center gap-3 pt-24 text-center">
          {snap.polling ? (
            <CircleDashed className="animate-spin text-accent" size={36} />
          ) : (
            <WifiOff className="text-muted" size={36} />
          )}
          <strong className="text-lg">{snap.polling ? t("正在扫描设备…") : t("未找到设备")}</strong>
          <p className="text-muted text-sm">
            {filter === "all" && !query ? t("唤醒设备，检查连接后刷新。") : t("试试其他筛选条件。")}
          </p>
          {!snap.polling && filter === "all" && !query && (
            <Button variant="secondary" onPress={() => void action("support")}>{t("申请设备支持")}</Button>
          )}
          {(filter !== "all" || query) && (
            <Button
              variant="secondary"
              onPress={() => {
                setFilter("all")
                setQuery("")
              }}
            >
              {t("清除筛选")}
            </Button>
          )}
        </div>
      )}
    </>
  )
}
export function Hover({ snap }: { snap: Snapshot }) {
  const { pinned, hover_percent } = snap.settings
  const list = snap.devices.filter((d) => !d.pref.hidden)
  return (
    <section className="panel">
      <header className="flex items-center gap-2 pl-4 pr-2" data-tauri-drag-region>
        <img className="mark small" src="./batteryhub.svg" alt="" draggable={false} />
        <strong className="text-sm flex-1" data-tauri-drag-region>
          BatteryHub
        </strong>
        <Button
          size="sm"
          variant="ghost"
          isIconOnly
          aria-label={t("刷新")}
          onPress={() => void action("refresh")}
        >
          <RefreshCw size={15} className={snap.polling ? "animate-spin" : ""} />
        </Button>
        <Button
          size="sm"
          variant={pinned ? "secondary" : "ghost"}
          isIconOnly
          aria-label={pinned ? t("取消固定") : t("固定浮窗")}
          onPress={() => void action("pin")}
        >
          {pinned ? <PinOff size={15} /> : <Pin size={15} />}
        </Button>
      </header>
      <div className="hover-list">
        {list.length ? (
          list.map((d) => (
            <button
              key={d.key}
              className={"peek " + color(d, deviceLevels(d, snap.settings)[0])}
              onClick={() => void action("inspect", { key: d.key })}
            >
              <SymbolIcon d={d} small />
              <span className="min-w-0 flex-1 flex flex-col gap-1">
                <span className="text-sm truncate font-semibold" title={d.title}>{d.title}</span>
                <span className="text-xs text-muted truncate">
                  {d.batteries?.length && d.connected && !d.asleep ? (
                    <>
                      <Cells d={d} percent={hover_percent} compact />
                      {snap.settings.record && snap.settings.hover_runtime &&
                        <RuntimeEstimate d={d} part={cellName(d.forecast?.part ?? "", d.kind)} />}
                    </>
                  ) : (
                    <span className="runtime-line">
                      <span className="truncate">{status(d, deviceLevels(d, snap.settings), true)}</span>
                      {snap.settings.record && snap.settings.hover_runtime && <RuntimeEstimate d={d} />}
                    </span>
                  )}
                </span>
              </span>
              <MiniReading d={d} show={hover_percent} />
            </button>
          ))
        ) : (
          <div className="text-center text-sm text-muted p-4">
            {snap.polling ? t("正在扫描设备…") : t("未找到设备")}
          </div>
        )}
      </div>
      <footer>
        <Button variant="ghost" size="sm" onPress={() => void action("settings")}>
          <Settings2 size={15} />
          {t("设置")}
        </Button>
        <Button variant="ghost" size="sm" className="text-accent" onPress={() => void action("open")}>
          {t("打开主界面")}
          <ChevronRight size={14} />
        </Button>
      </footer>
    </section>
  )
}

export function Details({
  capture,
  captureBusy,
  snap,
  d,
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
  const [showStudy,study]=useState(false)
  const [pref, set] = useState(d.pref)
  const mode = !pref.levels ? "global" : pref.levels[0] ? "custom" : "off"
  const [custom, editCustom] = useState<Levels>(() => d.pref.previous_levels ?? deviceLevels(d, snap.settings))
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState("")
  if(showStudy) return <Analysis d={d} back={()=>study(false)} close={close} record={snap.settings.record} subtitle={d.via+" · "+status(d,deviceLevels(d,snap.settings))}/>
  function patch(p: Partial<Preference>) {
    set((old) => ({ ...old, ...p }))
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
        onOpenChange={(v) => {
          if (!v) close()
        }}
      >
        <Modal.Container scroll="inside">
          <Modal.Dialog className="device-dialog sm:max-w-[510px]">
            <Modal.CloseTrigger />
            <Modal.Header>
              <div className="flex gap-4 items-center min-w-0 pr-5">
                <SymbolIcon d={d} />
                <div className="min-w-0">
                  <Modal.Heading className="truncate">{d.name}</Modal.Heading>
                  <div className="text-sm text-muted flex gap-2 items-center mt-1">
                    {d.via} · {status(d, deviceLevels(d, snap.settings))}{" "}
                    {d.live
                      ? formatReading(d)
                      : d.percent >= 0
                        ? t("上次电量") + " " + formatReading(d)
                        : d.connected && !d.asleep
                          ? t("等待读数")
                          : ""}
                  </div>
                </div>
              </div>
            </Modal.Header>
            <Modal.Body>
              <div className="flex flex-col gap-4 text-sm py-1">
                <Button className="w-full justify-start" variant="tertiary" onPress={()=>study(true)}><Activity size={16}/>{t("电量分析")}<ChevronRight size={15} className="ms-auto"/></Button>
                {d.canCapture && capture && <Button variant="tertiary" className="w-full justify-start" isDisabled={captureBusy} onPress={capture}><Usb size={16}/>{t("USB 抓包")}<ChevronRight size={15} className="ms-auto"/></Button>}
                {d.cachedAt != null && <span className="text-xs text-muted">{lastReadingTime(d)}</span>}
                {d.batteries?.length || d.detail || d.health != null ? (
                  <div className="bg-surface-secondary rounded-xl px-4 py-3 space-y-1">
                    {d.batteries?.map((cell) => (
                      <div className="flex flex-wrap items-center justify-between gap-3 [overflow-wrap:anywhere]" key={cell.name}>
                        <strong>{cellName(cell.name, d.kind)}</strong>
                        {cell.online && d.connected ? (
                          <div className="flex flex-wrap gap-2 items-center">
                            {cell.muted && (
                              <span className="inline-flex gap-1 items-center">
                                <MicOff size={14} />
                                {t("已静音")}
                              </span>
                            )}
                            {cell.inferred_full && <span>{t("可能已充满")}</span>}
                            {cell.full && cell.level !== "Full" && <span className="inline-flex gap-1 items-center"><Check size={14} />{t("已充满")}</span>}
                            {!cell.full && cell.charging && (
                              <span className="inline-flex gap-1 items-center">
                                <Zap size={14} />
                                {t("充电中")}
                              </span>
                            )}
                            {cell.percent >= 0
                              ? formatReading(cell)
                              : !cell.full && !cell.charging && formatCellStatus(cell)}
                          </div>
                        ) : (
                          <span className="text-muted">{t("离线")}</span>
                        )}
                      </div>
                    ))}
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
                <EnergyDetails energy={d.energy} saved={d.pref.query_mode} draft={pref.query_mode}
                  disabled={busy} change={query_mode => patch({ query_mode })} />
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
                <div className="flex flex-col gap-3">
                  <div className="flex items-center justify-between flex-wrap gap-2">
                    <span className="font-medium">{t("低电提醒")}</span>
                    <div role="group" aria-label={t("低电提醒")} className="mode-buttons">
                      {(
                        [
                          ["global", t("跟随全局")],
                          ["custom", t("自定义")],
                          ["off", t("静音提醒")],
                        ] as const
                      ).map(([key, label]) => (
                        <Button
                          key={key}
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
                {error && (
                  <p role="alert" className="text-danger">
                    {error}
                  </p>
                )}
              </div>
            </Modal.Body>
            <Modal.Footer>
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
              <Button variant="ghost" onPress={history}>
                <ChartSpline size={16} />
                {t("电量历史")}
              </Button>
              <div className="flex-1" />
              <Button variant="tertiary" slot="close">
                {t("取消")}
              </Button>
              <Button
                isDisabled={busy}
                onPress={() =>
                  void run(async () => {
                    await call("device", { key: d.key, patch: pref })
                    close()
                  })
                }
              >
                <Check size={16} />
                {t("保存")}
              </Button>
            </Modal.Footer>
          </Modal.Dialog>
        </Modal.Container>
      </Modal.Backdrop>
    </Modal>
  )
}
