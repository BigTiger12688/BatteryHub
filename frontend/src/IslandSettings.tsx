import { useMemo, useState } from "react"
import { Card, Switch } from "@heroui/react"
import { Bell, MousePointer2, RectangleHorizontal, SlidersHorizontal } from "lucide-react"
import { localizeMessage, t } from "./i18n"
import type { BatteryIsland, Settings, Snapshot } from "./model"
import { Options } from "./DeviceDisplay"
import { useDisplays } from "./DisplayPlacement"
import { designNames } from "./designNames"
import { Choose, MonitorPicker, OverlayDevices, SliderControl } from "./GameOverlaySettings"
import { NativeBadgePreview } from "./NativeBadgePreview"
import { usePendingAppearance } from "./usePendingAppearance"
import "./island.css"

const defaults: BatteryIsland = {
  enabled: false, monitor: "", edge: "top", offset: 50, inset: 8, scale: 100,
  shape: "pill", visibility: "always", opacity: 100, appearance: "dark",
  interaction: "hover", hover_ms: 140, duration_sec: 4, on_connect: true, on_sleep: true, on_low: true,
  on_charge: true, show_offline: true, focus: null, devices: null,
}
type Patch = (change: Partial<BatteryIsland>) => void
type Stage = "compact" | "event" | "expanded"

function IslandPreview({ snap, c }: { snap: Snapshot; c: BatteryIsland }) {
  const [view, setView] = useState<Stage>("compact")
  const displays = useDisplays()
  const vertical = c.edge === "left" || c.edge === "right"
  const visible = c.visibility !== "events"
  const stage = !visible && view === "compact" ? "event" : view
  const inset = c.shape === "notch" || c.visibility === "edge" ? 0 : c.inset * c.scale / 100
  const gap = 6 * c.scale / 100
  const values = snap.devices.filter(d => !d.pref.hidden && (!c.devices || c.devices.includes(d.key)))
    .map(d => [d.key,d.title,d.icon,d.kind,d.live,d.level,d.connected,d.asleep,d.charging,d.percent,
      d.full,d.reportedFull,d.inferredFull,d.hardwareLow,d.pref.display_icon,d.pref.levels,d.batteries])
  const s = snap.settings
  // Use the actual native pixels. The preview canvas shrinks only if the
  // available space is smaller than the selected display's artwork.
  return <div className="game-field island-preview">
    <div className="island-stage" data-edge={c.edge}
      style={{ justifyContent: c.edge === "left" ? "start" : c.edge === "right" ? "end" : "stretch",
        alignItems: c.edge === "bottom" ? "end" : "start",
        padding: ["top","right","bottom","left"].map(edge => (edge === c.edge ? inset : gap) + "px").join(" "),
        minHeight: Math.max(202, c.scale * 1.5 + gap + (vertical ? gap : inset)) }}>
      <div className="island-sample" style={{ opacity:c.opacity/100,
        [vertical ? "top" : "left"]: c.offset + "%",
        transform: (vertical ? "translateY(-" : "translateX(-") + c.offset + "%)" }}>
        <NativeBadgePreview command="preview_island" args={{stage}}
          data={[s.island,values,s.language,s.levels,s.dark,s.theme_dark,s.theme_light,displays]} />
      </div>
    </div>
    <Options label={t("预览")} value={stage} select={setView}
      choices={[...(visible ? [["compact","收起"] as const] : []),["event","动态提醒"],["expanded","展开"]]} />
  </div>
}

function Position({ c, patch }: { c: BatteryIsland; patch: Patch }) {
  return <div className="game-field">
    <strong>{t("显示位置")}</strong>
    <MonitorPicker value={c.monitor} change={monitor => patch({ monitor })} />
    <Options label={t("屏幕边缘")} value={c.edge}
      choices={[["top","顶部"],["bottom","底部"],["left","左侧"],["right","右侧"]]}
      select={edge => patch({edge})} />
    <SliderControl label={t(c.edge === "top" || c.edge === "bottom" ? "距左侧" : "距顶部")}
      value={c.offset} min={0} max={100} onCommit={offset => patch({offset})} />
    {c.shape === "pill" && c.visibility !== "edge" &&
      <SliderControl label={t("边缘间距")} value={c.inset} min={0} max={64} unit=" px" onCommit={inset => patch({inset})} />}
  </div>
}

function Toggle({ label, value, onChange, disabled }: {
  label: string; value: boolean; onChange: (v: boolean) => void; disabled?: boolean
}) {
  return <div className="game-inline">
    <span>{label}</span>
    <Switch aria-label={label} isSelected={value} isDisabled={disabled} onChange={onChange}>
      <Switch.Content><Switch.Control><Switch.Thumb /></Switch.Control></Switch.Content>
    </Switch>
  </div>
}

const events = [
  ["on_connect","连接或断开"],
  ["on_sleep","休眠或唤醒"],
  ["on_charge","开始充电、停止充电或充满"],
  ["on_low","低电提醒"],
] as const

