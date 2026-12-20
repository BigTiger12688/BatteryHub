export async function copy(text: string) {
  try {
    await navigator.clipboard.writeText(text)
  } catch {
    const el = document.createElement("textarea")
    el.value = text
    el.style.position = "fixed"
    el.style.opacity = "0"
    document.body.append(el)
    try {
      el.select()
      if (!document.execCommand("copy")) throw Error("复制失败，请检查剪贴板权限。")
    } finally {
      el.remove()
    }
  }
}
