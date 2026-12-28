import { useMemo, useState } from "react"
import { Button, Card, Switch } from "@heroui/react"
import { BatteryMedium, Gamepad2, Keyboard, PanelsTopLeft } from "lucide-react"
import { localizeMessage, t } from "./i18n"
import { call, type DesktopKey, type QuickView, type Settings, type Snapshot } from "./model"
import { AnchorPicker, freeShortcut, MonitorPicker, ShortcutControl, shortcutInUse, SliderControl } from "./GameOverlaySettings"
import { NativeBadgePreview } from "./NativeBadgePreview"
import { usePendingAppearance } from "./usePendingAppearance"
import { useDisplays } from "./DisplayPlacement"
import "./quick-view.css"

type Binding = [DesktopKey, string, string]
const actions: Binding[] = [
  ["toggle","显示或隐藏主窗口","W"], ["lowest","查看最低电量设备","L"],
  ["pin","固定或取消固定电量列表","P"], ["island","展开或收起灵动岛","I"],
  ["refresh","刷新设备","R"],
]
const pages: Binding[] = [
  ["overview","设备总览","B"], ["game_page","游戏模式","G"], ["island_page","灵动岛","D"],
  ["history","电量历史","H"], ["profiles","自定义设备","C"], ["capture","USB 抓包","U"],
  ["library","设备库","V"], ["help","使用帮助","F1"],
  ["support","申请设备支持","A"], ["settings","设置","S"],
]

type Props = {
  snap: Snapshot
  save: (patch: Partial<Settings>) => Promise<void>
}

function ListOptions({snap,save}:Props) {
  const s=snap.settings
  const displays=useDisplays()
  const defaults=useMemo<QuickView>(()=>({monitor:"",x:50,y:50,scale:100,show_offline:true,...s.quick_view}),[s.quick_view])
  const [v,stage]=usePendingAppearance(defaults,true)
  const [error,fail]=useState("")
  function patch(quick_view:Partial<QuickView>) {
    fail("")
    const undo=stage(quick_view)
    void save({quick_view}).catch(e=>{undo();fail(localizeMessage(e))})
  }
  const readings=snap.devices.filter(d=>!d.pref.hidden && (v.show_offline || d.connected)).map(d=>
    [d.key,d.title,d.icon,d.kind,d.live,d.level,d.connected,d.asleep,d.charging,d.percent,d.full,
      d.reportedFull,d.inferredFull,d.hardwareLow,d.pref.display_icon,d.pref.levels,d.batteries])
  return <div className="quick-placement">
    <div className="game-field">
      <strong>{t("浮窗位置")}</strong>
      <MonitorPicker value={v.monitor} change={monitor=>patch({monitor})}/>
      <div className="quick-position">
        <AnchorPicker x={v.x} y={v.y} change={(x,y)=>patch({x,y})} />
        <div className="game-field">
          <SliderControl label={t("距左侧")} min={0} max={100} value={v.x} onCommit={x=>patch({x})}/>
          <SliderControl label={t("距顶部")} min={0} max={100} value={v.y} onCommit={y=>patch({y})}/>
        </div>
      </div>
      <SliderControl label={t("浮窗大小")} min={80} max={175} step={5} value={v.scale} onCommit={scale=>patch({scale})}/>
      <div className="game-inline">
        <span>{t("显示未连接的设备")}</span>
        <Switch aria-label={t("显示未连接的设备")} isSelected={v.show_offline} onChange={show_offline=>patch({show_offline})}>
          <Switch.Content><Switch.Control><Switch.Thumb /></Switch.Control></Switch.Content>
        </Switch>
      </div>
      {error && <p role="alert" className="text-danger">{error}</p>}
    </div>
    <div className="game-field">
      <strong>{t("预览")}</strong>
      <div className="quick-preview" dir="ltr">
        <div style={{left:v.x+"%",top:v.y+"%",transform:"translate(-"+v.x+"%,-"+v.y+"%)"}}>
          <NativeBadgePreview command="preview_quick_list"
            data={[s.quick_view,readings,s.language,s.levels,s.dark,s.theme_dark,s.theme_light,displays]} />
        </div>
      </div>
    </div>
  </div>
}

