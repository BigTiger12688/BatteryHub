import { createRoot } from "react-dom/client"

document.addEventListener("contextmenu", (event) => event.preventDefault(), true)
const root = createRoot(document.getElementById("root")!)

// Each notification carries its own palette, without page modules or snapshot listeners.
async function start() {
  if (location.hash === "#island") {
    document.body.classList.add("popup", "island-host")
    const { IslandHost } = await import("./IslandHost")
    root.render(<IslandHost />)
  } else if (location.hash === "#battery-alert") {
    document.body.classList.add("popup")
    const { AlertWindow } = await import("./BatteryAlert")
    root.render(<AlertWindow />)
  } else if (location.hash === "#hover" || location.hash === "#quick") {
    document.body.classList.add("popup")
    if (location.hash === "#hover") document.body.classList.add("hover-window")
    const { TrayPreview } = await import("./TrayPreview")
    root.render(<TrayPreview quick={location.hash === "#quick"} />)
  } else {
    // Stash the desktop background before the shell's lazy CSS is loaded.
    // The first layout commit will release it with a mask already in place.
    document.body.dataset.nativePending = ""
    const { Shell } = await import("./Shell")
    root.render(<Shell />)
  }
}
void start().catch(() => {
  delete document.body.dataset.nativePending
  root.render(<button onClick={() => location.reload()}>↻ BatteryHub</button>)
})
