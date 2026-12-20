import { extra } from "./extra"
import { call } from "./model"

const labels: Record<string, string> = {
  ...extra,
  快捷键参考: "Shortcut reference",
  搜索快捷键: "Search shortcuts",
  "搜索组合键、应用或英文说明": "Search shortcuts, apps, or descriptions",
  没有匹配的快捷键: "No matching shortcuts",
  设备总览: "Dashboard",
  电量历史: "Battery history",
  音频控制: "Mixer",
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
  图标标记: "Icon label",
  自动编号: "Automatic",
  图标颜色: "Icon color",
  默认: "Use default",
  排序: "Order",
  低电提醒: "Low battery alert",
  充电目标提醒: "Charge target alert",
  "填 0 关闭提醒，低电提醒留空则跟随全局设置。":
    "Use 0 to disable. Leave the low battery threshold blank to use the default.",
  隐藏设备并停用提醒: "Hide and silence alerts",
  空闲时保持连接: "Keep connected when idle",
  灯光: "Lights",
  侧音: "Sidetone",
  均衡器预设: "Equalizer preset",
  "自动关闭（分钟）": "Auto-off (min)",
  语音提示: "Voice prompts",
  "确定应用耳机设置？": "Apply headset settings?",
  选择设置值: "Choose a value",
  移除设备: "Remove device",
  "从列表中移除此设备？历史记录会保留。": "Remove this device and keep its history?",
  取消: "Cancel",
  保存: "Save",
  演示模式: "Demo",
  正在监控: "Monitoring",
  上次更新: "Updated",
  最低电量: "Lowest battery",
  最小化: "Minimize",
  最大化或还原: "Maximize or restore",
  最小化到托盘: "Closing the window keeps monitoring in the tray",
  "退出 BatteryHub": "Exit BatteryHub",
  "正在读取设备…": "Checking devices…",
  重新加载: "Reload",
  暂无读数: "No readings",
  演示数据: "Demo",
  持续监测设备电量: "Monitoring battery levels",
  设备列表: "My devices",
  没有在线设备: "No devices online",
}
let table = new Map<string, string>()
let current = ""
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
