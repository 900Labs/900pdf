import { describe, expect, expectTypeOf, it } from 'vitest'
import {
  isSettingKey,
  SETTING_KEYS,
  SETTING_KEY_LIST,
  SETTINGS_COMMANDS,
  type SettingsApiCommandMap,
} from './settings.js'

describe('api/contracts/commands/settings', () => {
  it('exports canonical settings command ordering', () => {
    expect(SETTINGS_COMMANDS).toEqual([
      'get_api_contract_manifest',
      'get_all_settings',
      'save_setting',
      'get_setting',
      'reset_settings',
    ])
    expect(new Set(SETTINGS_COMMANDS).size).toBe(SETTINGS_COMMANDS.length)
  })

  it('exports canonical setting keys and guards unknown keys', () => {
    expect(SETTING_KEY_LIST).toEqual(Object.values(SETTING_KEYS))
    expect(isSettingKey(SETTING_KEYS.THEME)).toBe(true)
    expect(isSettingKey('missing_setting')).toBe(false)
  })

  it('keeps settings command map request/response contracts aligned', () => {
    expectTypeOf<SettingsApiCommandMap['get_setting']['args']>().toEqualTypeOf<{
      key: (typeof SETTING_KEYS)[keyof typeof SETTING_KEYS]
    }>()
    expectTypeOf<SettingsApiCommandMap['get_setting']['result']>().toEqualTypeOf<string | null>()
    expectTypeOf<SettingsApiCommandMap['get_all_settings']['result']>().toEqualTypeOf<
      Partial<Record<(typeof SETTING_KEYS)[keyof typeof SETTING_KEYS], string>>
    >()
    expectTypeOf<SettingsApiCommandMap['save_setting']['result']>().toEqualTypeOf<void>()
    expectTypeOf<SettingsApiCommandMap['reset_settings']['result']>().toEqualTypeOf<void>()
  })
})
