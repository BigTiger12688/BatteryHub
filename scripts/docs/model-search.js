const form = document.getElementById("lookup")
const query = document.getElementById("query")
const status = form.querySelector('[role="status"]')
const zh = document.documentElement.lang.startsWith("zh")
const normalize = s => s.normalize("NFKC").toLowerCase().replace(/vid_([\da-f]{4})&pid_([\da-f]{4})/g, "$1$2").replace(/plus/g, "+").replace(/[\s:.·_/-]/g, "")
const groups = Array.from(document.querySelectorAll("#models details"), group => ({
  group,
  entries: Array.from(group.querySelectorAll("li"), item => ({
    item, text: item.dataset.keys.split("|").map(normalize).join("|"), link: item.querySelector("a"),
  })),
}))
function filter() {
  const terms = query.value.trim().split(/\s+/).map(normalize).filter(Boolean)
  const hardware = normalize(query.value)
  let count = 0
  for (const {group, entries} of groups) {
    let hits = 0
    for (const {item, text, link} of entries) {
      const match = terms.every(word => text.includes(word))
      item.hidden = !match
      if (match) {
        hits++
        link.hash = /^[a-f0-9]{8}$/.test(hardware) && text.split("|").includes(hardware) ? "id-" + hardware : ""
      }
    }
    group.hidden = !hits
    group.open = !!terms.length && !!hits
    count += hits
  }
  status.textContent = !terms.length ? "" : zh ? count + " 个相关页面" : count + " matching pages"
}
query.addEventListener("input", filter)
form.hidden = false
filter()
