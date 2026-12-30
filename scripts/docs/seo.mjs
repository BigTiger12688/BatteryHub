// Keep page titles specific enough to stand on their own outside the sidebar.
export const tutorials = {
  "wireless-mouse-battery": {
    zh: ["Windows 怎么查看 2.4 GHz 无线鼠标电量", "用 USB 接收器连接无线鼠标，按型号或 VID:PID 查找设备规则，区分接收器在线、鼠标休眠和上次电量，排查连接后没有百分比的情况。"],
    en: ["How to check a 2.4 GHz wireless mouse battery on Windows", "Find your USB receiver by model or VID:PID, wake the mouse and tell a live battery reading from a cached value or an idle receiver."],
  },
  "bluetooth-keyboard": {
    zh: ["蓝牙键盘已连接，为什么 Windows 看不到电量？", "检查键盘的蓝牙通道、Windows 连接状态和最近上报时间。重配对后出现同名设备时，先分清新旧记录，再处理重复卡片。"],
    en: ["Bluetooth keyboard connected but no battery level in Windows", "Check the active Bluetooth slot and latest report. Identify duplicate keyboard entries after pairing again without losing the wrong device’s history."],
  },
  "airpods-battery": {
    zh: ["Windows 怎么看 AirPods 左耳、右耳和充电盒电量", "了解为什么 AirPods 在电脑上只显示整十的电量、开盖后怎样读取充电盒，以及在哪里查看 BLE 广播和 AAP 通知的来源。"],
    en: ["Check left, right and case battery levels for AirPods on Windows", "See which AirPods components reported a value, why the case can disappear and when Windows can show finer readings through an AAP bridge."],
  },
  "game-overlay": {
    zh: ["全屏游戏怎么看电量？用 Xbox Game Bar 固定电量浮窗和低电指示条", "普通浮窗被独占全屏游戏遮挡时，分别固定 BatteryHub 和 BatteryHub Strip，开启鼠标穿透，或只保留手柄和耳机的低电提醒。"],
    en: ["Show battery levels in fullscreen games with Xbox Game Bar", "Pin BatteryHub and BatteryHub Strip independently, enable click-through and set up low-battery warnings for selected devices in exclusive fullscreen."],
  },
  "taskbar-battery": {
    zh: ["在 Windows 任务栏和副屏显示鼠标、键盘电量", "把不同设备分别放到系统托盘、主屏和副屏任务栏，选择合并图标的电量来源，解决图标被折叠或变成悬浮图标的问题。"],
    en: ["Show mouse and keyboard batteries on the Windows taskbar", "Put devices on different monitors, pick the battery behind a shared tray icon and fix a taskbar icon that floats or disappears."],
  },
  "battery-alerts": {
    zh: ["为不同设备设置低电量提醒和充电目标", "给鼠标提前提醒、让键盘跟随全局阈值、将次要设备静音。试发通知并检查游戏中适用的提醒方式。"],
    en: ["Set per-device low-battery alerts and charging targets", "Get an earlier warning for your mouse, mute a spare device, test notifications and distinguish a charge target from a hardware charging limit."],
  },
  "battery-readings": {
    zh: ["电量与官方软件不同，怎么查原始读数和校准结果？", "对齐采样时间，排查未充电却涨电、旧读数和电压校准偏差，了解续航预测显示样本不足时该看哪些证据。"],
    en: ["Why battery readings differ from the manufacturer’s app", "Compare raw readings, voltage estimates and displayed values. Check a rise without charging and find out why a runtime estimate may be unavailable."],
  },
  "import-profiles": {
    zh: ["如何导入、替换和还原 BatteryHub 设备库 JSON 配置", "导入社区分享的设备规则前，核对硬件编号、接口和查询差异。遇到同编号冲突时保留回退路径，并用新读数检查效果。"],
    en: ["Import and restore a BatteryHub device profile from JSON", "Check the receiver ID, interface and commands in a community profile, handle an existing rule with the same ID and switch back if readings look wrong."],
  },
}

