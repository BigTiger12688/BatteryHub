import cn from "../../docs/help.md?raw"
import en from "../../docs/help.en.md?raw"
import tw from "../../docs/help.zh-TW.md?raw"
import faqCn from "../../docs/faq.md?raw"
import faqEn from "../../docs/faq.en.md?raw"
import faqTw from "../../docs/faq.zh-TW.md?raw"

export const helpLabels: Record<string, string> = {
  在浏览器中打开: "Open in browser",
  搜索使用帮助: "Search help",
  "搜索帮助，例如接收器、AI、固件": "Search help for receiver, AI, firmware…",
  清空搜索: "Clear search",
  "GitHub 在线版": "Read on GitHub",
  帮助目录: "Help topics",
  自定义设备: "Custom devices",
  打开设置: "Open settings",
  没有找到相关内容: "No matching topics",
  "试试更短的关键词，或清空搜索查看所有章节。":
    "Try a shorter search or clear the search box to see all topics.",
  邮箱已复制: "Email address copied",
  "无法复制，请选中邮箱地址手动复制。":
    "Couldn’t copy the address. Select it and copy it manually.",
  "未能打开邮件应用，请复制邮箱地址。":
    "Couldn’t open your email app. Copy the email address instead.",
  "BigTiger 虎头标志": "BigTiger tiger logo",
  "BatteryHub 开发者": "Developer of BatteryHub",
  "打开作者网站 ibigtiger.com": "Visit the developer’s website at ibigtiger.com",
  发送邮件: "Send email",
  复制邮箱地址: "Copy email address",
  "为什么做 BatteryHub": "Why I built BatteryHub",
  "我桌上的键盘、鼠标、耳机和无线麦克风，各有各的方式看电量。打字时想知道键盘还能用多久，开麦前想确认两支麦克风都充好了，常常得打开好几个软件。":
    "My keyboard, mouse, headphones and wireless mics each have their own way of showing battery life. I often had to open several apps just to see how much longer I could type or check that both mics were charged before recording.",
  "我想把这件事变得简单一点。平时只留一个托盘图标，提醒我哪台设备快没电了。鼠标移过去，就能看到每台设备的电量。":
    "I wanted one icon in the system tray to tell me when a battery was running low. Now I can hover over it and see the charge on every device at a glance.",
  "我也希望，换了新设备，你能自己把它接进来。只要设备提供了可读的电量信息，就值得试试，尽量不用等我为每个型号单独发一个新版本。":
    "I also wanted you to be able to add new devices yourself. If a device makes its battery level available, you can try connecting it right away without waiting for me to release an update for that model.",
  "GitHub 主页": "GitHub profile",
  "BatteryHub 仓库": "BatteryHub repository",
  "给 BatteryHub 捐赠": "Donate to BatteryHub",
}

// Keep the guide's order, replacing short answers with their full FAQ entries.
function guide(markdown: string, faq: string) {
  const text = markdown.replace(/\r/g, "").replace(/^\[[^\]]+\]\(faq(?:\.[\w-]+)?\.md\)\s*$/m, "")
  const pages = text.split(/^## /m).slice(1)
  const [intro, ...short] = pages[pages.length - 1].split(/^### /m)
  const full = faq.replace(/\r/g, "").split(/^### /m).slice(1)
  const questions = new Map<string, string>()
  for (const entry of [...short, ...full]) {
    questions.set(entry.split("\n", 1)[0].trim(), "### " + entry.trim())
  }
  pages[pages.length - 1] = [intro, ...questions.values()].join("\n\n")
  return pages.map((page) => page.trim().split("\n").map((line) => line.trim()).filter(Boolean))
}

const simplified = guide(cn, faqCn)
const english = guide(en, faqEn)
const traditional = guide(tw, faqTw)
const marker = /^(### |(?:-|\d+\.) )/
// Let language packs override a heading or a whole paragraph independently.
// Preserve list numbering and headings in the source, outside translation keys.
for (const [i, page] of english.entries()) {
  const source = simplified[i]
  if (source?.length !== page.length) continue
  for (const [j, line] of page.entries()) {
    helpLabels[source[j].replace(marker, "")] ??= line.replace(marker, "")
  }
}

export function guidePages(locale: string, translate: (cn: string) => string) {
  if (locale === "zh-CN") return simplified
  if (locale === "zh-TW") return traditional
  if (locale === "en") return english
  return english.map((page, i) => {
    const source = simplified[i]
    if (source?.length !== page.length) return page
    return page.map((line, j) => {
      const key = source[j].replace(marker, "")
      const result = translate(key)
      if (!result || result === key) return line
      return (line.match(marker)?.[0] ?? "") + result
    })
  })
}
