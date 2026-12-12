import { describe, expect, it, vi } from 'vitest'
import type { AppSettings } from '../../domain/settings/contracts.js'
import { createStoreOperationFailure } from '../core/operation.js'
import { SETTINGS_INIT_PHASES, runSettingsInitWorkflow } from './init-workflow.js'

function defaultSettings(): AppSettings {
  return {
    theme: 'system',
    language: 'fr',
    defaultZoomMode: 'fit-width',
    defaultZoomLevel: 1,
    sidebarVisible: true,
    sidebarWidth: 260,
    recentFilesMax: 20,
    scrollMode: 'continuous',
    showPageNumbers: true,
    smoothScroll: true,
    highQualityRender: false,
  }
}

describe('settings init workflow', () => {
  it('runs initialization phases in order and reports completed phases', async () => {
    const calls: string[] = []
    const settings = defaultSettings()
    const loadSettings = vi.fn(async () => ({ ok: true as const, value: settings }))
    const applyLoadedSettings = vi.fn((loadedSettings: AppSettings) => {
      calls.push(`apply:${loadedSettings.language}`)
    })
    const syncSystemThemeListener = vi.fn(() => {
      calls.push('sync-theme-listener')
    })
    const applyTheme = vi.fn(() => {
      calls.push('apply-theme')
    })
    const readLanguage = vi.fn(() => {
      calls.push('read-language')
      return settings.language
    })
    const initLanguage = vi.fn(async (language: AppSettings['language']) => {
      calls.push(`init-language:${language}`)
      return { ok: true as const, value: undefined }
    })

    const result = await runSettingsInitWorkflow({
      loadSettings,
      applyLoadedSettings,
      syncSystemThemeListener,
      applyTheme,
      readLanguage,
      initLanguage,
    })

    expect(result).toEqual({ ok: true, value: SETTINGS_INIT_PHASES })
    expect(calls).toEqual([
      'apply:fr',
      'sync-theme-listener',
      'apply-theme',
      'read-language',
      'init-language:fr',
    ])
  })

  it('stops before side effects when settings loading fails', async () => {
    const failure = createStoreOperationFailure('load failed', {
      code: 'SettingsOperationFailed',
    })
    const loadSettings = vi.fn(async () => ({ ok: false as const, error: failure }))
    const applyLoadedSettings = vi.fn()
    const syncSystemThemeListener = vi.fn()
    const applyTheme = vi.fn()
    const readLanguage = vi.fn(() => 'en' as const)
    const initLanguage = vi.fn(async () => ({ ok: true as const, value: undefined }))

    const result = await runSettingsInitWorkflow({
      loadSettings,
      applyLoadedSettings,
      syncSystemThemeListener,
      applyTheme,
      readLanguage,
      initLanguage,
    })

    expect(result).toEqual({ ok: false, error: failure })
    expect(applyLoadedSettings).not.toHaveBeenCalled()
    expect(syncSystemThemeListener).not.toHaveBeenCalled()
    expect(applyTheme).not.toHaveBeenCalled()
    expect(readLanguage).not.toHaveBeenCalled()
    expect(initLanguage).not.toHaveBeenCalled()
  })

  it('converts synchronous setup failures into init result failures', async () => {
    const settings = defaultSettings()
    const loadSettings = vi.fn(async () => ({ ok: true as const, value: settings }))
    const applyLoadedSettings = vi.fn()
    const syncSystemThemeListener = vi.fn(() => {
      throw new Error('matchMedia failed')
    })
    const applyTheme = vi.fn()
    const readLanguage = vi.fn(() => 'en' as const)
    const initLanguage = vi.fn(async () => ({ ok: true as const, value: undefined }))

    const result = await runSettingsInitWorkflow({
      loadSettings,
      applyLoadedSettings,
      syncSystemThemeListener,
      applyTheme,
      readLanguage,
      initLanguage,
    })

    expect(result.ok).toBe(false)
    if (result.ok) return

    expect(result.error).toMatchObject({
      code: 'SettingsOperationFailed',
      message: 'Settings initialization failed during syncSystemThemeListener: matchMedia failed',
      details: { phase: 'syncSystemThemeListener' },
    })
    expect(applyLoadedSettings).toHaveBeenCalledWith(settings)
    expect(applyTheme).not.toHaveBeenCalled()
    expect(readLanguage).not.toHaveBeenCalled()
    expect(initLanguage).not.toHaveBeenCalled()
  })

  it('converts rejected language initialization into init result failures', async () => {
    const settings = defaultSettings()
    const loadSettings = vi.fn(async () => ({ ok: true as const, value: settings }))
    const applyLoadedSettings = vi.fn()
    const syncSystemThemeListener = vi.fn()
    const applyTheme = vi.fn()
    const readLanguage = vi.fn(() => 'en' as const)
    const initLanguage = vi.fn(async () => {
      throw new Error('language init rejected')
    })

    const result = await runSettingsInitWorkflow({
      loadSettings,
      applyLoadedSettings,
      syncSystemThemeListener,
      applyTheme,
      readLanguage,
      initLanguage,
    })

    expect(result.ok).toBe(false)
    if (result.ok) return

    expect(result.error).toMatchObject({
      code: 'SettingsOperationFailed',
      message: 'Settings initialization failed during initI18n: language init rejected',
      details: { phase: 'initI18n' },
    })
  })
})