const summaries = {
  ...tutorials,
  guides: {
    zh: ["Windows 外设电量分步教程", "从无线鼠标、蓝牙键盘和 AirPods 开始，按场景查找任务栏显示、全屏游戏提醒、电量分析和设备库配置的操作步骤。"],
    en: ["Windows peripheral battery tutorials", "Step-by-step help for wireless mice, Bluetooth keyboards and AirPods. Set up taskbar icons, in-game overlays and alerts or troubleshoot device profiles."],
  },
  privacy: {
    en: ["Privacy policy", "Learn what BatteryHub stores on your PC, what optional features share with other services and how to control or delete your data."],
    zh: ["隐私政策", "了解 BatteryHub 在本机保存哪些信息、哪些功能会向第三方发送数据，以及如何查看、控制和删除数据。"],
  },
  sitemap: {
    en: ["Sitemap", "Browse BatteryHub downloads, device support, setup guides and developer documentation."],
    zh: ["站点地图", "浏览 BatteryHub 下载、设备支持、使用指南及开发文档。"],
  },
  download: {
    en: ["Download for Windows x64", "Choose the BatteryHub installer or portable ZIP for Windows x64. Both downloads come from the latest stable release on GitHub."],
    zh: ["下载 Windows x64 版", "选择 BatteryHub 安装包或免安装 ZIP 压缩包，两个文件都来自 GitHub 最新正式版。"],
  },
  index: {
    en: ["BatteryHub – Bluetooth and 2.4 GHz battery monitor for Windows", "Check wireless battery levels in the Windows tray. Explore 500+ models and variants, import community profiles or create and share your own USB device profiles."],
    zh: ["BatteryHub – Windows 蓝牙与 2.4G 无线外设电量监控", "在 Windows 托盘查看蓝牙和 2.4 GHz 外设电量，内置 500 多个型号与版本。型号没收录？导入社区配置，或为能上报电量的 USB 设备自定义读取规则，实测后分享给同款用户。"],
  },
  devices: {
    en: ["Supported wireless devices and receivers", "Look up a keyboard, mouse, headset, controller or wireless microphone by brand and model. Check Bluetooth and receiver requirements before connecting."],
    zh: ["无线外设兼容性查询与型号索引", "按品牌和型号查找键盘、鼠标、耳机、手柄和无线麦克风，核对蓝牙和接收器模式下的电量读取条件，以及不同固件和硬件版本的差异。"],
  },
  help: {
    en: ["Set up battery monitoring and alerts on Windows", "Connect your first wireless device, read the tray icon, set three low battery thresholds and check charging history. Learn how to add an unrecognized receiver."],
    zh: ["如何在 Windows 查看无线设备电量并设置低电提醒", "从连接第一台外设开始，学会查看托盘电量、设置三档提醒、查看充电历史。遇到无法识别的接收器时，按步骤尝试自定义设备。"],
  },
  "custom-devices": {
    en: ["Add a custom USB HID device or 2.4 GHz receiver", "Import a profile or let your AI client analyze device traffic and verify a profile with a real reading."],
    zh: ["添加自定义 USB HID 设备与 2.4G 接收器", "导入社区配置，或授权本机 AI 客户端分析厂商通信、生成配置并实机验证。"],
  },
  faq: {
    en: ["Missing battery readings and other common questions", "Find out why battery levels may be missing, outdated or different over Bluetooth and 2.4 GHz. Troubleshoot duplicate devices, sleep status and alerts."],
    zh: ["无线外设不显示电量怎么办？常见问题与排查", "蓝牙有电量，换成 2.4G 接收器就没有？查看连接模式、设备重复、休眠状态、读数不刷新和低电提醒的排查方法。"],
  },
  ai: {
    en: ["Set up a device with your AI client", "Authorize a local AI client to observe vendor queries, analyze replies and verify a battery profile."],
    zh: ["用本机 AI 客户端添加设备", "授权本机 AI 客户端自动监听厂商通信、分析回包、生成并验证电量配置。"],
  },
  skill: {
    en: ["Connect an AI client to BatteryHub with MCP or the CLI", "Use a local AI client to inspect the selected device, check evidence for a battery reading and submit a profile for review in BatteryHub."],
    zh: ["通过 MCP 或命令行连接自己的 AI 客户端", "让本地 AI 客户端通过 BatteryHub 检查所选设备、核对电量读数并提交候选规则，了解可用工具和操作权限。"],
  },
  "lark-a2": {
    en: ["Hollyland LARK A2 microphone battery levels on Windows", "Check the USB receiver requirements and see how BatteryHub reads separate battery levels, charging and connection status for the TX1 and TX2 transmitters."],
    zh: ["如何查看猛玛 Hollyland LARK A2 双麦电量", "确认 LARK A2 USB 接收器版本，了解 BatteryHub 如何分别读取 TX1、TX2 发射器的电量、连接与充电状态。"],
  },
  update: {
    en: ["App updates, device library and signatures", "Check for BatteryHub updates on GitHub, verify downloads and learn when new device library rules take effect without reinstalling the app."],
    zh: ["应用更新、设备库更新与签名验证", "了解如何从 GitHub 获取新版 BatteryHub、验证下载文件，以及如何单独更新设备库让新规则生效。"],
  },
  development: {
    en: ["Windows builds, CLI commands and diagnostics", "Build BatteryHub for Windows, try the command line with sample data and collect diagnostic information for a device that fails to report its battery."],
    zh: ["Windows 构建、命令行与设备诊断", "在 Windows 上构建 BatteryHub，用示例数据测试命令行输出，为无法读取电量的设备收集诊断信息。"],
  },
  drivers: {
    en: ["USB HID battery drivers and connection requirements", "Check how BatteryHub matches wireless peripherals to HID drivers and which receivers, connection modes and firmware versions each driver expects."],
    zh: ["USB HID 电量驱动与连接要求", "按驱动检查无线外设的匹配方式、接收器、连接模式和固件要求，排查同型号设备电量读取差异。"],
  },
  languages: {
    en: ["26 interface languages and local language packs", "Find your language in BatteryHub, see how offline help and AI prompts choose a language, and learn how to install a local translation."],
    zh: ["26 种界面语言与本地语言包", "查看 BatteryHub 支持的 26 种界面语言、离线帮助和 AI 提示词的语言规则，了解如何使用本地翻译。"],
  },
}

