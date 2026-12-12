import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { initI18n, setLocale } from '$lib/i18n/index.js'
import { loadAllSettings, resetAllSettings, saveSetting } from '$lib/api/settings/index.js'
import { createSettingsStore } from './index.js'

vi.mock('$lib/api/settings/index.js', () => ({
  SETTING_KEYS: {
    THEME: 'theme',
    LANGUAGE: 'language',
    DEFAULT_ZOOM_MODE: 'default_zoom_mode',
    DEFAULT_ZOOM_LEVEL: 'default_zoom_level',
    SIDEBAR_VISIBLE: 'sidebar_visible',
    SIDEBAR_WIDTH: 'sidebar_width',
    RECENT_FILES_MAX: 'recent_files_max',
    SCROLL_MODE: 'scroll_mode',
    SHOW_PAGE_NUMBERS: 'show_page_numbers',
    SMOOTH_SCROLL: 'smooth_scroll',
    HIGH_QUALITY_RENDER: 'high_quality_render',
  },
  loadAllSettings: vi.fn(),
  saveSetting: vi.fn(),
  resetAllSettings: vi.fn(),
}))

vi.mock('$lib/i18n/index.js', () => ({
  initI18n: vi.fn(),
  setLocale: vi.fn(),
}))

const mockedLoadAllSettings = vi.mocked(loadAllSettings)
const mockedSaveSetting = vi.mocked(saveSetting)
const mockedResetAllSettings = vi.mocked(resetAllSettings)
const mockedInitI18n = vi.mocked(initI18n)
const mockedSetLocale = vi.mocked(setLocale)

let browserThemeMedia: {
  matches: boolean
  addEventListener: ReturnType<typeof vi.fn>
  removeEventListener: ReturnType<typeof vi.fn>
} | null = null

function stubSvelteRunes(): void {
  vi.stubGlobal('$state', <T>(value: T) => value)
  vi.stubGlobal('$derived', <T>(value: T) => value)
}

function stubBrowserThemeGlobals(): void {
  const media = {
    matches: false,
    addEventListener: vi.fn(),
    removeEventListener: vi.fn(),
  }
  browserThemeMedia = media

  vi.stubGlobal('window', {
    matchMedia: vi.fn(() => media),
  })

  vi.stubGlobal('document', {
    documentElement: {
      setAttribute: vi.fn(),
    },
  })
}

function loadSettingsModule() {
  vi.resetModules()
  stubSvelteRunes()
  stubBrowserThemeGlobals()
  return import('./index.js')
}

function defaultSettings() {
  return {
    theme: 'system' as const,
    language: 'en' as const,
    defaultZoomMode: 'fit-width' as const,
    defaultZoomLevel: 1,
    sidebarVisible: true,
    sidebarWidth: 260,
    recentFilesMax: 20,
    scrollMode: 'continuous' as const,
    showPageNumbers: true,
    smoothScroll: true,
    highQualityRender: false,
  }
}

