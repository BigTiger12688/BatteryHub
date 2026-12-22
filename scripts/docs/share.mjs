import { preview } from "./seo.mjs"

// Editors without a reliable prefill URL get a local draft. No redirects or automatic posts.
const editors = [
  ["juejin", "掘金", "Juejin", "https://juejin.cn/editor/drafts/new?v=2"],
  ["csdn", "CSDN", "CSDN", "https://editor.csdn.net/md/"],
  ["cnblogs", "博客园", "Cnblogs", "https://i.cnblogs.com/posts/edit"],
  ["v2ex", "V2EX", "V2EX", "https://www.v2ex.com/new/share"],
  ["bbcode", "论坛 BBCode", "Forum BBCode"],
]

export function writeDrafts(write, lang, base, repo) {
  const zh = lang === "zh"
  const other = zh ? "en" : "zh"
  const image = base + preview(lang)
  const title = zh ? "用 BatteryHub 在 Windows 托盘查看无线键鼠和耳机的电量"
    : "Checking wireless mouse, keyboard and headset batteries in the Windows tray with BatteryHub"
  const intro = zh
    ? "蓝牙耳机和 2.4 GHz 鼠标可以在同一个托盘图标里看电量。BatteryHub 会显示当前电量最低的在线设备，把鼠标移上去就能看到完整列表。"
    : "BatteryHub puts Bluetooth and 2.4 GHz battery levels in one Windows tray icon. It shows the lowest reading among connected devices. Hover over it to see the full list."
  const profiles = zh
    ? "对于还没收录的设备，可以导入社区配置。如果设备能通过 USB HID 上报电量，也可以自定义读取规则，把左右耳和充电盒分开显示，再把配置分享给用同款设备的人。"
    : "For unlisted devices, you can import a community profile. If the hardware reports battery levels over USB HID, custom rules can track each earbud and the case separately. Profiles can be exported for other owners of the same model."
  for (const [key, cn, en, url] of editors) {
    const name = zh ? cn : en
    const links = key === "v2ex" ? repo : key === "bbcode"
      ? `[url=${repo}]BatteryHub · GitHub[/url]\n\n[img]${image}[/img]`
      : `[BatteryHub · GitHub](${repo})\n\n![BatteryHub](${image})`
    const body = [intro, profiles, links].join("\n\n")
    const heading = zh ? name + " 分享草稿" : name + " draft"
    const copy = zh ? "复制" : "Copy "
    const field = (id, label, tag) => `<div><label for="${id}">${label}</label><button type="button" data-copy="${id}" hidden>${copy}${label}</button></div>${tag}`
    write(`${lang}/share/${key}.html`, `<!doctype html>
<html lang="${zh ? "zh-Hans" : "en"}"><head><meta charset="utf-8">
<meta name="viewport" content="width=device-width,initial-scale=1"><meta name="robots" content="noindex">
<title>${heading} · BatteryHub</title><link rel="stylesheet" href="../../style.css">
<link rel="icon" href="../../icons/128x128.png"><script defer src="../../share.js"></script></head>
<body><header><div class="top"><a class="brand" href="../"><img src="../../icons/128x128.png" width="30" height="30" alt="">BatteryHub</a>
<a class="github" href="${repo}">GitHub ↗</a>
<a id="language" href="../../${other}/share/${key}.html" hreflang="${other}">${zh ? "English" : "简体中文"}</a></div></header>
<main class="draft"><h1>${heading}</h1>
<p>${zh ? "可以写下你用的设备、连接方式和实际体验。请按社区规则编辑，复制到发帖页后再发布。" : "Add your device, connection type and experience. Check the community rules, then copy your draft into the editor to post it yourself."}</p>
${field("title", zh ? "标题" : "title", `<input id="title" value="${title}">`)}
${field("body", zh ? "正文" : "body", `<textarea id="body" rows="12">${body}</textarea>`)}
<p role="status"></p>
${url ? `<a class="download-button" href="${url}" target="_blank" rel="noopener noreferrer">${zh ? "打开 " + name + " 编辑器" : "Open " + name + " editor"} ↗</a>` : ""}
</main></body></html>`)
  }
}
