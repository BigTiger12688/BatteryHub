import { Feedback } from "./Feedback"
import { useEffect, useState } from "react"
import { Button, Card, Input, Label, ListBox, Select } from "@heroui/react"
import { KeyRound } from "lucide-react"
import { call } from "./model"
import { localizeMessage, t } from "./i18n"

const formats = {
  chatCompletions: { name: "OpenAI Chat Completions", url: "https://api.openai.com/v1" },
  responses: { name: "OpenAI Responses", url: "https://api.openai.com/v1" },
  anthropic: { name: "Anthropic Messages", url: "https://api.anthropic.com/v1" },
  gemini: { name: "Gemini generateContent", url: "https://generativelanguage.googleapis.com/v1beta" },
} as const
type Format = keyof typeof formats
export function formatName(format: Format) {
  return formats[format]?.name ?? formats.chatCompletions.name
}
export type Service = {
  format: Format
  baseUrl: string
  model: string
  hasKey: boolean
  running: boolean
  requests: number
  toolCalls: number
  totalTokens: number
}
export function service(action: string, data: unknown = {}) {
  return call<Service>("assistant", { scope: "model", action, data })
}

export function AISettings({ demo, changed }: { demo: boolean; changed?: (s: Service) => void }) {
  const [format, setFormat] = useState<Format>("chatCompletions")
  const [baseUrl, base] = useState<string>(formats.chatCompletions.url)
  const [model, select] = useState("")
  const [apiKey, key] = useState("")
  const [saved, store] = useState<Service>()
  const [busy, work] = useState("")
  const [message, tell] = useState("")
  const blocked = !!busy || demo
  function fill(s: Service) {
    setFormat(s.format ?? "chatCompletions")
    base(s.baseUrl)
    select(s.model)
    store(s)
    key("")
  }
  useEffect(() => {
    let stopped = false
    if (!demo) {
      work("get")
      void service("get")
        .then((s) => {
          if (!stopped) fill(s)
        })
        .catch((e) => {
          if (!stopped) tell(localizeMessage(e))
        })
        .finally(() => work(""))
    }
    return () => {
      stopped = true
    }
  }, [demo])
  async function run(action: "test" | "save" | "clear") {
    work(action)
    tell("")
    try {
      const s = await service(
        action,
        action === "clear" ? {} : { format, baseUrl: baseUrl.trim(), model: model.trim(), apiKey: apiKey.trim() },
      )
      if (action !== "test") {
        fill(s)
        changed?.(s)
      }
      tell(
        action === "test"
          ? t("连接成功。需要使用这组配置时，请点保存。")
          : action === "save"
            ? t("已保存在这台电脑。")
            : t("已清除本机的模型配置和密钥。"),
      )
    } catch (e) {
      tell(localizeMessage(e))
    } finally {
      work("")
    }
  }
  const kept = saved?.hasKey && saved.format === format && saved.baseUrl === baseUrl.trim()
  return (
    <Card className="bh-panel ai-form">
      <div className="bh-title">
        <KeyRound size={18} />
        <h2>{t("内置 AI")}</h2>
      </div>
      <p>{t("请选择支持工具调用的模型。使用自己的 AI 客户端时可跳过此设置。")}</p>
      <Select
        aria-label={t("API 格式")}
        className="w-full min-w-0"
        value={format}
        isDisabled={blocked}
        onChange={(id) => {
          if (typeof id !== "string" || !Object.hasOwn(formats, id) || id === format) return
          const next = id as Format
          // Credentials and model IDs belong to the selected service.
          setFormat(next)
          base(saved?.format === next ? saved.baseUrl : formats[next].url)
          select(saved?.format === next ? saved.model : "")
          key("")
          tell("")
        }}
      >
        <Label>{t("API 格式")}</Label>
        <Select.Trigger className="w-full">
          <Select.Value />
          <Select.Indicator />
        </Select.Trigger>
        <Select.Popover>
          <ListBox>
            {Object.entries(formats).map(([id, {name}]) => (
              <ListBox.Item id={id} key={id} textValue={name}>
                {name}
                <ListBox.ItemIndicator />
              </ListBox.Item>
            ))}
          </ListBox>
        </Select.Popover>
      </Select>
      <label>
        {t("API 地址")}
        <Input
          type="url"
          aria-label={t("API 地址")}
          disabled={blocked}
          value={baseUrl}
          onChange={(e) => {
            base(e.target.value)
            key("")
            tell("")
          }}
          placeholder={formats[format].url}
          autoComplete="off"
        />
      </label>
      <label>
        {t("模型名称")}
        <Input
          aria-label={t("模型名称")}
          disabled={blocked}
          value={model}
          onChange={(e) => select(e.target.value)}
          placeholder={t("填写服务商提供的模型 ID")}
          autoComplete="off"
        />
      </label>
      <label>
        {t("API Key")}
        <Input
          aria-label={t("API Key")}
          type="password"
          autoComplete="new-password"
          disabled={blocked}
          value={apiKey}
          onChange={(e) => key(e.target.value)}
          placeholder={kept ? t("已加密保存，留空沿用当前密钥") : t("仅本机回环服务可留空")}
        />
      </label>
      <p>
        {t("密钥由 Windows 当前用户加密保存。测试连接会发送一条简短请求，服务商可能计费。保存时不会联网。")}
      </p>
      <div className="bh-bar">
        <Button
          size="sm"
          isDisabled={blocked || !model.trim() || !baseUrl.trim()}
          onPress={() => void run("save")}
        >
          {t("保存")}
        </Button>
        {busy === "test" ? (
          <Button
            size="sm"
            variant="secondary"
            onPress={() => void service("cancel").catch((e) => tell(localizeMessage(e)))}
          >
            {t("停止测试")}
          </Button>
        ) : (
          <Button
            variant="secondary"
            size="sm"
            isDisabled={blocked || !model.trim() || !baseUrl.trim()}
            onPress={() => void run("test")}
          >
            {t("测试连接")}
          </Button>
        )}
        <Button
          className="ml-auto"
          size="sm"
          variant="ghost"
          isDisabled={blocked || !saved?.model}
          onPress={() => void run("clear")}
        >
          {t("清除配置")}
        </Button>
      </div>
      {demo ? <p>{t("演示模式不读写密钥，也不会连接模型。")}</p> : <Feedback message={message} />}
    </Card>
  )
}
