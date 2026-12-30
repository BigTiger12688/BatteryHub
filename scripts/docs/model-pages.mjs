import { catalog } from "./models.mjs"

const esc = s => String(s).replaceAll("&", "&amp;").replaceAll("<", "&lt;").replaceAll(">", "&gt;").replaceAll('"', "&quot;")
const uniq = a => [...new Set(a.filter(Boolean))]
const labels = {
  phone:"手机", hidUsage:"HID 用途", "Xbox Wireless / Bluetooth":"Xbox 无线 / 蓝牙", "Xbox Wireless":"Xbox 无线",
  "USB cable":"USB 数据线", "Wireless adapter":"无线接收器", "Base station":"基站", "Switch mode":"Switch 模式",
  "Bluetooth":"蓝牙", "Bluetooth LE":"低功耗蓝牙", "HID":"HID 接口", serial:"串行接口",
  keyboard:"键盘", mouse:"鼠标", speaker:"音箱", headset:"耳机", gamepad:"手柄", microphone:"麦克风",
  Left:"左耳", Right:"右耳", Case:"充电盒", L:"左", R:"右",
}
const local = (zh, s) => zh ? labels[s] || s : s === "serial" ? "Serial" : s
const hasVid = row => /^[\dA-F]{4}:[\dA-F]{4}$/.test(row.id)
const rulePath = r => "device-library/rules/" + r.file
const pathText = (zh, r) => r.paths.map(s => local(zh, s)).join(" / ")
const modelTitle = (zh, p) => {
  if (p.name) return zh && p.aliases.length ? p.aliases[0] + " " + p.name : p.name
  if (p.id === "hardware-system") return zh ? "系统接口与通用检测规则" : "System interfaces and generic rules"
  const prefix = p.id.slice(-1).toUpperCase()
  return zh ? "硬件编号以 " + prefix + " 开头的设备" : "Hardware IDs starting with " + prefix
}
const list = items => "<ul>" + items.map(item => "<li>" + item + "</li>").join("") + "</ul>"

function table(rows, zh, repo) {
  const t = (cn, en) => zh ? cn : en
  const headings = [t("编号与规则","ID and rule"), t("连接与匹配条件","Connection and matching"),t("可核对的读数","What to check")]
  return '<div class="scroll"><table class="model-rules"><thead><tr>' + headings.map(h => "<th>" + h + "</th>").join("") +
    "</tr></thead><tbody>" + rows.map(r => {
      const conditions = [
        pathText(zh,r), ...r.ports, ...r.releases.map(n => "HID release " + n),
        ...r.interfaces.map(n => "HID " + n),
      ]
      const readings = [
        r.labels.map(l => local(zh,l)).join(" / "),
        r.stepped && t("含分档读数","Includes discrete levels"),
        r.charging && t("充电标志","Charging flag"),
        r.voltage && t("电压","Voltage"),
        r.curve && t("电压曲线","Voltage curve"),
        r.push && t("监听上报","Listens for reports"),
      ].filter(Boolean)
      if (!readings.length) readings.push(t("查看设备返回的电量及时间","Check the level and report time"))
      const link = repo + "/blob/main/" + rulePath(r)
      const anchor = hasVid(r) ? ' id="id-' + r.id.toLowerCase().replace(":", "") + '"' : ""
      const cell = i => '<td data-label="' + headings[i] + '">'
      return '<tr' + anchor + '>' + cell(0) + '<a href="' + link + '"><code>' + esc(r.id) + "</code></a><br>" + esc(r.ruleName) +
        (r.direct === false ? "<br>" + t("按别名匹配","Lookup alias") : "") +
        (r.shared ? "<br><strong>" + t("共享规则","Shared rule") + "</strong>" : "") +
        "</td>" + cell(1) + conditions.map(esc).join("<br>") + "</td>" + cell(2) + readings.map(esc).join("<br>") + "</td></tr>"
    }).join("") + "</tbody></table></div>"
}