beforeEach(() => {
  vi.clearAllMocks()
  browserThemeMedia = null
  mockedLoadAllSettings.mockResolvedValue(defaultSettings())
  mockedSaveSetting.mockResolvedValue(undefined)
  mockedResetAllSettings.mockResolvedValue(undefined)
  mockedInitI18n.mockResolvedValue({ ok: true, value: undefined })
  mockedSetLocale.mockResolvedValue({ ok: true, value: undefined })
})

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('settingsStore', () => {
  it('creates isolated settings store instances through the domain entry point', () => {
    stubSvelteRunes()

    const store = createSettingsStore()

    expect(store.loaded).toBe(false)
    expect(store.theme).toBe('system')
    expect(store.defaultZoomMode).toBe('fit-width')
  })

  it('uses the shared singleton lifecycle for default settings stores', async () => {
    const { SettingsStore, ensureDefaultSettingsStore, resetDefaultSettingsStore, settingsStore } =
      await loadSettingsModule()

    const first = ensureDefaultSettingsStore()

    expect(ensureDefaultSettingsStore()).toBe(first)
    expect(first).toBeInstanceOf(SettingsStore)

    settingsStore.theme = 'dark'
    expect(first.theme).toBe('dark')

    resetDefaultSettingsStore()
    const second = ensureDefaultSettingsStore()

    expect(second).toBeInstanceOf(SettingsStore)
    expect(second).not.toBe(first)

    settingsStore.theme = 'light'
    expect(second.theme).toBe('light')
    expect(first.theme).toBe('dark')
  })

  it('detaches the default system theme listener when the singleton resets', async () => {
    const { ensureDefaultSettingsStore, resetDefaultSettingsStore } = await loadSettingsModule()
    const first = ensureDefaultSettingsStore()

    await first.init()

    const firstMedia = browserThemeMedia
    expect(firstMedia?.addEventListener).toHaveBeenCalledTimes(1)

    resetDefaultSettingsStore()

    expect(firstMedia?.removeEventListener).toHaveBeenCalledTimes(1)
    expect(firstMedia?.removeEventListener).toHaveBeenCalledWith('change', expect.any(Function))
  })

  it('initializes through the public throwing API', async () => {
    const { settingsStore } = await loadSettingsModule()

    await expect(settingsStore.init()).resolves.toBeUndefined()

    expect(settingsStore.loaded).toBe(true)
    expect(settingsStore.lastError).toBeNull()
    expect(mockedLoadAllSettings).toHaveBeenCalledTimes(1)
    expect(mockedInitI18n).toHaveBeenCalledWith('en')
  })

  it('normalizes i18n init failures through the public throwing API', async () => {
    mockedInitI18n.mockResolvedValueOnce({
      ok: false,
      error: {
        code: 'locale_load_failed',
        message: 'i18n failed',
        cause: new Error('i18n failed'),
      },
    })

    const { settingsStore } = await loadSettingsModule()

    await expect(settingsStore.init()).rejects.toMatchObject({
      name: 'StoreOperationException',
      code: 'I18nInitFailed',
      message: 'i18n failed',
    })

    expect(settingsStore.loaded).toBe(false)
    expect(settingsStore.lastError).toContain('i18n failed')
  })

  it('normalizes synchronous setup failures through the public throwing API', async () => {
    const { settingsStore } = await loadSettingsModule()

    vi.stubGlobal('window', {
      matchMedia: vi.fn(() => {
        throw new Error('matchMedia failed')
      }),
    })

    await expect(settingsStore.init()).rejects.toMatchObject({
      name: 'StoreOperationException',
      code: 'SettingsOperationFailed',
      message: 'Settings initialization failed during syncSystemThemeListener: matchMedia failed',
    })

    expect(settingsStore.loaded).toBe(false)
    expect(settingsStore.lastError).toContain('syncSystemThemeListener')
    expect(settingsStore.lastFailureContext?.primary.details).toMatchObject({
      phase: 'syncSystemThemeListener',
    })
  })

  it('applies and persists language changes through SettingsStore', async () => {
    const { settingsStore } = await loadSettingsModule()

    await settingsStore.setLanguage('fr')

    expect(settingsStore.language).toBe('fr')
    expect(mockedSetLocale).toHaveBeenCalledWith('fr')
    expect(mockedSaveSetting).toHaveBeenCalledWith('language', 'fr')
    expect(settingsStore.lastFailureContext).toBeNull()
    expect(settingsStore.lastError).toBeNull()
  })

  it('preserves primary and rollback failure context for language writes', async () => {
    mockedSaveSetting.mockRejectedValueOnce(new Error('persist failed'))
    mockedSetLocale.mockResolvedValueOnce({ ok: true, value: undefined }).mockResolvedValueOnce({
      ok: false,
      error: {
        code: 'locale_load_failed',
        message: 'rollback failed',
        cause: new Error('rollback failed'),
      },
    })

    const { settingsStore } = await loadSettingsModule()

    await expect(settingsStore.setLanguage('fr')).rejects.toMatchObject({
      name: 'StoreOperationException',
      code: 'SettingsOperationFailed',
      message: 'persist failed',
    })

    expect(settingsStore.language).toBe('en')
    expect(mockedSetLocale).toHaveBeenNthCalledWith(1, 'fr')
    expect(mockedSetLocale).toHaveBeenNthCalledWith(2, 'en')
    expect(settingsStore.lastFailureContext?.primary.message).toBe('persist failed')
    expect(settingsStore.lastFailureContext?.rollback?.message).toBe('rollback failed')
    expect(settingsStore.lastError).toContain('persist failed')
    expect(settingsStore.lastError).toContain('rollback failed')
  })

  it('normalizes persisted setting failures to StoreOperationException', async () => {
    mockedSaveSetting.mockRejectedValueOnce(new Error('persist failed'))

    const { settingsStore } = await loadSettingsModule()

    await expect(settingsStore.setTheme('dark')).rejects.toMatchObject({
      name: 'StoreOperationException',
      code: 'SettingsOperationFailed',
      message: 'persist failed',
    })

    expect(settingsStore.theme).toBe('system')
    expect(settingsStore.lastFailureContext?.primary.code).toBe('SettingsOperationFailed')
    expect(settingsStore.lastFailureContext?.primary.message).toBe('persist failed')
  })

  it('normalizes reset failures to StoreOperationException', async () => {
    mockedResetAllSettings.mockRejectedValueOnce(new Error('reset failed'))

    const { settingsStore } = await loadSettingsModule()

    await expect(settingsStore.resetAll()).rejects.toMatchObject({
      name: 'StoreOperationException',
      code: 'SettingsOperationFailed',
      message: 'reset failed',
    })

    expect(settingsStore.lastFailureContext?.primary.code).toBe('SettingsOperationFailed')
    expect(settingsStore.lastError).toBe('reset failed')
  })
})
