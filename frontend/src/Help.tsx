import { Feedback } from "./Feedback"
import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from "react"
import { Button, Card, Disclosure, Input, Tooltip } from "@heroui/react"
import { ArrowUpRight, Check, Copy, Globe, Heart, Mail, Search, X } from "lucide-react"
import { localeCode, localizeMessage, t } from "./i18n"
import { guidePages } from "./helpLabels"
import { action } from "./model"
import { copy } from "./clipboard"
import "./help-tree.css"

function normalized(text: string) {
  return text.normalize("NFKC").toLowerCase()
    .replace(/\[([^\]]+)\]\([^)]+\)/g, "$1")
    .replace(/\*\*([^*]+)\*\*|`([^`]+)`/g, "$1$2")
    .replace(/\s+/g, " ")
}
function contents(locale: string) {
  const pages = guidePages(locale, t)
  // The offline translations share chapter order. Local language packs can
  // change every visible title without changing the navigation hierarchy.
  const original = guidePages("zh-CN", t)
  const custom = original.findIndex(([title]) => title === "自定义设备")
  const firmware = original.findIndex(([title]) => title === "编译固件")
  return pages.map(([title, ...lines], index) => {
    const faq = index === pages.length - 1
    const child = custom >= 0 && index > custom && index <= firmware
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
    return {
      title, index, heading, lines, questions, child,
      parent: index === custom,
      search: heading + " " + normalized(lines.join(" ")),
    }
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
// Bundle only the approved local illustrations. Help remains usable offline.
const illustrations = import.meta.glob<string>(
  ["../../docs/tray*.png", "../../docs/notifications*.png", "../../docs/screenshots-en/{tray,notifications}.png"],
  { eager: true, import: "default", query: "?url" },
)
function body(line: string, i: number) {
  if (!line.trim()) return null
  const image = line.match(/^!\[([^\]]+)\]\(([^)]+)\)$/)
  if (image) {
    const src = illustrations["../../docs/" + image[2]]
    return src ? <img key={i} className="my-4 w-full rounded-xl" src={src} alt={image[1]} /> : null
  }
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
  const [expanded, expand] = useState(true)
  const [searchExpanded, expandSearch] = useState(true)
  const nav = useRef<HTMLElement>(null)
  const search = normalized(query.trim())
  const words = search.split(/\s+/).filter(Boolean)
  const matches = (text: string) => words.every((w) => text.includes(w))
  const parent = chapters.find((c) => c.parent)
  const groupOpen = search ? searchExpanded : expanded
  const setGroupOpen = search ? expandSearch : expand
  const rows = chapters.flatMap((c) => {
    if (!matches(c.child && parent ? parent.heading + " " + c.search : c.search)) return []
    if (!c.questions.length) return [c]
    const questions = c.questions.filter((q) => matches(c.heading + " " + q.search))
    return questions.length ? [{ ...c, questions }] : []
  })
  const children = rows.filter((c) => c.child)
  // Include the group as a readable chapter even if only a child matched.
  // Rank actual matches first so that the group doesn't steal the result.
  const topics = chapters.filter(
    (c) => !c.child && ((c.parent && children.length > 0) || rows.some((r) => r.index === c.index)),
  )
  const active =
    (opened === parent?.index && children.length > 0 ? parent : rows.find((c) => c.index === opened)) ??
    rows.find((c) => c.heading.includes(search)) ??
    rows.find((c) => matches(c.heading)) ??
    children.find((c) => parent && matches(parent.heading + " " + c.heading)) ??
    // Prefer a complete UI label over a FAQ with its words scattered across the answer.
    rows.find((c) => c.questions.some((q) => q.search.includes(search))) ??
    rows.find((c) => c.search.includes(search)) ??
    rows.find((c) => c.questions.length) ??
    rows[0]
  function select(index: number) {
    open(index)
    nav.current?.closest("main")?.scrollTo(0, 0)
  }
  function navigate(event: KeyboardEvent<HTMLElement>) {
    if (event.altKey || event.ctrlKey || event.metaKey || event.shiftKey) return
    if (!(event.target instanceof HTMLButtonElement)) return
    const { key, currentTarget, target } = event
    if (!key.startsWith("Arrow") && key !== "Home" && key !== "End") return
    const trigger = currentTarget.querySelector<HTMLButtonElement>(".help-parent")
    const buttons = Array.from(currentTarget.querySelectorAll("button")).filter(
      (button) => !button.closest('[aria-hidden="true"]'),
    )
    const index = buttons.indexOf(target)
    const rtl = getComputedStyle(currentTarget).direction === "rtl"
    if (key === "ArrowDown") buttons[index + 1]?.focus()
    else if (key === "ArrowUp") buttons[index - 1]?.focus()
    else if (key === "Home") buttons[0]?.focus()
    else if (key === "End") buttons.at(-1)?.focus()
    else if (key === (rtl ? "ArrowLeft" : "ArrowRight") && target === trigger) {
      if (groupOpen) buttons[index + 1]?.focus()
      else setGroupOpen(true)
    } else if (key === (rtl ? "ArrowRight" : "ArrowLeft") && target.closest(".help-group")) {
      if (target === trigger && parent) {
        setGroupOpen(false)
        if (active?.child) select(parent.index)
      } else trigger?.focus()
    } else return
    event.preventDefault()
  }
  function topic(c: (typeof chapters)[number]) {
    return (
      <button
        type="button"
        key={c.index}
        onClick={() => select(c.index)}
        aria-current={c.index === active?.index ? "page" : undefined}
      >
        {c.title}
      </button>
    )
  }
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
              expandSearch(true)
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
        <nav
          ref={nav}
          className="help-tree"
          dir="auto"
          aria-label={t("帮助目录")}
          onKeyDownCapture={navigate}
        >
          {topics.map((c) => {
            if (!c.parent || !children.length) return topic(c)
            return (
              <Disclosure
                key={c.index}
                className="help-group"
                isExpanded={groupOpen}
                onExpandedChange={(next) => {
                  setGroupOpen(next)
                  select(c.index)
                }}
              >
                <Disclosure.Heading level={3}>
                  <Disclosure.Trigger
                    className="help-parent"
                    aria-current={c.index === active?.index ? "page" : undefined}
                    data-current-child={active?.child || undefined}
                  >
                    <span>{c.title}</span>
                    <Disclosure.Indicator aria-hidden />
                  </Disclosure.Trigger>
                </Disclosure.Heading>
                <Disclosure.Content>
                  <Disclosure.Body className="help-children">{children.map(topic)}</Disclosure.Body>
                </Disclosure.Content>
              </Disclosure>
            )
          })}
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
const email = "qq331607639@gmail.com"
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
  async function openLink(name: "authorSite" | "author" | "project") {
    try {
      await action(name)
    } catch {
      setStatus(t("无法打开默认浏览器"))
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
              onPress={() => void openLink("authorSite")}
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
              <Feedback message={status} />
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
        <Button onPress={() => void openLink("author")}>
          {t("GitHub 主页")}
          <ArrowUpRight size={16} />
        </Button>
        <Button variant="secondary" onPress={() => void openLink("project")}>
          {t("BatteryHub 仓库")}
          <ArrowUpRight size={16} />
        </Button>
        <Button variant="secondary" onPress={() => void action("donate").catch(e => setStatus(localizeMessage(e)))}>
          <Heart size={16} aria-hidden />
          {t("给 BatteryHub 捐赠")}
        </Button>
      </div>
    </Card>
  )
}