function instructions(rows, zh) {
  const t = (cn, en) => zh ? cn : en
  const paths = new Set(rows.flatMap(r => r.paths))
  const system = new Set(rows.flatMap(r => r.protocols))
  const steps = []
  if (system.has("controllerService"))
    steps.push(t("启动飞智空间站 4.x 的本机服务，将手柄设为 2.4 GHz XInput 模式。此路径通过空间站读取电量格数。", "Start the local Flydigi Space Station 4.x service and select 2.4 GHz XInput mode on the controller. This path reads the battery bars reported by Space Station."))
  if ([...paths].some(v => /Bluetooth/.test(v)))
    steps.push(t("在 Windows 蓝牙设置确认设备已连接到这台电脑。多设备配对时，切换到电脑所在的通道。","Connect the device to this PC in Windows Bluetooth settings. On a multi-host device select the slot paired with the PC."))
  if (paths.has("Xbox Wireless") || system.has("gamingInput"))
    steps.push(t("接通手柄，先确认 Windows 能收到按键，再检查电池状态。","Turn on the controller and confirm that Windows receives input before checking its battery."))
  const receiver = rows.filter(r => hasVid(r) && r.paths.some(p => /2\.4|Wireless adapter|Base station|NearLink/.test(p)))
  const cable = rows.filter(r => r.paths.includes("USB cable"))
  if (receiver.length) steps.push(t("使用接收器时，插入配套接收器并唤醒外设。先查接收器编号，例如 ","For receiver mode, plug in the paired receiver and wake the peripheral. Check the receiver ID, for example ") + "<code>" + esc(receiver[0].id) + "</code>" + t("。仅识别到接收器时也可能没有电量。",". A receiver alone can remain visible without a live battery reading."))
  if (cable.length) steps.push(t("有线模式请用可传输数据的线，连接电脑后再核对 ","For wired mode use a data cable and check for ") + "<code>" + esc(cable[0].id) + "</code>" + t("。只接充电器不会建立 USB 数据连接。"," on the PC. A wall charger alone cannot establish a USB data connection."))
  if (!steps.length || paths.has("HID") || paths.has("USB")) steps.push(t("按下表确认电脑识别的设备接口。USB HID 描述接口类型，单凭它无法判断设备用了数据线还是无线接收器。","Check the interface that Windows detects against the table below. USB HID describes the interface. A cable and a wireless receiver can both expose one."))
  steps.push(t("打开 BatteryHub「设备总览」，清空筛选。唤醒设备后按 F5 刷新一次，打开卡片检查电量和更新时间。","Open the BatteryHub Dashboard and clear its filters. Wake the device, press F5 once and open the card to check the level and update time."))
  return "<ol>" + steps.map(s => "<li>" + s + "</li>").join("") + "</ol>"
}

