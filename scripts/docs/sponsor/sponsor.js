"use strict"

const presets = [5, 10, 20, 50]
const state = { choice: 1, custom: "" }
const $ = selector => document.querySelector(selector)
const form = $("#support")
const dialog = $("dialog")
const custom = $("#custom")
const translations = [...document.querySelectorAll("[data-en]")].map(node => [node, node.textContent])
const query = new URLSearchParams(location.search)
const systemTheme = matchMedia("(prefers-color-scheme: dark)")
const wallet = () => form.querySelector("[name=method]:checked")
const walletLabel = radio => radio.nextElementSibling.querySelector("span").textContent
const qr = $("#code")
// Frame the symbols inside the two supplied posters. The download uses the untouched file.
const posters = {
  wechat: { width: 943, height: 943, x: 276, y: 148, size: 391 },
  alipay: { width: 1080, height: 1621, x: 168, y: 564, size: 744 },
}
function fitCode(method) {
  const poster = posters[method]
  if (poster.width !== qr.naturalWidth || poster.height !== qr.naturalHeight) return
  const percent = px => 100 * px / poster.size + "%"
  qr.style.width = percent(poster.width)
  qr.style.left = percent(-poster.x)
  qr.style.top = percent(-poster.y)
  qr.parentElement.classList.add("poster")
}
// Only save display preferences. Never persist amounts or payment details.
function preference(key, value) {
  try {
    if (value !== undefined) localStorage.setItem("batteryhub.sponsor." + key, value)
    return localStorage.getItem("batteryhub.sponsor." + key)
  } catch { return null }
}
function simplifiedChinese(tag) {
  try {
    const locale = new Intl.Locale(tag.replaceAll("_", "-")).maximize()
    return locale.language === "zh" && locale.script === "Hans"
  } catch { return false }
}
// An explicit app or README language takes precedence over the browser default.
const preferredLang = window.__BATTERYHUB_SPONSOR_LANG__ || query.get("lang") || preference("lang") || navigator.language
let en = !simplifiedChinese(preferredLang)
let dark = preference("theme") ? preference("theme") === "dark" : systemTheme.matches
const copy = (zh, english) => en ? english : zh

function updateTheme() {
  document.documentElement.dataset.theme = dark ? "dark" : "light"
  const label = dark ? copy("切换浅色模式", "Use light mode") : copy("切换深色模式", "Use dark mode")
  $("#theme").setAttribute("aria-label", label)
  $("#theme").title = label
}

function updateLanguage() {
  document.documentElement.lang = copy("zh-CN", "en")
  document.title = copy("给 BatteryHub 充个电", "Power up BatteryHub")
  for (const [node, zh] of translations) node.textContent = copy(zh, node.dataset.en)
  $("#language span").lang = copy("en", "zh-CN")
  $(".brand").href = "https://bigtiger12688.github.io/BatteryHub/" + copy("zh/", "en/")
  $(".close").setAttribute("aria-label", copy("关闭", "Close"))
  custom.placeholder = copy("自定义金额", "Custom amount")
  custom.setAttribute("aria-label", custom.placeholder + " CNY")
  document.querySelectorAll(".presets b").forEach((node, index) => {
    node.textContent = formatCny(presets[index])
  })
  form.elements.region.value = copy("cn", "intl")
  showRegion()
  updateTheme()
  updateAction()
}

function showRegion() {
  const international = form.elements.region.value === "intl"
  $("#domestic").hidden = $("#domestic").disabled = international
  $("#kofi").hidden = !international
}

function showPresets() {
  const options = $(".presets")
  presets.forEach((_, index) => {
    const label = $("#preset").content.firstElementChild.cloneNode(true)
    const radio = label.querySelector("input")
    radio.value = index
    radio.checked = state.choice === index
    label.querySelector(".battery i").style.width = [20, 50, 80, 100][index] + "%"
    options.append(label)
  })
}

// Keep the clipboard value independent of the localized unit. The ¥ sign alone
// is ambiguous between CNY and JPY for browsers translating individual amounts.
function formatCny(value) {
  return value ? copy(value + " 元", "CNY " + value) : ""
}

function amountValue() {
  if (state.choice !== null) return String(presets[state.choice])
  const raw = state.custom.trim().normalize("NFKC")
  if (!/^(?:\d{1,5}(?:\.\d{0,2})?|\.\d{1,2})$/.test(raw) || Number(raw) <= 0) return ""
  return Number(raw).toFixed(2)
}

function updateAction(submitted = false) {
  const amount = amountValue()
  const invalid = !amount && (submitted || !!state.custom)
  custom.setAttribute("aria-invalid", String(invalid))
  $("#amount-error").textContent = invalid
    ? copy("请输入 0.01 到 99999.99 之间的金额，最多两位小数。", "Enter 0.01 to 99999.99, with up to two decimal places.")
    : ""
  const show = wallet().value === "wechat" ? copy("查看赞赏码", "Show tip code") : copy("查看收款码", "Show QR code")
  $("#action-label").textContent = show
  $("#action-amount").textContent = formatCny(amount)
  $("#notice").textContent = copy("赞赏完全自愿，实际金额在扫码后确认", "Choose the final amount in your payment app.")
}

