const zh = document.documentElement.lang.startsWith("zh")
const status = document.querySelector('[role="status"]')
for (const button of document.querySelectorAll("[data-copy]")) {
  button.hidden = false
  button.addEventListener("click", async () => {
    const field = document.getElementById(button.dataset.copy)
    try {
      await navigator.clipboard.writeText(field.value)
      status.textContent = zh ? field.labels[0].textContent + "已复制" : "Copied " + field.labels[0].textContent
    } catch {
      field.focus()
      field.select()
      status.textContent = zh ? "内容已选中，请手动复制。" : "Text selected. Use your browser’s Copy command."
    }
  })
}
document.addEventListener("input", () => { status.textContent = "" })
const nativeShare = document.querySelector(".native-share")
if (nativeShare && navigator.share) {
  nativeShare.hidden = false
  nativeShare.addEventListener("click", async () => {
    const text = document.getElementById("body").value
    if (!text.trim()) return
    try {
      await navigator.share({ text })
    } catch (error) {
      if (error.name !== "AbortError") status.textContent = zh ? "系统分享不可用，请复制正文。" : "Sharing unavailable. Copy the message instead."
    }
  })
}
