import { describe, expect, it } from 'vitest'
import {
  DEFAULT_SETTINGS,
  isSerializedSettingValue,
  parseAppSettings,
  resolveAppSettings,
  SETTING_DESCRIPTOR_LIST,
  SETTING_KEYS,
  SETTING_KEY_LIST,
} from './contracts.js'

describe('domain/settings/contracts', () => {
  it('derives defaults and key ordering from the descriptor registry', () => {
    expect(SETTING_DESCRIPTOR_LIST.map(descriptor => descriptor.key)).toEqual(SETTING_KEY_LIST)
    expect(
      Object.fromEntries(
        SETTING_DESCRIPTOR_LIST.map(descriptor => [descriptor.property, descriptor.defaultValue])
      )
    ).toEqual(DEFAULT_SETTINGS)
  })

  it('parses valid raw settings and resolves missing values from descriptor defaults', () => {
    const settings = resolveAppSettings(
      parseAppSettings({
        [SETTING_KEYS.THEME]: 'dark',
        [SETTING_KEYS.LANGUAGE]: 'sw',
        [SETTING_KEYS.DEFAULT_ZOOM_MODE]: 'custom',
        [SETTING_KEYS.DEFAULT_ZOOM_LEVEL]: '2.5',
        [SETTING_KEYS.SIDEBAR_VISIBLE]: 'false',
        [SETTING_KEYS.SIDEBAR_WIDTH]: '320',
        [SETTING_KEYS.RECENT_FILES_MAX]: '12',
        [SETTING_KEYS.SCROLL_MODE]: 'single-page',
        [SETTING_KEYS.SHOW_PAGE_NUMBERS]: 'false',
        [SETTING_KEYS.SMOOTH_SCROLL]: 'false',
        [SETTING_KEYS.HIGH_QUALITY_RENDER]: 'true',
      })
    )

    expect(settings).toEqual({
      theme: 'dark',
      language: 'sw',
      defaultZoomMode: 'custom',
      defaultZoomLevel: 2.5,
      sidebarVisible: false,
      sidebarWidth: 320,
      recentFilesMax: 12,
      scrollMode: 'single-page',
      showPageNumbers: false,
      smoothScroll: false,
      highQualityRender: true,
    })
  })

  it('rejects invalid serialized values before they reach persistence', () => {
    expect(isSerializedSettingValue(SETTING_KEYS.THEME, 'system')).toBe(true)
    expect(isSerializedSettingValue(SETTING_KEYS.THEME, 'blue')).toBe(false)
    expect(isSerializedSettingValue(SETTING_KEYS.LANGUAGE, 'sv-SE')).toBe(false)
    expect(isSerializedSettingValue(SETTING_KEYS.DEFAULT_ZOOM_LEVEL, '0.05')).toBe(false)
    expect(isSerializedSettingValue(SETTING_KEYS.SIDEBAR_WIDTH, '120')).toBe(false)
    expect(isSerializedSettingValue(SETTING_KEYS.RECENT_FILES_MAX, '0')).toBe(false)
    expect(isSerializedSettingValue(SETTING_KEYS.SMOOTH_SCROLL, 'yes')).toBe(false)
  })
})
