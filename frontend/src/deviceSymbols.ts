// Keep accepted layer values in sync with native DeviceIcon variants.
const symbols = [
  "mouse", "keyboard", "gamepad", "headset", "microphone", "speaker", "phone", "laptop", "tablet", "battery",
] as const
export type DeviceSymbol = typeof symbols[number]

export function deviceSymbol(key: unknown): DeviceSymbol | undefined {
  switch (key) {
    case "headphones":
    case "earbuds": return "headset"
    case "controller": return "gamepad"
    case "mic": return "microphone"
    case "smartphone": return "phone"
    default: return symbols.find(value => key === value)
  }
}