export function IslandSettings({ snap, save }: { snap: Snapshot; save: (p: Partial<Settings>) => Promise<void> }) {
  const current = useMemo(() => ({ ...defaults, ...snap.settings.island }), [snap.settings.island])
  const [c, stage] = usePendingAppearance(current,true)
  const [error,setError] = useState("")
  const patch: Patch = island => {
    setError("")
    const undo = stage(island)
    void save({island}).catch(reason => { undo(); setError(localizeMessage(reason)) })
  }
  const devices = snap.devices.filter(d => !d.pref.hidden)
  const names = designNames(devices)
  const selected = devices.filter(d => !c.devices || c.devices.includes(d.key))
  const focus: [string,string][] = [["auto",t("自动显示最低电量")],
    ...selected.map(d => ["key:"+d.key,names.get(d.key) ?? d.title] as [string,string])]
  if (c.focus && !selected.some(d => d.key === c.focus)) focus.push(["key:"+c.focus,t("未连接")])
  const count = events.filter(([key]) => c[key]).length
  return <div className="island-config">
    <Card className="personal-panel">
      <div className="game-inline">
        <Card.Title className="settings-title flex min-w-0 items-center gap-2"><RectangleHorizontal className="shrink-0" size={17} aria-hidden />{t("在屏幕边缘显示设备电量")}</Card.Title>
        <Switch aria-label={t("灵动岛")} isSelected={c.enabled} onChange={enabled => patch({enabled})}>
          <Switch.Content><Switch.Control><Switch.Thumb /></Switch.Control></Switch.Content>
        </Switch>
      </div>
      {error && <p role="alert" className="text-danger">{error}</p>}
      <IslandPreview snap={snap} c={c} />
      <div className="game-field">
        <strong>{t("显示时机")}</strong>
        <Options label={t("显示时机")} value={c.visibility}
          choices={[["always","常驻"],["edge","贴边收起"],["low","低电时常驻"],["charging","充电时常驻"],["events","仅提醒时显示"]]}
          select={visibility => patch({visibility,
            ...(visibility === "edge" && c.interaction === "through" ? {interaction:"hover"} : {}),
            ...(visibility === "events" && !count ? {on_low:true} : {})})} />
        {["low","charging"].includes(c.visibility) &&
          <p>{t("仅所选设备满足条件时常驻。动态提醒仍按下方设置短暂显示。")}</p>}
        <p>{t("全屏时自动隐藏，不影响游戏电量浮窗。")}</p>
      </div>
    </Card>
    <Card className="personal-panel game-fields">
      <Position c={c} patch={patch}/>
      <div className="game-field">
        <strong>{t("浮窗外观")}</strong>
        <Options label={t("浮窗外观")} value={c.shape} choices={[["pill","胶囊"],["notch","刘海"]]} select={shape => patch({shape})} />
        <Options label={t("浮窗配色")} value={c.appearance}
          choices={[["dark","深色"],["light","浅色"],["theme","跟随主题"]]} select={appearance => patch({appearance})} />
        <SliderControl label={t("浮窗大小")} min={80} max={175} step={5} value={c.scale} onCommit={scale => patch({scale})} />
        <SliderControl label={t("不透明度")} min={50} max={100} value={c.opacity} onCommit={opacity => patch({opacity})} />
      </div>
    </Card>
    <Card className="personal-panel game-fields">
      <div className="game-field">
        <strong className="flex items-center gap-2"><MousePointer2 size={16} aria-hidden/>{t("展开方式")}</strong>
        <Options label={t("展开方式")} value={c.interaction}
          choices={[["hover","悬停"],["click","单击"],...(c.visibility === "edge" ? [] : [["through","鼠标穿透"] as const])]}
          select={interaction=>patch({interaction})} />
        {c.interaction === "hover" &&
          <SliderControl label={t("悬停延迟")} min={0} max={1000} step={20} unit=" ms"
            value={c.hover_ms} onCommit={hover_ms=>patch({hover_ms})} />}
        <strong>{t("优先显示")}</strong>
        <Choose label={t("优先显示")} choices={focus} value={c.focus ? "key:"+c.focus : "auto"}
          set={id=>patch({focus:id === "auto" ? null : id.slice(4)})} />
        <Toggle label={t("显示未连接的设备")} value={c.show_offline} onChange={show_offline=>patch({show_offline})} />
      </div>
      <div className="game-field island-alerts">
        <strong className="flex items-center gap-2"><Bell size={16} aria-hidden />{t("动态提醒")}</strong>
        <div className="island-alert-events">
          {events.map(([field,label])=><Toggle key={field} label={t(label)} value={c[field]}
            disabled={c.visibility === "events" && count === 1 && c[field]}
            onChange={v=>patch({[field]:v})} />)}
        </div>
        <SliderControl label={t("停留时间")} value={c.duration_sec} unit={" "+t("秒")} min={2} max={12}
          onCommit={duration_sec=>patch({duration_sec})} />
      </div>
    </Card>
    <Card className="personal-panel">
      <Card.Title className="settings-title flex items-center gap-2"><SlidersHorizontal size={17} aria-hidden />{t("浮窗设备")}</Card.Title>
      <OverlayDevices devices={devices} list={c.devices} specificHint="只影响灵动岛。"
        update={ids=>patch({devices:ids,...(ids && c.focus && !ids.includes(c.focus) ? {focus:null} : {})})}/>
    </Card>
  </div>
}
