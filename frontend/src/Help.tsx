import { useState } from "react"
import { Button, Card, Input } from "@heroui/react"
import { ArrowUpRight, Search, X } from "lucide-react"
import help from "../../docs/help.md?raw"
import { action } from "./model"

const chapters = help
  .replace(/\r/g, "")
  .split(/^## /m)
  .slice(1)
  .map((text, i) => {
    const [title, ...lines] = text.trim().split("\n")
    return { title, lines, index: i, search: text.toLowerCase() }
  })

// Only the small, local Markdown subset used in docs/help.md. Render text as
// React nodes and keep navigation limited to explicit desktop actions.
function inline(text: string) {
  return text.split(/(\*\*[^*]+\*\*|`[^`]+`|\[[^\]]+\]\([^)]+\))/g).map((part, i) => {
    if (part.startsWith("**")) return <strong key={i}>{part.slice(2, -2)}</strong>
    if (part.startsWith("`")) return <code key={i}>{part.slice(1, -1)}</code>
    const match = part.match(/^\[([^\]]+)\]\(([^)]+)\)$/)
    if (match)
      return (
        <button
          className="bh-reference"
          key={i}
          title="在浏览器中打开"
          onClick={() => void action("helpReference", { topic: match[2] })}
        >
          {match[1]}
          <ArrowUpRight size={13} aria-hidden />
        </button>
      )
    return part
  })
}
function body(line: string, i: number) {
  if (!line.trim()) return null
  if (line.startsWith("### ")) return <h3 key={i}>{inline(line.slice(4))}</h3>
  const m = line.match(/^(-|\d+\.) (.+)$/)
  return m ? (
    <div className="bh-step" key={i}>
      <span>{m[1] === "-" ? "•" : m[1]}</span>
      <p>{inline(m[2])}</p>
    </div>
  ) : (
    <p key={i}>{inline(line)}</p>
  )
}
export function Help({ route }: { route: (to: string) => void }) {
  const [query, set] = useState("")
  const [opened, open] = useState(0)
  const words = query.trim().toLowerCase().split(/\s+/)
  const rows = chapters.filter((c) => words.every((w) => c.search.includes(w)))
  const active = query.trim() ? (rows.find((r) => r.index === opened)?.index ?? rows[0]?.index) : opened
  return (
    <div className="bh-stack bh-help">
      <div className="bh-bar">
        <div className="bh-search">
          <Search size={16} />
          <Input
            aria-label="搜索使用帮助"
            value={query}
            onChange={(e) => {
              set(e.target.value)
              open(e.target.value.trim() ? -1 : 0)
            }}
            placeholder="搜索帮助，例如接收器、AI、固件"
          />
          {query && (
            <button
              aria-label="清空搜索"
              onClick={() => {
                set("")
                open(0)
              }}
            >
              <X size={16} />
            </button>
          )}
        </div>
        <Button size="sm" variant="ghost" onPress={() => void action("helpOnline")}>
          GitHub 在线版
          <ArrowUpRight size={14} />
        </Button>
      </div>
      <div className="bh-reader">
        <nav aria-label="帮助目录">
          {rows.map((c) => (
            <button
              key={c.index}
              onClick={(ev) => {
                open(c.index)
                ev.currentTarget.closest("main")?.scrollTo(0, 0)
              }}
              aria-current={c.index === active ? "page" : undefined}
            >
              {c.title}
            </button>
          ))}
        </nav>
        {rows.length ? (
          rows
            .filter((c) => c.index === active)
            .map((c) => (
              <Card key={c.index} className="bh-panel bh-article">
                <h2>{c.title}</h2>
                <article>{c.lines.map(body)}</article>
                <div className="bh-bar">
                  <Button size="sm" variant="secondary" onPress={() => route("profiles")}>
                    自定义设备
                  </Button>
                  <Button size="sm" variant="ghost" onPress={() => route("settings")}>
                    打开设置
                  </Button>
                </div>
              </Card>
            ))
        ) : (
          <div className="bh-blank">
            <strong>没有找到相关内容</strong>
            <p>试试更短的关键词，或清空搜索查看所有章节。</p>
          </div>
        )}
      </div>
    </div>
  )
}
export function Author() {
  return (
    <Card className="bh-panel bh-author">
      <div className="bh-bar">
        <span className="bh-monogram" aria-hidden>
          BT
        </span>
        <div>
          <h2>BigTiger</h2>
          <p>BatteryHub 开发者</p>
        </div>
      </div>
      <article>
        <h3>为什么做 BatteryHub</h3>
        <p>
          我桌上的键盘、鼠标、耳机和无线麦克风，各有各的方式看电量。打字时想知道键盘还能用多久，开麦前想确认两支麦克风都充好了，常常得打开好几个软件。
        </p>
        <p>
          我想把这件事变得简单一点。平时只留一个托盘图标，提醒我哪台设备快没电了。鼠标移过去，就能看到每台设备的电量。
        </p>
        <p>
          我也希望，换了新设备，你能自己把它接进来。只要设备提供了可读的电量信息，就值得试试，尽量不用等我为每个型号单独发一个新版本。
        </p>
      </article>
      <div className="bh-bar">
        <Button onPress={() => void action("author")}>
          GitHub 主页
          <ArrowUpRight size={16} />
        </Button>
        <Button variant="secondary" onPress={() => void action("project")}>
          BatteryHub 仓库
          <ArrowUpRight size={16} />
        </Button>
      </div>
    </Card>
  )
}
