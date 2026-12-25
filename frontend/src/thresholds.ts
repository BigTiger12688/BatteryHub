import type { Device, Settings, Levels } from "./model"
import { t } from "./i18n"

export const stages = ["电量偏低", "电量不足", "即将耗尽"] as const

export function deviceLevels(d: Device, settings: Settings) {
  return d.pref.levels?.[0] ? d.pref.levels : settings.levels
}

export function warningLabel(percent: number, levels: Levels) {
  return t(stages[percent <= levels[2] ? 2 : percent <= levels[1] ? 1 : 0])
}
