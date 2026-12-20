// Only a deliberate switch overrides the browser preference on future visits.
const preference = "batteryhub.docs.language"
const page = document.currentScript.dataset.page
if (page) {
  let lang
  try { lang = localStorage.getItem(preference) } catch {}
  if (lang !== "zh" && lang !== "en") {
    const browser = navigator.languages?.[0] || navigator.language || ""
    lang = /^zh(?:-|_|$)/i.test(browser) ? "zh" : "en"
  }
  location.replace(lang + "/" + (page === "index.html" ? "" : page) + location.search + location.hash)
} else {
  const link = document.querySelector("#language")
  const anchors = JSON.parse(link.dataset.anchors)
  const headings = [...document.querySelectorAll("main [data-index]")]
  const changeTarget = () => {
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