export function ShortcutSettings({ snap, save }: Props) {
  const [error, setError] = useState<{action:string; message:string}>()
  const s = snap.settings
  const enabled = s.shortcuts_enabled !== false
  const game = s.game_overlay
  function policy(name: "shortcuts_enabled" | "game_keys_only", label: string, selected: boolean) {
    return <div className="flex items-center justify-between gap-3">
      <strong className="min-w-0 wrap-anywhere">{t(label)}</strong>
      <Switch aria-label={t(label)} isSelected={selected} isDisabled={!enabled && name==="game_keys_only"}
        onChange={v=>{
          setError(undefined)
          void save({[name]:v}).catch(e=>setError({action:"policy",message:localizeMessage(e)}))
        }}>
        <Switch.Content><Switch.Control><Switch.Thumb /></Switch.Control></Switch.Content>
      </Switch>
    </div>
  }
  const assigned = { ...s.shortcuts, game: game?.shortcut }
  function row([action, label, preferred]: [DesktopKey | "game", string, string]) {
    const chord = assigned[action]
    const warn = (message:string) => setError({action,message})
    const hud = action === "game"
    const conflict = hud ? snap.gameOverlay?.conflict : snap.shortcuts?.[action] === "conflict"
    const change = (value:string | null) => {
      const others = Object.entries(assigned).filter(([id])=>id !== action).map(([,key])=>key)
      if (value && shortcutInUse(value, others)) {
        warn(t("快捷键不可用，请换一组或重试。"))
        return
      }
      setError(undefined)
      void save(hud ? {game_overlay:{shortcut:value}} : {shortcuts:{[action]:value}})
        .catch(e=>warn(localizeMessage(e)))
    }
    const retry = () => {
      setError(undefined)
      void (hud ? call("game_overlay_action",{action:"retry"}) : call("retry_shortcuts"))
        .catch(e=>warn(localizeMessage(e)))
    }
    return <div key={action} className="shortcut-row game-field" role="group" aria-label={t(label)}>
      <div className="game-inline">
        <strong>{t(label)}</strong>
        <Switch aria-label={t(label)} isSelected={!!chord} isDisabled={hud && game?.mode==="shortcut"}
          onChange={v=>{
            if (v) void freeShortcut(preferred,Object.values(assigned)).then(change)
            else change(null)
          }}>
          <Switch.Content><Switch.Control><Switch.Thumb /></Switch.Control></Switch.Content>
        </Switch>
      </div>
      {!chord && ["quick","overview","refresh","game_page"].includes(action)
        && !shortcutInUse("Ctrl+Alt+"+preferred, Object.values(assigned)) &&
        <span className="text-xs text-muted">{t("建议快捷键")} · <bdi dir="ltr">Ctrl+Alt+{preferred}</bdi></span>}
      {chord && <ShortcutControl value={chord} set={change}/>}
      {action==="island" && chord && !s.island?.enabled && <p>{t("启用灵动岛后生效。")}</p>}
      {enabled && hud && game?.mode==="shortcut" && <p>{t("按键查看")} · {t("浮窗快捷键")}</p>}
      {error?.action===action && <p role="alert" className="text-danger">{error.message}</p>}
      {enabled && chord && conflict && <div className="game-inline">
        <span role="alert" className="text-danger">{t("快捷键不可用，请换一组或重试。")}</span>
        <Button size="sm" variant="secondary" onPress={retry}>{t("重试")}</Button>
      </div>}
    </div>
  }
  return <>
    <Card className="personal-panel col-span-full">
      {policy("shortcuts_enabled","启用快捷键",enabled)}
      {policy("game_keys_only","游戏模式下仅保留游戏浮窗快捷键",!!s.game_keys_only)}
      {!enabled && <p className="text-[13px] text-muted">{t("快捷键已停用，已保留按键设置。")}</p>}
      {error?.action==="policy" && <p role="alert" className="text-danger">{error.message}</p>}
    </Card>
    <Card className="personal-panel shortcut-list quick-list">
      <Card.Title className="settings-title flex items-center gap-2"><BatteryMedium size={18} aria-hidden />{t("快速查看电量")}</Card.Title>
      {enabled && <p className="text-[13px] text-muted">{t(s.game_keys_only ? "按住显示设备列表，松开即隐藏。"
        : "按住显示设备列表，松开即隐藏。游戏模式下也响应，不拦截鼠标。")}</p>}
      {row(["quick","按住查看电量","Q"])}
      {!!s.shortcuts?.quick && <ListOptions snap={snap} save={save}/>}
    </Card>
    <div className="grid min-w-0 gap-4">
      <Card className="personal-panel shortcut-list">
        <Card.Title className="settings-title flex items-center gap-2"><Keyboard size={17} aria-hidden />{t("常用操作")}</Card.Title>
        {enabled && <p className="text-[13px] text-muted">{t("游戏模式或全屏时暂停桌面快捷键。")}</p>}
        {actions.map(row)}
      </Card>
      <Card className="personal-panel shortcut-list">
        <Card.Title className="settings-title flex items-center gap-2"><Gamepad2 size={17} aria-hidden />{t("游戏模式")}</Card.Title>
        {enabled && <p className="text-[13px] text-muted">{t("只在游戏模式生效且开启浮窗时注册快捷键。")}</p>}
        {row(["game","游戏电量浮窗","B"])}
      </Card>
    </div>
    <Card className="personal-panel shortcut-list">
      <Card.Title className="settings-title flex items-center gap-2"><PanelsTopLeft size={17} aria-hidden />{t("页面导航")}</Card.Title>
      {pages.map(row)}
    </Card>
  </>
}
