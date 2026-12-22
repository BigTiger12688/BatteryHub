import { useEffect, useState } from "react"
import { Button, Input, Modal, Spinner, Switch } from "@heroui/react"
import { ChevronLeft, ChevronRight, Database, Search } from "lucide-react"
import { call } from "./model"
import { dateLocale, localeCode, localizeMessage, t } from "./i18n"
import { Feedback } from "./Feedback"

type Entry = {
  name: string
  product: string
  engine?: string
  id?: string
  enabled?: boolean
  release?: string
  issue?: number
  query?: boolean
  personal: boolean
}
type Library = {
  version: number
  bundled: boolean
  changes?: { zh: string; en: string }
  updated?: string
  rows: Entry[]
}

function fetchLibrary() {
  return call<Library>("profiles", { action: "libraryInfo", data: {} })
}

const size = 7

export function LibraryBrowser({ version, demo }: { version?: number; demo: boolean }) {
  const [open, setOpen] = useState(false)
  const [data, setData] = useState<Library>()
  const [error, setError] = useState("")
  const [busy, setBusy] = useState(false)
  const [query, setQuery] = useState("")
  const [page, setPage] = useState(0)

  useEffect(() => {
    if (!open) return
    let stale = false
    setError("")
    setData(undefined)
    fetchLibrary().then(result => {
      if (!stale) setData(result)
    }).catch(e => { if (!stale) setError(localizeMessage(e)) })
    return () => { stale = true }
  }, [open, version])

  async function toggle(id: string, enabled: boolean) {
    setBusy(true)
    setError("")
    try {
      await call("profiles", { action: "toggleOfficial", data: { id, enabled } })
      setData(await fetchLibrary())
    } catch (e) {
      setError(localizeMessage(e))
    } finally {
      setBusy(false)
    }
  }

  const term = query.trim().toLowerCase()
  const matches = data?.rows.filter(r =>
    [r.name, r.product, r.product.replace(":", ""), r.engine, r.release, r.issue && "#" + r.issue]
      .some(text => text && text.toLowerCase().includes(term))) ?? []
  const last = Math.max(0, Math.ceil(matches.length / size) - 1)
  const current = Math.min(page, last)
  const start = current * size
  const changes = data?.changes
  const translated = changes && t(changes.zh)
  const summary = changes && (translated === changes.zh && !localeCode().startsWith("zh") ? changes.en : translated)
  return <>
    <Button className="library-open" size="sm" variant="secondary" onPress={() => {
      setQuery("")
      setPage(0)
      setOpen(true)
    }}>
      <Search size={14} aria-hidden />{t("浏览设备库")}
    </Button>
    {open && <Modal>
      <Modal.Backdrop isOpen onOpenChange={setOpen}>
        <Modal.Container scroll="inside">
          <Modal.Dialog className="device-dialog library-dialog h-[min(670px,calc(100dvh-80px))] sm:max-w-[590px]">
            <Modal.CloseTrigger />
            <Modal.Header>
              <Modal.Heading className="flex flex-wrap items-center gap-2 pe-7">
                <Database size={19} />{t("设备库")}
                {data && <span className="text-sm font-normal text-muted">v{data.version}</span>}
              </Modal.Heading>
              {data && <div className="mt-1 flex flex-wrap items-center gap-x-3 gap-y-1 text-xs text-muted">
                <span>{data.bundled ? t("随应用提供") : t("已验证更新签名")}</span>
                {data.updated && <time dateTime={data.updated}>{new Date(data.updated + "T00:00:00").toLocaleDateString(dateLocale())}</time>}
                <span>{data.rows.length} {t("条规则")}</span>
              </div>}
              {summary && <p className="max-h-20 overflow-y-auto text-sm leading-5 font-normal wrap-anywhere">{summary}</p>}
              <Input aria-label={t("搜索设备")} placeholder={t("搜索设备") + " · VID:PID"}
                value={query} className="mt-1 w-full" onChange={e => { setQuery(e.target.value); setPage(0) }} />
            </Modal.Header>
            <Modal.Body key={current + ":" + term} className="grow">
              {error && <Feedback message={error} />}
              {!data && !error && <Spinner size="sm" />}
              {data && <ul className="divide-y divide-separator">
                  {matches.slice(start, start + size).map(row =>
                    <li key={row.id ?? row.product} className="flex min-h-12 min-w-0 items-center justify-between gap-3 py-2">
                      <div className="min-w-0">
                        <div className="text-sm font-medium wrap-anywhere">{row.name}</div>
                        <div className="mt-0.5 flex flex-wrap gap-x-2 text-xs text-muted">
                          <span dir="ltr" className="font-mono">{row.product}{row.release && " · " + row.release}</span>
                          {row.engine ?? (row.query ? t("厂商查询") : "HID")}
                          {row.issue && <span>#{row.issue}</span>}
                          {row.personal && <span>{t("个人规则")}</span>}
                        </div>
                      </div>
                      {row.id && <Switch aria-label={row.name} isSelected={row.enabled}
                        isDisabled={busy || demo || row.personal} onChange={enabled => void toggle(row.id!, enabled)}>
                        <Switch.Content><Switch.Control><Switch.Thumb /></Switch.Control></Switch.Content>
                      </Switch>}
                    </li>)}
                  {!matches.length && <li className="py-8 text-center text-sm text-muted">{t("未找到设备")}</li>}
              </ul>}
            </Modal.Body>
            {data && <Modal.Footer>
              <div className="flex w-full items-center justify-between">
                <span className="text-xs text-muted tabular-nums" dir="ltr">
                  {matches.length ? start + 1 : 0}–{Math.min(matches.length, start + size)} / {matches.length}
                </span>
                <div className="flex gap-2">
                  <Button isIconOnly size="sm" variant="secondary" aria-label={t("上一页")} isDisabled={!current} onPress={() => setPage(current - 1)}>
                    <ChevronLeft size={16} />
                  </Button>
                  <Button isIconOnly size="sm" variant="secondary" aria-label={t("下一页")} isDisabled={current >= last} onPress={() => setPage(current + 1)}>
                    <ChevronRight size={16} />
                  </Button>
                </div>
              </div>
            </Modal.Footer>}
          </Modal.Dialog>
        </Modal.Container>
      </Modal.Backdrop>
    </Modal>}
  </>
}
