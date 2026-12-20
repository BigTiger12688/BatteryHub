import { useEffect, useState } from "react"
import { Button, Card, Input } from "@heroui/react"
import { KeyRound } from "lucide-react"
import { call } from "./model"

export type Service = {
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
  const [baseUrl, base] = useState("https://api.openai.com/v1")
  const [model, select] = useState("")
  const [apiKey, key] = useState("")
  const [saved, store] = useState<Service>()
  const [busy, work] = useState("")
  const [message, tell] = useState("")
  const blocked = !!busy || demo
  function fill(s: Service) {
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
        .catch((e) => tell(String(e)))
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
        action === "clear" ? {} : { baseUrl: baseUrl.trim(), model: model.trim(), apiKey: apiKey.trim() },
      )
      if (action !== "test") {
        fill(s)
        changed?.(s)
      }
      tell(
        action === "test"
          ? "连接成功。需要使用这组配置时，请点保存。"
          : action === "save"
            ? "已保存在这台电脑。"
            : "已清除本机的模型配置和密钥。",
      )
    } catch (e) {
      tell(String(e))
    } finally {
      work("")
    }
  }
  const kept = saved?.hasKey && saved.baseUrl === baseUrl.trim()
  return (
    <Card className="bh-panel ai-form">
      <div className="bh-title">
        <KeyRound size={18} />
        <h2>内置 AI</h2>
      </div>
      <p>
        仅在你主动分析设备时使用。选择支持工具调用的 OpenAI Chat Completions 兼容服务，使用自己的 API
        Key。使用外部客户端可跳过这一步。
      </p>
      <label>
        API 地址
        <Input
          type="url"
          aria-label="API 地址"
          disabled={blocked}
          value={baseUrl}
          onChange={(e) => base(e.target.value)}
          placeholder="https://api.openai.com/v1"
          autoComplete="off"
        />
      </label>
      <label>
        模型名称
        <Input
          aria-label="模型名称"
          disabled={blocked}
          value={model}
          onChange={(e) => select(e.target.value)}
          placeholder="填写服务商提供的模型 ID"
          autoComplete="off"
        />
      </label>
      <label>
        API Key
        <Input
          aria-label="API Key"
          type="password"
          autoComplete="new-password"
          disabled={blocked}
          value={apiKey}
          onChange={(e) => key(e.target.value)}
          placeholder={kept ? "已加密保存，留空沿用当前密钥" : "仅本机回环服务可留空"}
        />
      </label>
      <p>密钥由 Windows 当前用户加密保存。测试连接会发送一条简短请求，服务商可能计费。保存时不会联网。</p>
      <div className="bh-bar">
        <Button
          size="sm"
          isDisabled={blocked || !model.trim() || !baseUrl.trim()}
          onPress={() => void run("save")}
        >
          保存
        </Button>
        {busy === "test" ? (
          <Button size="sm" variant="secondary" onPress={() => void service("cancel")}>
            停止测试
          </Button>
        ) : (
          <Button
            variant="secondary"
            size="sm"
            isDisabled={blocked || !model.trim() || !baseUrl.trim()}
            onPress={() => void run("test")}
          >
            测试连接
          </Button>
        )}
        <Button
          className="ml-auto"
          size="sm"
          variant="ghost"
          isDisabled={blocked || !saved?.model}
          onPress={() => void run("clear")}
        >
          清除配置
        </Button>
      </div>
      {(message || demo) && (
        <p role="status">{demo ? "演示模式不读写密钥，也不会连接模型。" : message}</p>
      )}
    </Card>
  )
}