$("#theme").addEventListener("click", () => {
  dark = !dark
  preference("theme", dark ? "dark" : "light")
  updateTheme()
})
systemTheme.addEventListener("change", event => {
  if (!preference("theme")) {
    dark = event.matches
    updateTheme()
  }
})
$("#language").addEventListener("click", () => {
  en = !en
  updateLanguage()
  if (window.__BATTERYHUB_SPONSOR_LANG__) return
  const lang = document.documentElement.lang
  preference("lang", lang)
  // A README link can carry an explicit language. Keep it in sync on reload,
  // including when browser storage is blocked, without adding a history entry.
  if (location.protocol === "https:" || location.protocol === "http:") {
    const url = new URL(location.href)
    url.searchParams.set("lang", lang)
    history.replaceState(history.state, "", url)
  }
})
if (window.__BATTERYHUB_SPONSOR_LANG__) {
  window.addEventListener("batteryhub-language", () => {
    const next = !simplifiedChinese(window.__BATTERYHUB_SPONSOR_LANG__)
    if (next === en) return
    if (dialog.open) dialog.close()
    en = next
    updateLanguage()
  })
}
form.addEventListener("change", event => {
  const { name, value } = event.target
  if (name === "region") {
    showRegion()
  } else if (name === "method") {
    updateAction()
  } else if (name === "amount") {
    state.choice = Number(value)
    state.custom = custom.value = ""
    updateAction()
  }
})
custom.addEventListener("input", () => {
  state.choice = null
  state.custom = custom.value
  for (const radio of form.elements.amount) radio.checked = false
  updateAction()
})

function clearCode() {
  qr.onload = qr.onerror = null
  qr.removeAttribute("src")
  qr.removeAttribute("style")
  qr.parentElement.classList.remove("poster")
  $("#save-code").removeAttribute("href")
  $(".code-box").hidden = $(".qr-tools").hidden = $("#mobile-tip").hidden = true
  $("#alternate").hidden = true
}

function showCode() {
  clearCode()
  const method = wallet()
  const wechat = method.value === "wechat"
  const title = wechat ? copy("微信赞赏码", "WeChat tip code") : copy("支付宝收款码", "Alipay QR code")
  const link = method.dataset.qr
  const instructions = $("#instructions")
  $("#details-title use").setAttribute("href", "#" + method.value)
  $("#details-title span").textContent = title
  $("#total").textContent = formatCny(amountValue())
  $("#copy-amount span").textContent = copy("复制金额", "Copy amount")
  instructions.textContent = copy("正在加载收款码…", "Loading QR code…")
  qr.alt = title
  qr.onerror = () => {
    instructions.textContent = copy("收款码加载失败，请稍后再试。", "The QR code couldn’t load. Please try again later.")
    const other = form.querySelector("[name=method]:not(:checked)")
    if (!other.dataset.qr) return
    $("#alternate").hidden = false
    $("#alternate").textContent = copy("改用", "Use ") + walletLabel(other)
  }
  qr.onload = () => {
    fitCode(method.value)
    $(".code-box").hidden = $(".qr-tools").hidden = $("#mobile-tip").hidden = false
    const ext = wechat ? "png" : "jpg"
    $("#save-code").download = "BatteryHub-" + method.value + "." + ext
    $("#save-code").href = link
    instructions.textContent = wechat
      ? copy("用微信扫一扫，核对收款人后选择赞赏金额。", "Scan with WeChat, check the recipient and choose your tip in CNY.")
      : copy("用支付宝扫一扫，核对收款人后输入金额。", "Scan with Alipay, check the recipient and enter the amount in CNY.")
  }
  qr.src = link
}

$("#alternate").addEventListener("click", () => {
  form.querySelector("[name=method]:not(:checked)").checked = true
  updateAction()
  showCode()
  $(".close").focus()
})
$("#copy-amount").addEventListener("click", async () => {
  const value = amountValue()
  try {
    await navigator.clipboard.writeText(value)
    $("#copy-amount span").textContent = copy("已复制", "Copied")
  } catch {
    $("#copy-amount span").textContent = copy("手动复制", "Select amount")
    const selection = window.getSelection()
    const range = document.createRange()
    const text = $("#total").firstChild
    const start = text.data.indexOf(value)
    range.setStart(text, start)
    range.setEnd(text, start + value.length)
    selection.removeAllRanges()
    selection.addRange(range)
  }
})
form.addEventListener("submit", event => {
  event.preventDefault()
  if ($("#domestic").disabled) return
  if (!amountValue()) {
    updateAction(true)
    custom.focus()
    return
  }
  showCode()
  dialog.showModal()
})
dialog.addEventListener("close", () => {
  if (!dialog.open) clearCode()
})
dialog.addEventListener("click", event => {
  if (event.target !== dialog) return
  const bounds = dialog.getBoundingClientRect()
  if (event.clientX < bounds.left || event.clientX > bounds.right ||
      event.clientY < bounds.top || event.clientY > bounds.bottom) dialog.close()
})

showPresets()
updateLanguage()
