import { deviceSymbol, type DeviceSymbol } from "./deviceSymbols.ts"
import type { Device } from "./model"

const names: Record<DeviceSymbol, string> = {
  mouse: "鼠标", keyboard: "键盘", gamepad: "手柄", headset: "耳机", microphone: "麦克风",
  speaker: "音箱", phone: "手机", laptop: "笔记本", tablet: "平板", battery: "电池",
}
const normalize = (s: string) => s.normalize("NFKC").toLowerCase()
const bluetooth = /bluetooth|(?:^|[^a-z])(?:bt|ble|btle)(?![a-z])|蓝牙|藍牙/i

// Search the physical device, even when the user chose different artwork or
// a nickname. Keep the numbered label so duplicate design targets stay distinct.
export function deviceMatcher(query: string, translate: (s: string) => string) {
  const words = normalize(query).trim().split(/\s+/).filter(Boolean)
  return (device: Pick<Device, "name" | "title" | "kind" | "icon" | "via">, label?: string) => {
    if (!words.length) return true
    const symbol = deviceSymbol(device.kind) ?? deviceSymbol(device.icon)
    const type = symbol ? translate(names[symbol]) : translate("其他")
    const radio = bluetooth.test(device.via) ? translate("蓝牙") : ""
    const fields = normalize([device.name, device.title, label, device.kind, device.via, symbol, type,
      radio && "Bluetooth BT", radio && (radio + type)].join(" "))
    return words.every(word => fields.includes(word))
  }
}
