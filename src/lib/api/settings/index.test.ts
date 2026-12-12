import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  DEFAULT_SETTINGS,
  SETTING_KEYS,
  createSettingsApiClient,
  getSetting,
  loadAllSettings,
  resetAllSettings,
  saveSetting,
} from './index.js'
import { invokeApiCommand } from '../protocol/invoke.js'
import type { ApiCommandRunner } from '../protocol/client.js'

vi.mock('../protocol/invoke.js', () => ({
  invokeApiCommand: vi.fn(),
}))

const mockedInvokeApiCommand = vi.mocked(invokeApiCommand)

describe('settings API wrappers', () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })

  it('builds settings command payloads through an injectable runner', async () => {
    const runner = vi.fn(async () => undefined) as ApiCommandRunner
    const client = createSettingsApiClient(runner)

    await client.saveSetting(SETTING_KEYS.SIDEBAR_VISIBLE, false)
    await client.getSetting(SETTING_KEYS.LANGUAGE)
    await client.resetAllSettings()

    expect(runner).toHaveBeenNthCalledWith(1, 'save_setting', {
      key: SETTING_KEYS.SIDEBAR_VISIBLE,
      value: 'false',
    })
    expect(runner).toHaveBeenNthCalledWith(2, 'get_setting', {
      key: SETTING_KEYS.LANGUAGE,
    })
    expect(runner).toHaveBeenNthCalledWith(3, 'reset_settings', undefined)
  })

  it('maps a full raw settings payload into typed app settings', async () => {
    mockedInvokeApiCommand.mockResolvedValueOnce({
      [SETTING_KEYS.THEME]: 'dark',
      [SETTING_KEYS.LANGUAGE]: 'fr',
      [SETTING_KEYS.DEFAULT_ZOOM_MODE]: 'fit-page',
      [SETTING_KEYS.DEFAULT_ZOOM_LEVEL]: '1.5',
      [SETTING_KEYS.SIDEBAR_VISIBLE]: 'false',
      [SETTING_KEYS.SIDEBAR_WIDTH]: '320',
      [SETTING_KEYS.RECENT_FILES_MAX]: '30',
      [SETTING_KEYS.SCROLL_MODE]: 'single-page',
      [SETTING_KEYS.SHOW_PAGE_NUMBERS]: 'false',
      [SETTING_KEYS.SMOOTH_SCROLL]: 'false',
      [SETTING_KEYS.HIGH_QUALITY_RENDER]: 'true',
    })

    const settings = await loadAllSettings()

    expect(settings).toEqual({
      theme: 'dark',
      language: 'fr',
      defaultZoomMode: 'fit-page',
      defaultZoomLevel: 1.5,
      sidebarVisible: false,
      sidebarWidth: 320,
      recentFilesMax: 30,
      scrollMode: 'single-page',
      showPageNumbers: false,
      smoothScroll: false,
      highQualityRender: true,
    })
    expect(mockedInvokeApiCommand).toHaveBeenCalledWith('get_all_settings')
  })

  it('falls back to defaults for missing or invalid values', async () => {
    mockedInvokeApiCommand.mockResolvedValueOnce({
      [SETTING_KEYS.LANGUAGE]: 'sv-SE',
      [SETTING_KEYS.DEFAULT_ZOOM_LEVEL]: 'not-a-number',
      [SETTING_KEYS.SIDEBAR_WIDTH]: '0',
      [SETTING_KEYS.RECENT_FILES_MAX]: '0',
    })

    const settings = await loadAllSettings()

    expect(settings).toEqual(DEFAULT_SETTINGS)
  })

  it('serializes values to strings when saving a setting', async () => {
    mockedInvokeApiCommand.mockResolvedValueOnce(undefined)

    await saveSetting(SETTING_KEYS.SIDEBAR_VISIBLE, false)

    expect(mockedInvokeApiCommand).toHaveBeenCalledWith('save_setting', {
      key: SETTING_KEYS.SIDEBAR_VISIBLE,
      value: 'false',
    })
  })

  it('throws when saving fails', async () => {
    mockedInvokeApiCommand.mockRejectedValueOnce(new Error('save failed'))

    await expect(saveSetting(SETTING_KEYS.SIDEBAR_VISIBLE, false)).rejects.toThrow('save failed')
  })

  it('returns typed read value in getSetting', async () => {
    mockedInvokeApiCommand.mockResolvedValueOnce('fit-width')

    const value = await getSetting(SETTING_KEYS.DEFAULT_ZOOM_MODE)

    expect(value).toBe('fit-width')
    expect(mockedInvokeApiCommand).toHaveBeenCalledWith('get_setting', {
      key: SETTING_KEYS.DEFAULT_ZOOM_MODE,
    })
  })

  it('returns null for missing values', async () => {
    mockedInvokeApiCommand.mockResolvedValueOnce(null)

    const value = await getSetting(SETTING_KEYS.LANGUAGE)

    expect(value).toBeNull()
  })

  it('returns null for invalid persisted values', async () => {
    mockedInvokeApiCommand.mockResolvedValueOnce('not-bool')

    const value = await getSetting(SETTING_KEYS.SIDEBAR_VISIBLE)

    expect(value).toBeNull()
  })

  it('calls reset command for resetAllSettings', async () => {
    mockedInvokeApiCommand.mockResolvedValueOnce(undefined)

    await resetAllSettings()

    expect(mockedInvokeApiCommand).toHaveBeenCalledWith('reset_settings')
  })
})