function article(p, zh, repo) {
  const t = (cn,en) => zh ? cn : en
  const {rows} = p
  const title = modelTitle(zh,p)
  const named = !!p.name
  const lookup = named && rows.every(r => !r.direct)
  const heading = !named ? title : lookup
    ? t(title + " 在 Windows 上能查看电量吗？","Can Windows show the battery level of " + title + "?")
    : t("Windows 怎么查看 " + title + " 的电量？","How to check the " + title + " battery on Windows")
  const ids = rows.filter(hasVid).map(r => r.id)
  const types = uniq(rows.map(r => r.kind === "battery" ? "" : local(zh,r.kind)))
  const routes = uniq(rows.map(r => pathText(zh,r))).join(zh ? "、" : ", ")
  const hint = ids.length ? ids.slice(0,3).join(" / ") : routes
  const description = lookup ? t("在 BatteryHub 中按别名查找 " + title + "，核对 " + hint + " 和实际连接方式，判断当前版本是否能上报电量。","Look up " + title + " by alias in BatteryHub. Check " + hint + " and the connection mode to see if this revision reports a battery.") : named ? t("用 BatteryHub 查询 " + title + " 电量。核对 " + hint + " 的连接条件、设备库规则和读数时间，排查连接后没有电量的情况。",
    "Check " + title + " battery levels with BatteryHub. Match " + hint + " against the device library and troubleshoot missing or stale readings.") :
    t(title + "的接口和读取规则。按编号核对，避免误用同名设备配置。",title + " in BatteryHub. Look up the interface and check which rule applies to your hardware.")
  const h2 = s => "<h2>" + s + "</h2>"
  const para = s => "<p>" + s + "</p>"
  let html = '<h1>' + esc(heading) + '</h1>'
  if (named) {
    html += '<p class="model-tags">' + [...types, routes].map(s => "<span>" + esc(s) + "</span>").join("") + "</p>"
    html += para(t("在「设备库」搜索 ", "In Device library, search for ") + "<strong>" + esc(p.name) + "</strong>" +
      (ids.length ? t("，或输入硬件编号，例如 ", " or enter a hardware ID such as ") + "<code>" + esc(ids[0]) + "</code>" : "") +
      t("。先核对手上的版本和连接方式。", ". Match the device revision and connection you are actually using."))
    if (lookup) html += para(t("此名称来自设备库的查找线索。规则名可能不同，请在下表核对接口。仅凭名称无法确认这个批次能读取电量。","This name is a lookup hint. The actual rule can have a different name. Check the interface below before assuming your revision reports a battery."))
    html += h2(t("连接后查看电量","Connect and check the reading")) + instructions(rows,zh)
  } else {
    html += para(ids.length
      ? t("这些规则没有明确的商品型号。用「自定义设备」中的完整编号查表，再对照接口。接收器与有线连接可能出现不同的编号。","These rules have no specific model name. Find the complete ID in Custom devices, then match its interface. Receiver and cable connections can have different IDs.")
      : t("这些规则按系统服务、设备系列或接口特征识别设备。星号代表多个产品编号，auto 开头的编号是自动检测规则名，不能直接用作硬件编号。","These rules use system services, families or interface features. An asterisk matches multiple product IDs. Names beginning with auto identify detection rules, not hardware IDs."))
    html += para(t("连接并唤醒外设，在「设备总览」按 F5 刷新一次。打开设备卡片，确认显示的是新读数。如果只显示接收器，请检查配对和无线通道。","Connect and wake the peripheral. Press F5 once on the Dashboard and open the card to check the timestamp. If only the receiver appears, check pairing and the wireless mode."))
  }
  html += h2(t("核对设备库规则","Match the library rule"))
  if (ids.length) html += para(t("在「自定义设备」查看 VID:PID。表中的 HID 数字是用途页和用途，IF 是接口序号。点击编号可打开对应 JSON。","Find the VID:PID in Custom devices. HID pairs below are usage page and usage, and IF is the interface number. Select an ID to open its JSON rule."))
  html += table(rows,zh,repo)
  if (named && ids.length) {
    const [vendor,product] = ids[0].split(":")
    const win = "<code>VID_" + vendor + "&amp;PID_" + product + "</code>"
    html += para(t("在「自定义设备 → 申请设备支持」中选择设备即可查看编号，无需提交申请。在 Windows 设备管理器的「属性 → 详细信息 → 硬件 ID」中，",
      "Select a device in Custom devices → Request device support to see the ID without submitting anything. In Windows Device Manager, under Properties → Details → Hardware IDs, ") +
      win + t(" 对应 ", " corresponds to ") + "<code>" + ids[0] + "</code>" + t("。","."))
  }
  html += para(t("这里列出的是规则能识别的字段。不同批次和固件可能只返回其中一部分，不能据此认定已通过实机验证。","The table describes fields understood by the rules. Firmware and hardware revisions may supply fewer values. A listing alone does not establish a hardware test."))
  if (named) {
    const checks = []
    if (rows.some(r=>r.shared)) checks.push(t("同一接口可能服务于多个型号。核对产品名、HID 版本和实际上报的部件，保留能正常使用的规则。","Several models can use this interface. Compare the product name, HID revision and reported parts before replacing a working rule."))
    if (rows.some(r=>r.labels.length)) checks.push(t("逐个查看部件的更新时间。某个部件暂时没有上报时，请勿把空白当作 0%。","Check the time for each component separately. A missing report does not mean a flat battery."))
    if (rows.some(r=>r.stepped)) checks.push(t("部分回包只提供档位。即使数字长时间不变，也可以通过采样时间判断是否有新数据。","Some reports supply only discrete levels. Check the sample time to distinguish an unchanged level from an old reading."))
    if (rows.some(r=>r.charging)) checks.push(t("接通电源后对照新样本里的充电标志。充电已停止时，插着线也可能没有充电图标。","After connecting power, check the charging flag in a new sample. The icon can disappear while plugged in if charging has stopped."))
    if (rows.some(r=>r.voltage || r.curve)) checks.push(t("右键卡片打开「电量分析 → 采样记录」，按同一时刻对照电压、原始电量和最终显示。","Right-click the card and open Battery analysis → Sample log. Compare voltage, raw level and displayed value at the same time."))
    if (rows.some(r=>r.push)) checks.push(t("此规则会监听报告。操作设备后，查看「通信与节能」中的设备上报次数，主动查询为零也可能正常。","This rule listens for reports. Check the report count in Communication and power after using the device. Zero active queries can be normal."))
    checks.push(t("只有「上次电量」时，先唤醒设备确认时间变化。检查是否暂停了主动查询，再核对软件和设备库更新。","If you see only Last known, wake the device and check for a new timestamp. Check whether active queries are paused, then check for app and library updates."))
    html += h2(t("读数不符合预期时","If the reading looks wrong")) + list(checks)
    if (p.related.length) html += h2(t("共用硬件编号的其他型号","Other models sharing a hardware ID")) +
      para(p.related.map(a => '<a href="' + a.id + '.html">' + esc(a.name) + '</a>').join(" · "))
  }
  const links = [["models","按型号或编号查找","Find another model"],["download","下载 BatteryHub","Download BatteryHub"]]
  if (rows.some(r=>r.protocols.includes("accessory"))) links.push(["airpods-battery","查看左右耳和充电盒","Earbuds and case"])
  if (rows.some(r=>r.kind==="microphone")) links.push(["lark-a2","无线麦克风示例","Wireless microphone example"])
  if (rows.some(r=>r.kind==="gamepad")) links.push(["game-overlay","全屏游戏低电提醒","Alerts in fullscreen games"])
  if (rows.some(r=>r.kind==="mouse" && r.paths.some(s=>/adapter|2\.4/.test(s)))) links.push(["wireless-mouse-battery","接收器排查","Receiver troubleshooting"])
  links.push(ids.length ? ["import-profiles","核对和恢复配置","Compare or restore profiles"] : ["battery-readings","核对采样记录","Compare readings"],["taskbar-battery","显示在任务栏","Taskbar setup"])
  html += h2(t("继续操作","Next steps")) + para(links.map(([id,cn,en])=>'<a href="' + id + '.html">' + t(cn,en) + '</a>').join(" · "))
  return {html, summary:[heading,description]}
}

