const intro = document.getElementById("intro")
const video = intro.querySelector("video")
const qualities = [...intro.querySelectorAll("[data-quality]")]

function selectQuality(link) {
  if (video.src === link.href) return
  const resume = !video.paused && !video.ended
  const position = video.ended ? 0 : video.currentTime
  video.src = link.href
  if (position) video.currentTime = position
  if (resume) video.play().catch(() => { /* Native controls remain available. */ })
  for (const item of qualities) {
    if (item === link) item.setAttribute("aria-current", "true")
    else item.removeAttribute("aria-current")
  }
}

const url = new URL(location.href)
const requested = qualities.find(item => item.dataset.quality === url.searchParams.get("quality"))
if (requested) selectQuality(requested)
for (const link of qualities) {
  link.addEventListener("click", event => {
    if (event.ctrlKey || event.metaKey || event.shiftKey || event.altKey) return
    if (video.error && video.src === link.href) return
    event.preventDefault()
    selectQuality(link)
    const current = new URL(location.href)
    current.searchParams.set("quality", link.dataset.quality)
    history.replaceState(history.state, "", current)
  })
}
