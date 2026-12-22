import { preview } from "./seo.mjs"
import qrcode from "qrcode-generator"

// Editors without a reliable prefill URL get a local draft. No redirects or automatic posts.
const editors = [
  ["juejin", "掘金", "Juejin", "https://juejin.cn/editor/drafts/new?v=2"],
  ["csdn", "CSDN", "CSDN", "https://editor.csdn.net/md/"],
  ["cnblogs", "博客园", "Cnblogs", "https://i.cnblogs.com/posts/edit"],
  ["v2ex", "V2EX", "V2EX", "https://www.v2ex.com/new/share", "plain"],
  ["bbcode", "论坛 BBCode", "Forum BBCode", null, "bbcode"],
  ["wechat", "微信", "WeChat", null, "qr"],
  ["discord", "Discord", "Discord", "https://discord.com/channels/@me", "chat"],
  ["slack", "Slack", "Slack", "https://app.slack.com/client", "chat"],
  ["zhihu", "知乎", "Zhihu", "https://zhuanlan.zhihu.com/write", "plain"],
  ["medium", "Medium", "Medium", "https://medium.com/new-story", "plain"],
  ["tieba", "百度贴吧", "Baidu Tieba", "https://tieba.baidu.com/", "plain"],
  ["rednote", "小红书", "Rednote", "https://creator.xiaohongshu.com/publish/publish?target=image", "photo"],
  ["douyin", "抖音", "Douyin", "https://creator.douyin.com/creator-micro/content/upload", "photo"],
  ["bilibili", "哔哩哔哩", "Bilibili", "https://t.bilibili.com/", "photo"],
  ["instagram", "Instagram", "Instagram", "https://www.instagram.com/", "photo"],
  ["coolapk", "酷安", "Coolapk", null, "photo"],
]

export function writeDrafts(write, lang, base, repo) {
  const zh = lang === "zh"
  const other = zh ? "en" : "zh"
  const image = base + preview(lang)
  const page = base + lang + "/?share=tray"
  const code = qrcode(0, "M")
  code.addData(page)
  code.make()
  const qr = `<img class="share-qr" alt="${zh ? "BatteryHub 分享二维码" : "BatteryHub QR code"}" src="${code.createDataURL(6)}">`
  const shortTitle = zh ? "一个图标看全无线外设电量" : "One tray icon for your wireless gear"
  const caption = zh ? "键盘、鼠标、耳机，哪个该充电了？在 Windows 托盘里看一眼 BatteryHub 就知道。支持蓝牙和 2.4 GHz 外设，还能自己添加设备。"
    : "Which needs charging first, your keyboard, mouse or headset? BatteryHub shows Bluetooth and 2.4 GHz battery levels in one Windows tray icon. You can add custom devices too."
  const guides = {
    qr: zh ? "用微信扫一扫打开 BatteryHub，点右上角菜单发送给朋友或分享到朋友圈。也可以复制下方文字。" : "Scan with WeChat, then use the top-right menu to share with friends or Moments. You can also copy the message below.",
    chat: zh ? "复制下方消息，打开会话或频道后粘贴。" : "Copy the message and paste it into a conversation or channel.",
    photo: zh ? "保存配图，复制文案，在应用中创建图文并补充你的使用体验。" : "Save the image, copy the caption and add your own experience in the app.",
  }
  const title = zh ? "用 BatteryHub 在 Windows 托盘查看无线键鼠和耳机的电量"
    : "Checking wireless mouse, keyboard and headset batteries in the Windows tray with BatteryHub"
  const intro = zh
    ? "蓝牙耳机和 2.4 GHz 鼠标可以在同一个托盘图标里看电量。BatteryHub 会显示当前电量最低的在线设备，把鼠标移上去就能看到完整列表。"
    : "BatteryHub puts Bluetooth and 2.4 GHz battery levels in one Windows tray icon. It shows the lowest reading among connected devices. Hover over it to see the full list."
  const profiles = zh
    ? "对于还没收录的设备，可以导入社区配置。如果设备能通过 USB HID 上报电量，也可以自定义读取规则，把左右耳和充电盒分开显示，再把配置分享给用同款设备的人。"
    : "For unlisted devices, you can import a community profile. If the hardware reports battery levels over USB HID, custom rules can track each earbud and the case separately. Profiles can be exported for other owners of the same model."
  for (const [key, cn, en, url, format = "markdown"] of editors) {
    const name = zh ? cn : en
    const links = format === "plain" ? repo : format === "bbcode"
      ? `[url=${repo}]BatteryHub · GitHub[/url]\n\n[img]${image}[/img]`
      : `[BatteryHub · GitHub](${repo})\n\n![BatteryHub](${image})`
    const chat = format === "qr" || format === "chat"
    const photo = format === "photo"
    const body = chat ? caption + "\n" + page : photo ? caption + "\n\nGitHub · BigTiger12688/BatteryHub" : [intro, profiles, links].join("\n\n")
    const heading = format === "qr" ? (zh ? "分享到微信" : "Share on WeChat") : (zh ? name + " 分享草稿" : name + " draft")
    const guide = guides[format] ?? (zh ? "可以写下你用的设备、连接方式和实际体验。请按社区规则编辑，复制到发帖页后再发布。" : "Add your device, connection type and experience. Check the community rules, then copy your draft into the editor to post it yourself.")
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
<p>${guide}</p>
${format === "qr" ? qr : ""}
${photo ? `<a class="share-art" href="${image}" download><img src="${image}" alt="BatteryHub">${zh ? "保存配图" : "Save image"} ↓</a>` : ""}
${chat || ["instagram","bilibili","coolapk"].includes(key) ? "" : field("title", zh ? "标题" : "title", `<input id="title" value="${photo ? shortTitle : title}">`)}
${field("body", zh ? "正文" : "body", `<textarea id="body" rows="${photo || chat ? 5 : 12}">${body}</textarea>`)}
<p role="status"></p>
${url ? `<a class="download-button" href="${url}" target="_blank" rel="noopener noreferrer">${zh ? "打开 " : "Open "}${name} ↗</a>` : ""}
</main></body></html>`)
  }
}
