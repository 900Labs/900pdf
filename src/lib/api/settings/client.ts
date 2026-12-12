import {
  parseAppSettings,
  parseSettingValue,
  resolveAppSettings,
  serializeSettingValue,
  type AppSettingValueMap,
  type AppSettings,
  type SettingKey,
} from '../../domain/settings/contracts.js'
import { createCommandHandler, type ApiCommandRunner } from '../protocol/client.js'

export interface SettingsApiClient {
  loadAllSettings(): Promise<AppSettings>
  getSetting<K extends SettingKey>(key: K): Promise<AppSettingValueMap[K] | null>
  saveSetting<K extends SettingKey>(key: K, value: AppSettingValueMap[K]): Promise<void>
  resetAllSettings(): Promise<void>
}

export function createSettingsApiClient(runner?: ApiCommandRunner): SettingsApiClient {
  const loadRawSettings = createCommandHandler('get_all_settings', () => undefined, runner)
  const readSetting = createCommandHandler('get_setting', (key: SettingKey) => ({ key }), runner)
  const writeSetting = createCommandHandler(
    'save_setting',
    (key: SettingKey, value: string) => ({ key, value }),
    runner
  )
  const resetSettings = createCommandHandler('reset_settings', () => undefined, runner)

  return {
    async loadAllSettings(): Promise<AppSettings> {
      const raw = await loadRawSettings()
      return resolveAppSettings(parseAppSettings(raw))
    },
    async getSetting<K extends SettingKey>(key: K): Promise<AppSettingValueMap[K] | null> {
      const raw = await readSetting(key)
      if (raw == null) {
        return null
      }

      return parseSettingValue(key, raw)
    },
    async saveSetting<K extends SettingKey>(key: K, value: AppSettingValueMap[K]): Promise<void> {
      const encoded = serializeSettingValue(key, value)
      await writeSetting(key, encoded)
    },
    resetAllSettings: resetSettings,
  }
}

const settingsApiClient = createSettingsApiClient()

export const { getSetting, loadAllSettings, resetAllSettings, saveSetting } = settingsApiClient
