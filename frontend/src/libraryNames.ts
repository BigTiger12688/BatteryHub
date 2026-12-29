// Search vocabulary only. A brand, series or localized spelling must never
// cause a HID binding, a protocol change, or an extra device read.
const aliases: Record<string, string[]> = {
  logitech: ["罗技", "羅技"], razer: ["雷蛇"], rapoo: ["雷柏"], inphic: ["英菲克"],
  keychron: ["渴创", "渴創"], mchose: ["迈从", "邁從"],
  edifier: ["漫步者"], hecate: ["漫步者电竞", "漫步者電競"], hollyland: ["猛玛", "猛瑪", "猛犸", "猛獁"],
  asus: ["华硕", "華碩"], rog: ["玩家国度", "玩家國度"], msi: ["微星"],
  hp: ["惠普"], hyperx: ["极度未知", "極度未知"], corsair: ["美商海盗船", "海盗船", "美商海盜船", "海盜船"],
  steelseries: ["赛睿", "賽睿"], turtlebeach: ["乌龟海岸", "烏龜海岸"],
  lenovo: ["联想", "聯想"], huawei: ["华为", "華為"], xiaomi: ["小米"], sony: ["索尼"],
  legion: ["拯救者"], dell: ["戴尔", "戴爾"], alienware: ["外星人"], philips: ["飞利浦", "飛利浦"],
  microsoft: ["微软", "微軟"], apple: ["苹果", "蘋果"], nintendo: ["任天堂"],
  cherry: ["樱桃", "櫻桃"], aula: ["狼蛛"], ajazz: ["黑爵"], dareu: ["达尔优", "達爾優"],
  attackshark: ["攻击鲨鱼", "攻擊鯊魚", "攻击鲨", "攻擊鯊"], delux: ["多彩"], darmoshark: ["达摩鲨", "達摩鯊"],
  lingbao: ["灵宝", "靈寶"], zaopin: ["造品"], thunderobot: ["雷神"], valkyrie: ["瓦尔基里", "瓦爾基里"],
  fuhlen: ["富勒"], xiberia: ["西伯利亚", "西伯利亞"], eweadn: ["前行者"],
  machenike: ["机械师", "機械師"], ausdom: ["阿斯盾"], langtu: ["狼途"], durgod: ["杜伽"],
  weikav: ["维咖", "維咖"], lofree: ["洛斐"], redragon: ["红龙", "紅龍"], ugreen: ["绿联", "綠聯"],
  zuoya: ["佐亚", "佐亞"], incott: ["因科特"], bloody: ["血手幽灵", "血手幽靈"],
  a4tech: ["双飞燕", "雙飛燕"], benq: ["明基"], zowie: ["卓威"], kzzi: ["珂芝"],
  beyerdynamic: ["拜亚动力", "拜亞動力", "拜雅"], sades: ["赛德斯", "賽德斯"],
  jabra: ["捷波朗"], coolermaster: ["酷冷至尊"], madcatz: ["美加狮", "美加獅"],
  havit: ["海威特"], baseus: ["倍思"],
  gamesir: ["盖世小鸡", "蓋世小雞", "小鸡", "小雞"], beitong: ["北通"], "8bitdo": ["八位堂"],
  flydigi: ["飞智", "飛智"], gravastar: ["重力星球"], jamesdonkey: ["贱驴", "賤驢"],
  direwolf: ["冰原狼"], dragonfly: ["蜻蜓"], deathadder: ["炼狱蝰蛇", "煉獄蝰蛇"], viper: ["毒蝰"],
  blackwidow: ["黑寡妇", "黑寡婦"], basilisk: ["巴塞利斯蛇"],
}

const spellings = new Map(Object.entries(aliases).flatMap(([key, words]) =>
  words.map(word => [word, key] as const)))
const localName = new RegExp([...spellings.keys()].sort((a, b) => b.length - a.length).join("|"), "g")

export function normalizeName(s: string) {
  return s.normalize("NFKC").toLowerCase()
    .replace(localName, word => " " + spellings.get(word)! + " ")
    .replace(/\bbetop\b/g, "beitong")
    .replace(/\blogi(?:cool)?\b/g, "logitech")
    .replace(/[-_‐‑–—]/g, " ")
    .trim()
}

function variants(s: string) {
  const name = normalizeName(s).replace(/\b[\da-f]{4}:[\da-f]{4}\b/g, "")
  const compact = name.replace(/\s+/g, "")
  const extra = []
  if (/\brog\b/.test(name)) extra.push("asus" + compact, "asus" + compact.replace("rog", ""))
  if (/\bhecate\b/.test(name)) extra.push("edifier" + compact)
  if (/^bloody\b/.test(name)) extra.push("a4tech" + compact)
  if (/^legion\b/.test(name)) extra.push("lenovo" + compact)
  if (/^zowie\b/.test(name)) extra.push("benq" + compact)
  if (/^alienware\b/.test(name)) extra.push("dell" + compact)
  if (/^handheld legend\b/.test(name)) extra.push(compact.replace("handheldlegend", "hhl"))
  if (/^royal kludge\b/.test(name)) extra.push(compact.replace(/^royalkludge(?:rk)?/, "rk"))
  if (/^rk\b/.test(name)) extra.push("royalkludge" + compact)
  if (/^valkyrie\b/.test(name)) extra.push(compact.replace("valkyrie", "vk"))
  if (/^vk\b/.test(name)) extra.push(compact.replace(/^vk/, "valkyrie"))
  if (/\bdragonfly\b/.test(name)) extra.push(compact.replace("dragonfly", ""))
  if (/\bplus\b/.test(name)) extra.push(compact.replace("plus", "+"))
  if (compact.includes("+")) extra.push(compact.replace("+", "plus"))
  return [compact, ...extra].join(" ")
}

// A few older display names list several brands in one string. Keep
// shortcuts like "H9 / H7" together but split at an actual brand change.
const brands = new Set([...Object.keys(aliases), "akko", "atk", "vgn", "vxe", "nuphy", "vk"])
export function modelText(s: string) {
  if (!s.includes(" / ")) return variants(s)
  const parts: string[] = []
  for (const item of s.split(" / ")) {
    if (!parts.length || (brands.has(item.trim().split(/\s+/, 1)[0].toLowerCase())
      && !brands.has(parts[parts.length - 1].trim().toLowerCase()))) parts.push(item)
    else parts[parts.length - 1] += " / " + item
  }
  return parts.map(variants).join("\n")
}
