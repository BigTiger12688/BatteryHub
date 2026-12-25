import { Button, Card, Radio, RadioGroup } from "@heroui/react"
import { Check, Monitor, Moon, Palette, Sun } from "lucide-react"
import type { CSSProperties } from "react"
import { t } from "./i18n"
import type { Settings, Snapshot } from "./model"
import { palettePatch, palettes, selectedPalette } from "./palettes"
import { useDarkMode } from "./useAppTheme"
import "./theme-picker.css"

const modes = [
  [null, "跟随系统", Monitor],
  [false, "浅色", Sun],
  [true, "深色", Moon],
] as const

const groups = [false, true].map(dark => ({
  dark,
  choices: palettes.filter(item => item.dark === dark),
}))

type Props = {
  snap: Snapshot
  change: (patch: Partial<Settings>) => void
}

export function AppearanceMode({ snap, change }: Props) {
  return (
    <div className="mode-buttons" role="group" aria-label={t("外观模式")}>
      {modes.map(([value, label, Icon]) => (
        <Button key={label} variant="ghost" size="sm" aria-pressed={snap.settings.dark === value}
          onPress={() => change({ dark: value })}>
          <Icon size={15} aria-hidden />
          {t(label)}
        </Button>
      ))}
    </div>
  )
}

export function ThemePicker({ snap, change }: Props) {
  const { settings, locale } = snap
  const dark = useDarkMode(settings.dark)
  const active = selectedPalette(settings, dark)
  const name = (item: typeof active) => locale.startsWith("zh") ? item.zh : item.name
  return (
    <Card className="theme-picker min-w-0 gap-5 p-5">
      <div className="flex flex-wrap items-center justify-between gap-x-4 gap-y-2">
        <Card.Title className="flex items-center gap-2">
          <Palette size={17} aria-hidden className="text-accent" />
          {t("主题配色")}
          <span className="text-xs font-normal text-muted">{palettes.length}</span>
        </Card.Title>
        <AppearanceMode snap={snap} change={change} />
      </div>
      <RadioGroup className="theme-choices" aria-label={t("主题配色")} orientation="horizontal"
        value={active.id} onChange={id => change(palettePatch(id, dark))}>
        {groups.map(group => {
          const chosen = selectedPalette(settings, group.dark)
          const Icon = group.dark ? Moon : Sun
          return (
            <div key={String(group.dark)} className="w-full min-w-0">
              <h3 className="mb-3 flex items-center gap-2 text-sm font-medium">
                <Icon size={15} aria-hidden />
                {t(group.dark ? "深色" : "浅色")}
                <span className="text-xs font-normal text-muted">{name(chosen)}</span>
              </h3>
              <div className="theme-swatches">
                {group.choices.map(item => (
                  <Radio key={item.id} value={item.id}>
                    <Radio.Content style={{
                      "--sample-bg": item.background,
                      "--sample-fg": item.foreground,
                      "--sample-accent": item.accent,
                    } as CSSProperties}>
                      <Radio.Control>
                        <Radio.Indicator>{item === active && <Check size={14} strokeWidth={3} />}</Radio.Indicator>
                      </Radio.Control>
                      <span title={item.name}>{name(item)}</span>
                    </Radio.Content>
                  </Radio>
                ))}
              </div>
            </div>
          )
        })}
      </RadioGroup>
      <Card.Description>{t("浅色和深色各记住一套配色。USB 抓包始终使用黑绿配色。")}</Card.Description>
    </Card>
  )
}
