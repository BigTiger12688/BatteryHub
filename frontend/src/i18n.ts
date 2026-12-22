import { profileLabels } from "./profileLabels"
import { assistLabels } from "./assistLabels"
import { helpLabels } from "./helpLabels"
import { runtimeLabels, localizeRuntime } from "./runtimeLabels"
import { updateLabels } from "./updateLabels"
import { extra } from "./extra"
import { call } from "./model"

const labels: Record<string, string> = {
  ...helpLabels,
  ...runtimeLabels,
  ...updateLabels,
  ...assistLabels,
  ...extra,
  ...profileLabels,
  "电量分析": "Battery analysis",
  "采样记录": "Sample log",
  "原始电量": "Raw level",
  "电压校准": "Voltage calibration",
  "最终显示": "Displayed",
  "未使用": "Not used",
  "可能已充满": "Likely fully charged",
  "充电已停止，满格读数保持稳定。": "Charging stopped and the gauge stayed full.",
  "仍在充电，满格不代表已充满。": "Still charging. A full gauge does not confirm completion.",
  "正在确认充电是否结束": "Checking if charging has stopped",
  "等待确认电量回升": "Checking a rise in level",
  "等待确认电压下降": "Checking a voltage dip",
  "正在核对充电时的跳变": "Checking a jump during charging",
  "采用新的稳定读数": "Using the new stable reading",
  "设备确认充满": "Device confirmed full charge",
  "采用设备上报值": "Using the reported level",
  "按电压曲线换算": "Using the voltage curve",
  "自动学习": "Learned patterns",
  "采样间隔": "Sample interval",
  "电压波动": "Voltage fluctuation",
  "充电步长": "Charging step",
  "每步用时": "Time per step",
  "更多特征": "More patterns",
  "放电步长": "Discharge step",
  "唤醒后回升": "Rise after wake",
  "接电跳变": "Jump on plug-in",
  "断电变化": "Change on unplug",
  "满格后回落": "Drops from 100%",
  "未充电时回升": "Rises without charging",
  "样本不足": "Not enough samples",
  "仅看变化": "Changes only",
  "仅看干预": "Adjustments only",
  "最新读数": "Latest reading",
  "复制报告": "Copy report",
  "重新学习": "Relearn",
  "清除此设备的学习数据？电量历史将保留。": "Reset learning for this device? Battery history will be kept.",
  "充电状态": "Charging status",
  "仅本次运行": "This session only",
  "未充电": "Not charging",
  "典型回升幅度": "Typical rebound",
  "满格最短观察时间": "Minimum time at 100%",
  "暂缓更新次数": "Readings held",
  "有效采样": "Valid samples",
  "暂时保留上次读数": "Keeping the last reading",
  "设备详情": "Device details",
  "修改别名…": "Rename…",
  "复制电量": "Copy battery level",
  "复制上次电量": "Copy last battery level",
  "静音低电提醒": "Mute low battery alerts",
  "恢复低电提醒": "Restore low battery alerts",
  "隐藏设备…": "Hide device…",
  "隐藏": "Hide",
  "取消隐藏": "Unhide device",
  "刷新设备": "Refresh devices",
  "撤销": "Undo",
  "剪切": "Cut",
  "复制": "Copy",
  "粘贴": "Paste",
  "全选": "Select all",
  "请按 Ctrl+V 粘贴。": "Press Ctrl+V to paste.",
  "设备库为内置驱动补充适配规则，通过 Cloudflare R2 或 GitHub 独立更新。": "The device library adds rules to the built-in drivers. It updates separately via Cloudflare R2 or GitHub.",
  "请在 BatteryHub 桌面窗口中打开此页面。": "Open this page in the BatteryHub desktop app.",
  "左耳": "Left",
  "右耳": "Right",
  "充电盒": "Case",
  "？": "?",
  使用帮助: "Help",
  关于作者: "About the author",
  等待重连: "Waiting to reconnect",
  切换浅色模式: "Switch to light mode",
  切换深色模式: "Switch to dark mode",
  外观模式: "Appearance",
  电量不足: "Very low",
  即将耗尽: "Almost empty",
  低电量阈值: "Battery thresholds",
  低电量通知: "Low battery notifications",
  恢复默认: "Reset",
  查看: "View",
  提醒效果: "Alert appearance",
  可设: "Range",
  无线键盘: "Wireless keyboard",
  浅色和深色托盘图标: "Tray icons on light and dark backgrounds",
  "全局低电通知已关闭，图标仍会更新。":
    "Low battery notifications are off for all devices. Icons will still update.",
  "仅关闭此设备的低电通知，图标仍显示全局档位。":
    "Only this device’s low battery alerts are off. Its icon uses global thresholds.",
  "无法显示托盘图标，请重新打开设置。": "Cannot display icons. Reopen Settings to try again.",
  "从上到下逐档降低。调整后自动保存。": "Set three decreasing thresholds. Changes save automatically.",
  "查看托盘图标与通知示例，不会发送通知。":
    "See the tray icon and a sample notification.",
  "放电时每档提醒一次。关闭后，托盘图标仍随电量变化。":
    "Notify once per level while discharging. The icon always reflects battery levels.",
  跟随全局: "Use defaults",
  自定义: "Custom",
  静音提醒: "Mute",
  全局阈值: "Default levels",
  "填 0 关闭充电目标提醒。": "Enter 0 to disable the charging target.",
  设备总览: "Dashboard",
  电量历史: "Battery history",
  自定义设备: "Custom devices",
  设置: "Settings",
  我的设备: "My devices",
  添加设备: "Add device",
  刷新: "Refresh",
  全部: "All",
  已连接: "Connected",
  休眠: "Asleep",
  未连接: "Offline",
  等待读数: "Waiting for a battery reading",
  满格: "Full bars",
  已充满: "Full",
  充电中: "Charging",
  电量偏低: "Low battery",
  上次电量: "Last known",
  等待重新连接: "Waiting for connection",
  上次读取的电量: "Asleep · cached",
  电池健康度: "Battery health",
  已隐藏: "Hidden",
  搜索设备: "Search devices",
  "正在扫描设备…": "Scanning…",
  未找到设备: "No devices found",
  "唤醒设备，检查连接后刷新。": "Wake your device, check the connection and refresh.",
  "试试其他筛选条件。": "Try another filter.",
  清除筛选: "Clear filters",
  取消固定: "Unpin",
  固定浮窗: "Pin device list",
  打开主界面: "Open dashboard",
  在线: "online",
  离线: "Offline",
  已静音: "Muted",
  降噪档位: "Noise reduction",
  设备别名: "Device alias",
  默认: "Use default",
  排序: "Order",
  低电提醒: "Low battery alert",
  充电目标提醒: "Charge target alert",
  隐藏设备并停用提醒: "Hide and silence alerts",
  空闲时保持连接: "Keep connected when idle",
  移除设备: "Remove device",
  "从列表中移除此设备？历史记录会保留。": "Remove this device and keep its history?",
  取消: "Cancel",
  保存: "Save",
  演示模式: "Demo",
  上次更新: "Updated",
  最小化: "Minimize",
  最大化或还原: "Maximize or restore",
  最小化到托盘: "Closing the window keeps monitoring in the tray",
  "正在读取设备…": "Checking devices…",
  重新加载: "Reload",
  暂无读数: "No readings",
  未知: "Unknown",
  设备异常: "Device error",
  电量耗尽: "Empty",
  电量极低: "Critical",
  电量低: "Low",
  正常: "Normal",
  电量适中: "Medium",
  电量较高: "High",
  电量充足: "Good",
  演示数据: "Demo",
  试发通知: "Send sample alert",
  "使用 Windows 系统通知": "Use Windows notifications",
  "在 Windows 通知中心接收提醒，关闭 BatteryHub 自定义卡片。": "Use the Windows notification center instead of BatteryHub cards.",
  关闭: "Dismiss",
  设备列表: "My devices",
  没有在线设备: "No devices online",
}
let table = new Map<string, string>()
let current = ""
export function localeCode(): string {
  return current || "en"
}
export function dateLocale(): string {
  try {
    return Intl.getCanonicalLocales(localeCode())[0]
  } catch {
    return "en"
  }
}
export function localizeMessage(input: unknown): string {
  return localizeRuntime(input instanceof Error ? input.message : String(input ?? ""), t)
}

export async function prepare(locale: string) {
  if (locale === current) return
  const entries = Object.entries(labels)
  const values = locale === "zh-CN" ? [] : await call<string[]>("phrases", { locale, labels: entries })
  table = new Map(values.map((s, i) => [entries[i][0], s]))
  document.documentElement.lang = locale
  current = locale
}
export function t(cn: string): string {
  return table.get(cn) ?? cn
}
