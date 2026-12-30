import { Button } from "@heroui/react"
import { ExternalLink, Gamepad2, Puzzle } from "lucide-react"
import { t } from "./i18n"

type Props = {
  step: "xbox" | "install"
  optional: boolean
  busy: boolean
  onInstall: (step: Props["step"]) => void
}

export function GameBarSetup({step, optional, busy, onInstall}: Props) {
  const host = step === "xbox"
  const Icon = host ? Gamepad2 : Puzzle
  return <div className="game-inline game-downloads">
    <div className="game-setup-info" role="status" aria-atomic="true">
      <Icon size={18} aria-hidden />
      <div>
        <strong>{t(host ? "未检测到 Xbox Game Bar" : "安装 BatteryHub 电量小组件")}</strong>
        {optional && <span className="text-muted ms-2">{t("可选安装")}</span>}
        <p>{t(host ? "电量小组件需要微软的游戏栏才能运行。" : "在全屏游戏中显示设备电量和低电指示条。")}</p>
      </div>
    </div>
    <Button key={step} size="sm" variant={optional ? "outline" : "primary"} isDisabled={busy}
      onPress={() => onInstall(step)}>
      <span>{t(host ? "安装 Xbox Game Bar" : "从 Microsoft Store 安装")}</span>
      <ExternalLink size={14} aria-hidden />
    </Button>
  </div>
}
