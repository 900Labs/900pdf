import type { SettingKey } from '../../../domain/settings/contracts.js'

export {
  isSerializedSettingValue,
  isSettingKey,
  SETTING_KEYS,
  SETTING_KEY_LIST,
} from '../../../domain/settings/contracts.js'
export type { SettingKey } from '../../../domain/settings/contracts.js'

export interface ApiContractManifest {
  commandContractVersion: number
  pdfContractVersion: number
  runtimeProtocolVersion: number
}

export interface SettingsApiCommandMap {
  get_api_contract_manifest: {
    args: undefined
    result: ApiContractManifest
  }
  get_all_settings: {
    args: undefined
    result: Partial<Record<SettingKey, string>>
  }
  save_setting: {
    args: { key: SettingKey; value: string }
    result: void
  }
  get_setting: {
    args: { key: SettingKey }
    result: string | null
  }
  reset_settings: {
    args: undefined
    result: void
  }
}

export const SETTINGS_COMMANDS = [
  'get_api_contract_manifest',
  'get_all_settings',
  'save_setting',
  'get_setting',
  'reset_settings',
] as const satisfies readonly (keyof SettingsApiCommandMap)[]
