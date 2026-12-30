const preference = "batteryhub.docs.language"
const page = document.currentScript.dataset.page
if (document.currentScript.dataset.home) {
  try {
    if (localStorage.getItem(preference) === "zh") location.replace("zh/" + location.search + location.hash)
  } catch {}
}
if (page) {
  // English is the default for every browser. Only an explicit switch is saved.
  let lang = "en"
  try { if (localStorage.getItem(preference) === "zh") lang = "zh" } catch {}
  location.replace(lang + "/" + (page === "index.html" ? "" : page) + location.search + location.hash)
} else {
  const link = document.querySelector("#language")
  const anchors = JSON.parse(link.dataset.anchors)
  const headings = [...document.querySelectorAll("main [data-index]")]
  const changeTarget = () => {
    const option = document.querySelector(".download-options section:target, .model-rules tr:target")
    if (option) {
      link.hash = option.id
      return
    }
    const active = headings.findLast(h => h.getBoundingClientRect().top <= 105)
    link.hash = active && active.dataset.index !== "0" ? anchors[active.dataset.index] : ""
  }
  link.addEventListener("click", () => {
    changeTarget()
    try { localStorage.setItem(preference, link.hreflang) } catch {}
  })
  link.addEventListener("focus", changeTarget)
  link.addEventListener("mouseenter", changeTarget)
  const menu = document.querySelector("header details")
  document.addEventListener("click", e => {
    if (!menu.contains(e.target)) menu.open = false
  })
  document.addEventListener("keydown", e => {
    if (e.key === "Escape" && menu.open) {
      menu.open = false
      menu.querySelector("summary").focus()
    }
  })
}
