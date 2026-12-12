import { describe, expect, it } from 'vitest'
import { SETTING_KEYS } from '../../../../contracts/commands/settings.js'
import { SETTINGS_COMMAND_SCHEMAS } from './settings.js'

describe('api/runtime-contracts/validation/command-schemas/settings', () => {
  it('validates setting values against the setting-specific serialized contract', () => {
    const schema = SETTINGS_COMMAND_SCHEMAS.save_setting

    expect(schema.args({ key: SETTING_KEYS.THEME, value: 'dark' })).toBe(true)
    expect(schema.args({ key: SETTING_KEYS.THEME, value: 'blue' })).toBe(false)
    expect(schema.args({ key: SETTING_KEYS.DEFAULT_ZOOM_LEVEL, value: '2.5' })).toBe(true)
    expect(schema.args({ key: SETTING_KEYS.DEFAULT_ZOOM_LEVEL, value: '0.05' })).toBe(false)
    expect(schema.args({ key: SETTING_KEYS.SIDEBAR_WIDTH, value: '320' })).toBe(true)
    expect(schema.args({ key: SETTING_KEYS.SIDEBAR_WIDTH, value: '120' })).toBe(false)
    expect(schema.args({ key: SETTING_KEYS.SMOOTH_SCROLL, value: 'false' })).toBe(true)
    expect(schema.args({ key: SETTING_KEYS.SMOOTH_SCROLL, value: 'yes' })).toBe(false)
  })
})