function directory(pages, zh, count) {
  const t = (cn,en) => zh ? cn : en
  const heading = t("按型号查 Windows 电量教程","Find a Windows battery guide by model")
  const description = t("搜索品牌、设备型号或 VID:PID，核对连接方式、接口和读取规则，查找 Windows 外设电量教程。","Search by brand, model or VID:PID to check connection options, interface requirements and battery reporting on Windows.")
  const groups = new Map()
  for (const p of pages) {
    const group = p.name ? (/^[a-z]/i.test(p.name) ? p.name[0].toUpperCase() : t("数字与其他","Numbers and other names")) : t("按硬件编号和系统接口查","Hardware IDs and system interfaces")
    if (!groups.has(group)) groups.set(group, [])
    const ids = uniq(p.rows.map(r=>r.id))
    const keys = uniq([p.name, ...(p.aliases || []), ...(p.searchNames || []), ...ids, ...p.rows.flatMap(r=>[r.ruleName,r.kind,local(true,r.kind)])]).join("|")
    const sub = p.name ? ids.slice(0,2).join(" · ") + (ids.length > 2 ? " …" : "") : ids.length + t(" 条规则"," rules")
    groups.get(group).push('<li data-keys="' + esc(keys) + '"><a href="' + p.id + '.html">' + esc(modelTitle(zh,p)) + '<small>' + esc(sub) + '</small></a></li>')
  }
  let html = '<h1>' + heading + '</h1><p>' + t("从 " + count.toLocaleString("en-US") + " 份规则查找连接方法。一个型号可有多个编号，同一编号也可能对应多个型号。", "Browse " + count.toLocaleString("en-US") + " rules. Models can have multiple IDs, and several models may share one ID.") + '</p>'
  html += '<div hidden id="lookup"><label for="query">' + t("品牌、型号或硬件编号","Brand, model or hardware ID") + '</label><input id="query" type="search" placeholder="Keychron Q10 Max / 3547:0411"><p role="status"></p></div>'
  html += '<p><a href="devices.html">' + t("查看品牌表","Brand index") + '</a> · <a href="custom-devices.html">' + t("没有找到设备？","Device missing?") + '</a></p>'
  html += '<div id="models">' + [...groups].map(([letter,items]) => '<details><summary>' + letter + ' (' + items.length + ')</summary><ul>' + items.join("") + '</ul></details>').join("") + '</div>'
  return {html,summary:[heading,description]}
}

export function addModelPages(docs, repo) {
  const {pages,count} = catalog()
  for (const lang of ["zh", "en"]) {
    const zh = lang === "zh"
    function add(id, source, content) {
      const url = lang + "/" + id + ".html"
      if (docs.has(url)) throw Error("Duplicate guide " + url)
      docs.set(url, {id, lang, source, url, headings:[], generated:true, ...content})
    }
    add("models", "device-library/rules", directory(pages, zh, count))
    for (const p of pages) add(p.id, rulePath(p.rows[0]), article(p, zh, repo))
  }
  console.log("Device documentation:", count, "rules,", pages.filter(p=>p.name).length, "named entries")
}
