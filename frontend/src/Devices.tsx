import { useState, type CSSProperties } from "react"
import { motion } from "motion/react"
import { Button, Card, Input, Modal, Switch } from "@heroui/react"
import {
  Battery,
  BatteryCharging,
  BatteryLow,
  Bluetooth,
  Cable,
  ChartSpline,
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
import { t } from "./i18n"

const glyphs: Record<string, LucideIcon> = {
  keyboard: Keyboard,
  mouse: Mouse,
  gamepad: Gamepad2,
  headset: Headphones,
  microphone: Mic,
  phone: Smartphone,
  speaker: Speaker,
  laptop: Laptop,
  tablet: MonitorSmartphone,
}
export function badge(d: Device, devices: Device[]) {
  if (d.pref.caption) return d.pref.caption
  const keys = devices
    .filter((x) => x.kind === d.kind)
    .map((x) => x.key)
    .sort()
  return keys.length > 1 ? String(keys.indexOf(d.key) + 1) : ""
}
function SymbolIcon({ d, devices, small = false }: { d: Device; devices: Device[]; small?: boolean }) {
  const Glyph = glyphs[d.kind] ?? Battery
  const id = badge(d, devices)
  const color = d.pref.color
  return (
    <span
      className={"symbol" + (small ? " compact" : "") + (!d.live ? " quiet" : "")}
      style={
        color == null
          ? undefined
          : ({ "--tint": "#" + (color & 0xffffff).toString(16).padStart(6, "0") } as CSSProperties)
      }
    >
      <Glyph size={small ? 20 : 25} strokeWidth={1.85} aria-hidden />
      {id && <span className="badge">{id}</span>}
    </span>
  )
}
const phase = (d: Device) => (!d.connected ? "offline" : d.asleep ? "sleep" : "online")
function status(d: Device, low: number) {
  if (!d.connected) return t("未连接")
  if (d.asleep) return t("休眠")
  if (!d.live) return t("等待读数")
  if (d.charging) return d.percent === 100 ? t("已充满") : t("充电中")
  return low > 0 && d.percent <= low ? t("电量偏低") : t("已连接")
}
function color(d: Device, low: number) {
  if (!d.live) return "faded"
  if (d.charging) return "charging"
  if (low > 0 && d.percent <= low) return "critical"
  return d.percent <= Math.max(30, low + 15) ? "reduced" : "normal"
}
function Level({ d }: { d: Device }) {
  return (
    <>
      {d.connected
        ? d.level ||
          (d.percent >= 0 ? (
            <>
              {d.percent}
              <span className="unit">%</span>
            </>
          ) : (
            "—"
          ))
        : "—"}
    </>
  )
}
function Bar({ d }: { d: Device }) {
  const n = d.percent
  return (
    <div className="bar" aria-hidden>
      <motion.i
        initial={false}
        animate={{ width: (d.connected && n >= 0 ? n : 0) + "%" }}
        transition={{ duration: 0.4 }}
      />
    </div>
  )
}
function Cells({ d, percent = true }: { d: Device; percent?: boolean }) {
  return (
    <span className="cells">
      {d.batteries?.map((cell, i) => {
        const linked = cell.online && d.connected
        return (
          <span key={i} className={linked ? "" : "cell-off"}>
            {cell.name}
            <b>{linked ? (percent && cell.percent >= 0 ? cell.percent + "%" : t("在线")) : t("离线")}</b>
            {linked && cell.charging && (
              <Zap size={12} className="text-success" fill="currentColor" aria-label={t("充电中")} />
            )}
            {linked && cell.muted && <MicOff size={13} aria-label={t("已静音")} />}
          </span>
        )
      })}
    </span>
  )
}
function Connection({ d }: { d: Device }) {
  const Icon = /bluetooth|^bt|ble/i.test(d.via)
    ? Bluetooth
    : /usb|hid/i.test(d.via)
      ? Usb
      : /^manual/i.test(d.via)
        ? Cable
        : Radio
  return (
    <span className="via">
      <Icon size={14} aria-hidden />
      {d.via || "HID"}
    </span>
  )
}
function Tile({ d, snap, open }: { d: Device; snap: Snapshot; open: () => void }) {
  const low = d.pref.threshold ?? snap.settings.threshold
  return (
    <Card className={"tile " + color(d, low)}>
      <button className="tile-inner" onClick={open}>
        <span className="device-head">
          <SymbolIcon d={d} devices={snap.devices} />
          <span className="flex-1 min-w-0">
            <strong title={d.title} className="block truncate text-base font-semibold">
              {d.title}
            </strong>
            <Connection d={d} />
          </span>
          <ChevronRight className="text-muted" size={17} aria-hidden />
        </span>
        <span className="readout">
          <span className="reading">
            {d.live && d.charging && <Zap size={19} fill="currentColor" />}
            <Level d={d} />
          </span>
          <span className="state">
            {!d.connected ? (
              <Unplug size={14} />
            ) : d.asleep ? (
              <Moon size={14} />
            ) : d.charging ? (
              <BatteryCharging size={16} />
            ) : d.live && low > 0 && d.percent <= low ? (
              <BatteryLow size={16} />
            ) : (
              <i />
            )}
            {status(d, low)}
          </span>
        </span>
        <Bar d={d} />
        <span className="footnote">
          {d.batteries?.length ? (
            <Cells d={d} />
          ) : !d.connected ? (
            d.percent >= 0 ? (
              t("上次电量") + " " + d.percent + "%"
            ) : (
              t("等待重新连接")
            )
          ) : d.asleep ? (
            t("上次读取的电量")
          ) : d.health != null ? (
            t("电池健康度") + " " + d.health + "%"
          ) : d.millivolts > 0 ? (
            (d.millivolts / 1000).toFixed(2) + " V"
          ) : (
            d.detail || ""
          )}
        </span>
      </button>
    </Card>
  )
}
type Props = { snap: Snapshot; inspect: (key: string) => void }
export function Overview({ snap, inspect }: { snap: Snapshot; inspect: Props["inspect"] }) {
  const [query, setQuery] = useState("")
  const [filter, setFilter] = useState("all")
  const all = snap.devices
  const visible = all.filter((d) => !d.pref.hidden)
  const by = (key: string) =>
    key === "hidden"
      ? all.filter((d) => d.pref.hidden)
      : visible.filter((d) => key === "all" || phase(d) === key)
  const shown = by(filter).filter((d) =>
    [d.title, d.name, d.via, d.kind, d.pref.caption]
      .join(" ")
      .toLowerCase()
      .includes(query.trim().toLowerCase()),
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
        <div className="flex min-w-0 flex-wrap items-center gap-1">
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
        <Battery size={20} className="text-accent pointer-events-none" />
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
              className={"peek " + color(d, d.pref.threshold ?? snap.settings.threshold)}
              onClick={() => void action("inspect", { key: d.key })}
            >
              <SymbolIcon d={d} devices={snap.devices} small />
              <span className="min-w-0 flex-1 flex flex-col gap-1">
                <span className="text-sm truncate font-semibold">{d.title}</span>
                <span className="text-xs text-muted truncate">
                  {d.batteries?.length && d.connected && !d.asleep ? (
                    <Cells d={d} percent={hover_percent} />
                  ) : (
                    status(d, d.pref.threshold ?? snap.settings.threshold)
                  )}
                </span>
              </span>
              <span className="w-14 flex flex-col items-end gap-1">
                {hover_percent && (
                  <span className="font-semibold text-sm flex items-center gap-0.5">
                    {d.live && d.charging && <Zap size={12} />}
                    <Level d={d} />
                  </span>
                )}
                <Bar d={d} />
              </span>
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

const optionLabels: Record<string, string> = {
  lights: "灯光",
  voice: "语音提示",
  sidetone: "侧音",
  eq: "均衡器预设",
  inactive: "自动关闭（分钟）",
}
export function Details({
  snap,
  d,
  close,
  history,
}: {
  snap: Snapshot
  d: Device
  close: () => void
  history: () => void
}) {
  const [pref, set] = useState(d.pref)
  const [busy, setBusy] = useState(false)
  const [error, setError] = useState("")
  function patch(p: Partial<Preference>) {
    set((old) => ({ ...old, ...p }))
  }
  async function run(fn: () => Promise<void>) {
    setError("")
    setBusy(true)
    try {
      await fn()
    } catch (e) {
      setError(String(e))
    } finally {
      setBusy(false)
    }
  }
  const settings = [...new Set(d.choices.map((c) => c.setting))]
  const preview = { ...d, pref }
  return (
    <Modal>
      <Modal.Backdrop
        isOpen
        onOpenChange={(v) => {
          if (!v) close()
        }}
      >
        <Modal.Container scroll="inside">
          <Modal.Dialog className="sm:max-w-[520px]">
            <Modal.CloseTrigger />
            <Modal.Header>
              <div className="flex gap-4 items-center min-w-0 pr-5">
                <SymbolIcon d={preview} devices={snap.devices} />
                <div className="min-w-0">
                  <Modal.Heading className="truncate">{d.name}</Modal.Heading>
                  <div className="text-sm text-muted flex gap-2 items-center mt-1">
                    {d.via} · {status(d, d.pref.threshold ?? snap.settings.threshold)}{" "}
                    {d.connected && <Level d={d} />}
                  </div>
                </div>
              </div>
            </Modal.Header>
            <Modal.Body>
              <div className="flex flex-col gap-4 text-sm py-1">
                {d.batteries?.length || d.detail || d.health != null ? (
                  <div className="bg-surface-secondary rounded-xl px-4 py-3 space-y-1">
                    {d.batteries?.map((cell) => (
                      <div className="flex items-center justify-between gap-3" key={cell.name}>
                        <strong>{cell.name}</strong>
                        {cell.online && d.connected ? (
                          <div className="flex gap-2 items-center">
                            {cell.muted && (
                              <span className="inline-flex gap-1 items-center">
                                <MicOff size={14} />
                                {t("已静音")}
                              </span>
                            )}
                            {cell.charging && (
                              <span className="inline-flex gap-1 items-center">
                                <Zap size={14} />
                                {t("充电中")}
                              </span>
                            )}
                            {cell.percent >= 0 ? cell.percent + "%" : t("在线")}
                          </div>
                        ) : (
                          <span className="text-muted">{t("离线")}</span>
                        )}
                      </div>
                    ))}
                    {d.detail && (
                      <p className="text-xs text-muted">
                        {d.detail.replace("Noise reduction", t("降噪档位"))}
                      </p>
                    )}
                    {d.health != null && (
                      <p className="text-xs text-muted">
                        {t("电池健康度")} {d.health}% · {d.fullMwh} / {d.designMwh} mWh
                      </p>
                    )}
                  </div>
                ) : null}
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
                    {t("图标标记")}
                    <Input
                      placeholder={t("自动编号")}
                      maxLength={4}
                      value={pref.caption}
                      onChange={(e) => patch({ caption: e.target.value })}
                    />
                  </label>
                </div>
                <div className="flex justify-between items-center">
                  <label className="flex gap-2 items-center">
                    {t("图标颜色")}
                    <input
                      type="color"
                      aria-label={t("图标颜色")}
                      className="w-8 h-7 cursor-pointer"
                      value={"#" + ((pref.color ?? 0x2885f8) & 0xffffff).toString(16).padStart(6, "0")}
                      onChange={(e) => patch({ color: parseInt(e.target.value.slice(1), 16) })}
                    />
                    <Button size="sm" variant="ghost" onPress={() => patch({ color: null })}>
                      {t("默认")}
                    </Button>
                  </label>
                  <label className="flex gap-3 items-center">
                    {t("排序")}
                    <Input
                      type="number"
                      className="w-23"
                      min={-999}
                      max={999}
                      value={String(pref.order)}
                      onChange={(e) =>
                        patch({ order: Math.max(-999, Math.min(999, Math.trunc(+e.target.value))) })
                      }
                    />
                  </label>
                </div>
                <div className="grid grid-cols-2 gap-3">
                  <label className="field">
                    {t("低电提醒")} (%)
                    <Input
                      type="number"
                      min={0}
                      max={100}
                      placeholder={t("默认") + " · " + snap.settings.threshold}
                      value={pref.threshold == null ? "" : String(pref.threshold)}
                      onChange={(e) =>
                        patch({
                          threshold:
                            e.target.value === ""
                              ? null
                              : Math.max(0, Math.min(100, Math.trunc(+e.target.value))),
                        })
                      }
                    />
                  </label>
                  <label className="field">
                    {t("充电目标提醒")} (%)
                    <Input
                      type="number"
                      min={0}
                      max={99}
                      value={String(pref.charge_limit)}
                      onChange={(e) =>
                        patch({ charge_limit: Math.max(0, Math.min(99, Math.trunc(+e.target.value))) })
                      }
                    />
                  </label>
                </div>
                <p className="text-xs text-muted -mt-2">
                  {t("填 0 关闭提醒，低电提醒留空则跟随全局设置。")}
                </p>
                {(
                  [
                    ["hidden", t("隐藏设备并停用提醒")],
                    ...(d.kind === "gamepad" && d.key.startsWith("bt:")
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
                {settings.map((setting) => (
                  <label key={setting} className="field">
                    {t(optionLabels[setting] ?? setting)}
                    <select
                      className="p-2 rounded-lg bg-default"
                      value=""
                      onChange={(e) => {
                        const value = Number(e.target.value)
                        if (window.confirm(t("确定应用耳机设置？")))
                          void run(async () => {
                            await action("headset", { key: d.key, setting, value })
                          })
                      }}
                    >
                      <option disabled value="">
                        {t("选择设置值")}
                      </option>
                      {d.choices
                        .filter((c) => c.setting === setting)
                        .map((c) => (
                          <option value={c.value} key={c.value}>
                            {c.value}
                          </option>
                        ))}
                    </select>
                  </label>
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
                <Button
                  variant="danger-soft"
                  isIconOnly
                  aria-label={t("移除设备")}
                  onPress={() => {
                    if (window.confirm(t("从列表中移除此设备？历史记录会保留。")))
                      void run(async () => {
                        await action("forget", { key: d.key })
                        close()
                      })
                  }}
                >
                  <Trash2 size={16} />
                </Button>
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