const escape = value => value.replaceAll("&", "&amp;").replaceAll('"', "&quot;").replaceAll("<", "&lt;").replaceAll(">", "&gt;")
export const preview = lang => lang === "zh" ? "docs/social.zh.png" : "docs/social.png"
export const route = (lang, id) => (lang ? lang + "/" : "") + (id === "index" ? "" : id + ".html")

export function canonical(lang, id) {
  return id === "index" && lang === "en" ? "" : route(lang, id)
}

function alternates(base, id) {
  const generated = /^(models$|model-|hardware-)/.test(id)
  return ["en", "zh", ""].map(lang => ({ lang: lang || "x-default", url: base + canonical(lang || (generated ? "en" : ""), id) }))
}

export function entrySummary(id) {
  const [heading, description] = summaries[id].en
  return `<h1>${escape(heading)}</h1><p>${escape(description)}</p>`
}

export function breadcrumbs(base, lang, id, summary) {
  if (!summary && !Object.hasOwn(tutorials, id) && id !== "guides") return []
  const zh = lang === "zh"
  const items = [["index", zh ? "首页" : "Home"], summary ? ["models", zh ? "型号教程" : "Model guides"] : ["guides", zh ? "分步教程" : "Tutorials"]]
  if (id !== items[1][0]) items.push([id, summary?.[0] ?? summaries[id][lang][0]])
  return items.map(([key, name], i) => ({
    "@type": "ListItem", position: i + 1, name, item: base + canonical(lang, key),
  }))
}

