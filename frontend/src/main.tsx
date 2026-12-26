import { createRoot } from "react-dom/client"

document.addEventListener("contextmenu", (event) => event.preventDefault(), true)
const root = createRoot(document.getElementById("root")!)

// Battery notifications need only
// the card, without the application theme, page modules or snapshot listeners.
async function start() {
  if (location.hash === "#battery-overlay") {
    const { BatteryOverlay } = await import("./BatteryOverlay")
    root.render(<BatteryOverlay />)
  } else if (location.hash === "#battery-alert") {
    document.body.classList.add("popup")
    const { AlertWindow } = await import("./BatteryAlert")
    root.render(<AlertWindow />)
  } else if (location.hash === "#hover") {
    document.body.classList.add("popup")
    const { TrayPreview } = await import("./TrayPreview")
    root.render(<TrayPreview />)
  } else {
    const { Shell } = await import("./Shell")
    root.render(<Shell />)
  }
}
void start().catch(() => root.render(<button onClick={() => location.reload()}>↻ BatteryHub</button>))
