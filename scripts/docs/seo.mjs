// Keep page titles specific enough to stand on their own outside the sidebar.
const summaries = {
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
    en: ["BatteryHub – Bluetooth and 2.4 GHz battery monitor for Windows", "Add custom USB battery profiles without coding. Monitor Bluetooth and 2.4 GHz devices from one tray icon, with built-in support for 500+ models and variants."],
    zh: ["BatteryHub – Windows 蓝牙与 2.4G 无线外设电量监控", "型号没收录？自定义添加能上报电量的 USB 设备，按需组合多块电池，无需编程。内置 500 多个型号与版本，在 Windows 托盘查看蓝牙与 2.4 GHz 外设电量。"],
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
    en: ["Add a custom USB HID device or 2.4 GHz receiver", "Try automatic detection, compare readings with the manufacturer's app and verify a battery report before saving a custom device profile in BatteryHub."],
    zh: ["添加自定义 USB HID 设备与 2.4G 接收器", "没有找到自己的设备型号？尝试自动识别、比对厂商软件读数或导入设备配置，验证 USB HID 报告中的电量后保存规则。"],
  },
  faq: {
    en: ["Missing battery readings and other common questions", "Find out why battery levels may be missing, outdated or different over Bluetooth and 2.4 GHz. Troubleshoot duplicate devices, sleep status and alerts."],
    zh: ["无线外设不显示电量怎么办？常见问题与排查", "蓝牙有电量，换成 2.4G 接收器就没有？查看连接模式、设备重复、休眠状态、读数不刷新和低电提醒的排查方法。"],
  },
  ai: {
    en: ["Configure built-in AI for custom device setup", "Choose an API provider, configure the model and check which device data is shared when asking AI to help identify a USB battery reading."],
    zh: ["配置内置 AI 辅助识别设备电量", "了解如何选择 API 格式、填写服务地址和模型，以及用内置 AI 辅助识别 USB 设备电量时会发送哪些数据。"],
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
  return ["en", "zh", ""].map(lang => ({ lang: lang || "x-default", url: base + canonical(lang, id) }))
}

export function entrySummary(id) {
  const [heading, description] = summaries[id].en
  return `<h1>${escape(heading)}</h1><p>${escape(description)}</p>`
}

export function metadata(base, repo, id, lang) {
  const [heading, description] = summaries[id][lang]
  const home = id === "index"
  const zh = lang === "zh"
  const title = home ? heading : heading + " · BatteryHub"
  const url = base + canonical(lang, id)
  const image = base + (home ? (zh ? "docs/social-main.zh.png" : "docs/social-main.png") : preview(lang))
  const alt = home
    ? (zh ? "BatteryHub 主界面，查看无线外设电量并自定义添加设备" : "BatteryHub dashboard for wireless batteries and custom device profiles")
    : zh ? "BatteryHub 托盘列表显示键盘、鼠标、耳机、双麦克风和手柄电量" : "BatteryHub tray showing battery levels for a keyboard, mouse, earbuds, two microphones and a gamepad"
  const tags = {
    "og:site_name": "BatteryHub", "og:type": home ? "website" : "article",
    "og:title": title, "og:description": description, "og:url": url,
    "og:locale": zh ? "zh_CN" : "en_US", "og:locale:alternate": zh ? "en_US" : "zh_CN",
    "og:image": image, "og:image:type": "image/png", "og:image:width": "3840", "og:image:height": "1920", "og:image:alt": alt,
    "twitter:card": "summary_large_image", "twitter:title": title, "twitter:description": description,
    "twitter:image": image, "twitter:image:alt": alt,
  }
  const data = {
    "@context": "https://schema.org",
    "@type": home ? "SoftwareApplication" : "TechArticle",
    url, description, image,
    author: { "@type": "Person", name: "BigTiger", url: "https://ibigtiger.com/" },
    ...(home ? {
      name: "BatteryHub", alternateName: "BigTiger12688/BatteryHub", operatingSystem: "Windows", applicationCategory: "UtilitiesApplication",
      downloadUrl: repo + "/releases/latest", sameAs: repo, isAccessibleForFree: true,
      offers: { "@type": "Offer", price: "0", priceCurrency: "USD" },
      license: repo + "/blob/main/LICENSE",
    } : { headline: heading, inLanguage: zh ? "zh-Hans" : "en" }),
  }
  return [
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