export function trail(base, lang, id, summary) {
  const items = breadcrumbs(base, lang, id, summary)
  if (!items.length) return ""
  return '<div class="trail" role="navigation" aria-label="' + (lang === "zh" ? "当前位置" : "Breadcrumb") + '">' +
    items.map(({name, item}, i) => i === items.length - 1 ? '<span aria-current="page">' + escape(name) + '</span>' :
      '<a href="' + item + '">' + escape(name) + '</a>').join(' <span aria-hidden="true">›</span> ') + '</div>'
}

export function metadata(base, repo, id, lang, selector = false, summary) {
  const [heading, description] = summary ?? summaries[id][lang]
  const home = id === "index"
  const zh = lang === "zh"
  const title = home ? heading : heading + " · BatteryHub"
  const url = base + canonical(lang, id)
  const image = base + preview(lang)
  const alt = zh ? "BatteryHub 托盘列表显示键盘、鼠标、左右耳和充电盒电量" : "BatteryHub tray showing battery levels for a keyboard, mouse, earbuds and charging case"
  const tags = {
    "og:site_name": "BatteryHub", "og:type": home ? "website" : "article",
    "og:title": title, "og:description": description, "og:url": url,
    "og:locale": zh ? "zh_CN" : "en_US", "og:locale:alternate": zh ? "en_US" : "zh_CN",
    "og:image": image, "og:image:type": "image/png", "og:image:width": "2560", "og:image:height": "1280", "og:image:alt": alt,
    "twitter:card": "summary_large_image", "twitter:title": title, "twitter:description": description,
    "twitter:image": image, "twitter:image:alt": alt,
  }
  const items = selector ? [] : breadcrumbs(base, lang, id, summary)
  const data = {
    "@context": "https://schema.org",
    "@type": home ? "SoftwareApplication" : ["guides","models"].includes(id) ? "CollectionPage" : "TechArticle",
    url, description, image,
    author: { "@type": "Person", name: "BigTiger", url: "https://ibigtiger.com/" },
    ...(home ? {
      name: "BatteryHub", alternateName: "BigTiger12688/BatteryHub", operatingSystem: "Windows", applicationCategory: "UtilitiesApplication",
      downloadUrl: repo + "/releases/latest", sameAs: repo, isAccessibleForFree: true,
      offers: { "@type": "Offer", price: "0", priceCurrency: "USD" },
      license: repo + "/blob/main/LICENSE",
    } : { headline: heading, mainEntityOfPage: url, inLanguage: zh ? "zh-Hans" : "en" }),
  }
  return [
    ...(items.length ? [`<script type="application/ld+json">${JSON.stringify({ "@context": "https://schema.org", "@type": "BreadcrumbList", itemListElement: items }).replaceAll("<","\\u003c")}</script>`] : []),
    `<title>${escape(title)}</title>`,
    `<meta name="description" content="${escape(description)}">`,
    `<link rel="canonical" href="${url}">`,
    ...alternates(base, id).map(item => `<link rel="alternate" hreflang="${item.lang}" href="${item.url}">`),
    `<link rel="sitemap" type="application/xml" href="${base}sitemap.xml">`,
    ...Object.entries(tags).map(([key, value]) =>
      `<meta ${key.startsWith("og:") ? "property" : "name"}="${key}" content="${escape(value)}">`),
    `<script type="application/ld+json">${JSON.stringify(data).replaceAll("<","\\u003c")}</script>`,
  ].join("\n")
}

export function sitemap(base, docs) {
  const urls = Array.from(docs, ({lang, id}) => {
    const links = alternates(base, id).map(item =>
      `    <xhtml:link rel="alternate" hreflang="${item.lang}" href="${escape(item.url)}"/>`)
    return [`  <url>`, `    <loc>${escape(base + canonical(lang, id))}</loc>`, ...links, `  </url>`].join("\n")
  })
  return `<?xml version="1.0" encoding="UTF-8"?>
<?xml-stylesheet type="text/css" href="sitemap.css"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:xhtml="http://www.w3.org/1999/xhtml">
${urls.join("\n")}
</urlset>
`
}
