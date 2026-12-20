import { useEffect, useMemo, useState } from "react"
import { Button, Card, Disclosure, Input, Tooltip } from "@heroui/react"
import { ArrowUpRight, Check, Copy, Globe, Mail, Search, X } from "lucide-react"
import { localeCode, t } from "./i18n"
import { guidePages } from "./helpLabels"
import { action } from "./model"
import { copy } from "./clipboard"

function normalized(text: string) {
  return text.normalize("NFKC").toLowerCase().replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
}
function contents(locale: string) {
  const pages = guidePages(locale, t)
  return pages.map(([title, ...lines], index) => {
    const faq = index === pages.length - 1
    const heading = normalized(title) + (faq ? " faq" : "")
    const questions: { title: string; answers: string[]; search: string }[] = []
    if (faq) {
      for (const line of lines) {
        if (line.startsWith("### ")) {
          questions.push({ title: line.slice(4), answers: [], search: normalized(line.slice(4)) })
        } else {
          const question = questions.at(-1)
          if (question) {
            question.answers.push(line)
            question.search += " " + normalized(line)
          }
        }
      }
    }
    return { title, index, heading, lines, questions, search: heading + " " + normalized(lines.join(" ")) }
  })
}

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
          title={t("在浏览器中打开")}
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
  const locale = localeCode()
  const chapters = useMemo(() => contents(locale), [locale])
  const [query, set] = useState("")
  const [opened, open] = useState(0)
  const search = normalized(query.trim())
  const words = search.split(/\s+/).filter(Boolean)
  const matches = (text: string) => words.every((w) => text.includes(w))
  const rows = chapters.flatMap((c) => {
    if (!matches(c.search)) return []
    if (!c.questions.length) return [c]
    const questions = c.questions.filter((q) => matches(c.heading + " " + q.search))
    return questions.length ? [{ ...c, questions }] : []
  })
  const active =
    rows.find((c) => c.index === opened) ??
    rows.find((c) => matches(c.heading)) ??
    rows.find((c) => c.questions.length) ??
    rows[0]
  return (
    <div className="bh-stack bh-help">
      <div className="bh-bar">
        <div className="bh-search">
          <Search size={16} />
          <Input
            aria-label={t("搜索使用帮助")}
            value={query}
            onChange={(e) => {
              set(e.target.value)
              open(e.target.value.trim() ? -1 : 0)
            }}
            placeholder={t("搜索帮助，例如接收器、AI、固件")}
          />
          {query && (
            <button
              aria-label={t("清空搜索")}
              onClick={() => {
                set("")
                open(0)
              }}
            >
              <X size={16} />
            </button>
          )}
        </div>
        <Button size="sm" variant="ghost" onPress={() => void action("helpOnline", { locale })}>
          {t("GitHub 在线版")}
          <ArrowUpRight size={14} />
        </Button>
      </div>
      <div className="bh-reader">
        <nav aria-label={t("帮助目录")}>
          {rows.map((c) => (
            <button
              key={c.index}
              onClick={(ev) => {
                open(c.index)
                ev.currentTarget.closest("main")?.scrollTo(0, 0)
              }}
              aria-current={c.index === active?.index ? "page" : undefined}
            >
              {c.title}
            </button>
          ))}
        </nav>
        {active ? (
          <Card key={active.index} className="bh-panel bh-article">
            <h2 dir="auto">{active.title}</h2>
            <article dir="auto">
              {active.questions.length
                ? active.questions.map((question) => (
                    <Disclosure
                      key={search + "/" + question.title}
                      defaultExpanded={words.length > 0 && !matches(active.heading)}
                      className="border-separator border-b last:border-b-0"
                    >
                      <Disclosure.Heading level={3}>
                        <Disclosure.Trigger className="flex w-full items-center justify-between gap-3 py-2 text-start">
                          {question.title}
                          <Disclosure.Indicator className="shrink-0" />
                        </Disclosure.Trigger>
                      </Disclosure.Heading>
                      <Disclosure.Content>
                        <Disclosure.Body>{question.answers.map(body)}</Disclosure.Body>
                      </Disclosure.Content>
                    </Disclosure>
                  ))
                : active.lines.map(body)}
            </article>
            <div className="bh-bar">
              <Button size="sm" variant="secondary" onPress={() => route("profiles")}>
                {t("自定义设备")}
              </Button>
              <Button size="sm" variant="ghost" onPress={() => route("settings")}>
                {t("打开设置")}
              </Button>
            </div>
          </Card>
        ) : (
          <div className="bh-blank">
            <strong>{t("没有找到相关内容")}</strong>
            <p>{t("试试更短的关键词，或清空搜索查看所有章节。")}</p>
          </div>
        )}
      </div>
    </div>
  )
}
const email = "12688@88.com"
export function Author() {
  const [status, setStatus] = useState("")
  useEffect(() => {
    if (!status) return
    const timer = window.setTimeout(() => setStatus(""), 3200)
    return () => window.clearTimeout(timer)
  }, [status])
  async function copyEmail() {
    try {
      await copy(email)
      setStatus(t("邮箱已复制"))
    } catch {
      setStatus(t("无法复制，请选中邮箱地址手动复制。"))
    }
  }
  async function mail() {
    try {
      await action("authorEmail")
    } catch {
      setStatus(t("未能打开邮件应用，请复制邮箱地址。"))
    }
  }
  return (
    <Card className="bh-panel bh-author">
      <header className="author-header">
        <img
          className="author-logo"
          src="./bigtiger.webp"
          width={96}
          height={96}
          alt={t("BigTiger 虎头标志")}
          draggable={false}
        />
        <div>
          <h2>BigTiger</h2>
          <p>{t("BatteryHub 开发者")}</p>
          <div className="author-links">
            <Button
              className="author-contact"
              variant="ghost"
              size="sm"
              onPress={() => void action("authorSite")}
              aria-label={t("打开作者网站 ibigtiger.com")}
            >
              <Globe size={15} aria-hidden />
              ibigtiger.com
              <ArrowUpRight size={13} aria-hidden />
            </Button>
            <div className="author-email">
              <Button
                className="author-contact"
                variant="ghost"
                size="sm"
                onPress={() => void mail()}
                aria-label={t("发送邮件") + " " + email}
              >
                <Mail size={15} aria-hidden />
                <span>{email}</span>
              </Button>
              <Tooltip delay={350}>
                <Button
                  isIconOnly
                  size="sm"
                  variant="ghost"
                  aria-label={t("复制邮箱地址")}
                  onPress={() => void copyEmail()}
                >
                  {status === t("邮箱已复制") ? <Check size={14} /> : <Copy size={14} />}
                </Button>
                <Tooltip.Content>{t("复制邮箱地址")}</Tooltip.Content>
              </Tooltip>
              <span role="status">{status}</span>
            </div>
          </div>
        </div>
      </header>
      <article>
        <h3>{t("为什么做 BatteryHub")}</h3>
        <p>
          {t("我桌上的键盘、鼠标、耳机和无线麦克风，各有各的方式看电量。打字时想知道键盘还能用多久，开麦前想确认两支麦克风都充好了，常常得打开好几个软件。")}
        </p>
        <p>
          {t("我想把这件事变得简单一点。平时只留一个托盘图标，提醒我哪台设备快没电了。鼠标移过去，就能看到每台设备的电量。")}
        </p>
        <p>
          {t("我也希望，换了新设备，你能自己把它接进来。只要设备提供了可读的电量信息，就值得试试，尽量不用等我为每个型号单独发一个新版本。")}
        </p>
      </article>
      <div className="bh-bar">
        <Button onPress={() => void action("author")}>
          {t("GitHub 主页")}
          <ArrowUpRight size={16} />
        </Button>
        <Button variant="secondary" onPress={() => void action("project")}>
          {t("BatteryHub 仓库")}
          <ArrowUpRight size={16} />
        </Button>
      </div>
    </Card>
  )
}
