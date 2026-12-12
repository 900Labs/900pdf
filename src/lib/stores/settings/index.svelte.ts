/*
  Settings store entrypoint: owns SettingsStore, createSettingsStore,
  default lifecycle helpers, resetDefaultSettingsStore, and the settingsStore singleton.
*/

import { loadAllSettings, resetAllSettings, saveSetting } from '$lib/api/settings/index.js'
import {
  DEFAULT_SETTINGS,
  SETTING_KEYS,
  SETTING_KEY_LIST,
  SETTING_STATE_PROPERTY_BY_KEY,
  type AppSettingValue,
  type AppSettings,
  type SettingKey,
  type SettingStateProperty,
} from '../../domain/settings/contracts.js'
import type { RegisteredLocaleCode } from '$lib/i18n/contracts/locales.js'
import { initI18n, setLocale } from '$lib/i18n/index.js'
import {
  createStoreOperationFailure,
  normalizeStoreOperationFailure,
  type OperationResult,
  type StoreOperationFailure,
  type StoreOperationFailureCode,
  toErrorMessage,
} from '../core/operation.js'
import {
  createStoreOperationException,
  requireOperationValue,
  toStoreOperationException,
} from '../core/operation-exceptions.js'
import { runOperationWithUIResult } from '../core/operation-ui.js'
import { createSingletonLifecycle } from '../core/singleton.js'
import {
  applyThemeToDocument,
  attachSystemThemeListener,
  detachSystemThemeListener,
  resolveEffectiveTheme,
} from './theme-sync.js'
import {
  runSettingsLanguageTransaction,
  type SettingsRollbackFailureContext,
} from './language-transaction.js'
import {
  runSettingsInitWorkflow,
  SETTINGS_INIT_PHASES,
  type SettingsInitResult,
} from './init-workflow.js'

export type { SettingsInitPhase } from './init-workflow.js'
export type { SettingsRollbackFailureContext } from './language-transaction.js'

interface PersistedSettingDescriptor<K extends SettingKey> {
  readonly key: K
  readonly read: () => AppSettingValue<K>
  readonly write: (value: AppSettingValue<K>) => void
}

interface PersistedSettingSideEffects<K extends SettingKey> {
  readonly afterStateApplied?: (value: AppSettingValue<K>) => void
  readonly afterStateRolledBack?: (previous: AppSettingValue<K>) => void
}

interface PersistedSettingWriteOptions<K extends SettingKey> {
  readonly toPersistedValue?: (value: AppSettingValue<K>) => AppSettingValue<K>
  readonly sideEffects?: PersistedSettingSideEffects<K>
}

type PersistedSettingKey =
  | typeof SETTING_KEYS.THEME
  | typeof SETTING_KEYS.DEFAULT_ZOOM_MODE
  | typeof SETTING_KEYS.DEFAULT_ZOOM_LEVEL
  | typeof SETTING_KEYS.SIDEBAR_VISIBLE
  | typeof SETTING_KEYS.SIDEBAR_WIDTH
  | typeof SETTING_KEYS.SCROLL_MODE
  | typeof SETTING_KEYS.SHOW_PAGE_NUMBERS
  | typeof SETTING_KEYS.HIGH_QUALITY_RENDER

type PersistedSettingStateProperty<K extends PersistedSettingKey> = SettingStateProperty<K>

export class SettingsStore {
  loaded = $state(false)
  lastError = $state<string | null>(null)
  lastFailureContext = $state<SettingsRollbackFailureContext | null>(null)

  private initPromise: Promise<SettingsInitResult> | null = null
  private systemThemeListenerHandle: {
    readonly media: MediaQueryList
    readonly listener: (event: MediaQueryListEvent) => void
  } | null = null

  theme = $state<AppSettings['theme']>(DEFAULT_SETTINGS.theme)
  systemPrefersDark = $state<boolean>(false)
  language = $state<RegisteredLocaleCode>(DEFAULT_SETTINGS.language)
  defaultZoomMode = $state<AppSettings['defaultZoomMode']>(DEFAULT_SETTINGS.defaultZoomMode)
  defaultZoomLevel = $state<number>(DEFAULT_SETTINGS.defaultZoomLevel)
  sidebarVisible = $state<boolean>(DEFAULT_SETTINGS.sidebarVisible)
  sidebarWidth = $state<number>(DEFAULT_SETTINGS.sidebarWidth)
  recentFilesMax = $state<number>(DEFAULT_SETTINGS.recentFilesMax)
  scrollMode = $state<AppSettings['scrollMode']>(DEFAULT_SETTINGS.scrollMode)
  showPageNumbers = $state<boolean>(DEFAULT_SETTINGS.showPageNumbers)
  smoothScroll = $state<boolean>(DEFAULT_SETTINGS.smoothScroll)
  highQualityRender = $state<boolean>(DEFAULT_SETTINGS.highQualityRender)

  effectiveTheme = $derived<'light' | 'dark'>(
    resolveEffectiveTheme(this.theme, this.systemPrefersDark)
  )

  private readonly persistedSettings = {
    theme: this.createStatePersistedSetting(SETTING_KEYS.THEME),
    defaultZoomMode: this.createStatePersistedSetting(SETTING_KEYS.DEFAULT_ZOOM_MODE),
    defaultZoomLevel: this.createStatePersistedSetting(SETTING_KEYS.DEFAULT_ZOOM_LEVEL),
    sidebarVisible: this.createStatePersistedSetting(SETTING_KEYS.SIDEBAR_VISIBLE),
    sidebarWidth: this.createStatePersistedSetting(SETTING_KEYS.SIDEBAR_WIDTH),
    scrollMode: this.createStatePersistedSetting(SETTING_KEYS.SCROLL_MODE),
    showPageNumbers: this.createStatePersistedSetting(SETTING_KEYS.SHOW_PAGE_NUMBERS),
    highQualityRender: this.createStatePersistedSetting(SETTING_KEYS.HIGH_QUALITY_RENDER),
  }

  private readSettingState<K extends SettingKey>(key: K): AppSettingValue<K> {
    const property = SETTING_STATE_PROPERTY_BY_KEY[key]
    return this[property] as unknown as AppSettingValue<K>
  }

  private writeSettingState<K extends SettingKey>(key: K, value: AppSettingValue<K>): void {
    const property = SETTING_STATE_PROPERTY_BY_KEY[key] as SettingStateProperty<K>
    ;(this as unknown as Record<SettingStateProperty<K>, AppSettingValue<K>>)[property] = value
  }

  private createStatePersistedSetting<K extends PersistedSettingKey>(
    key: K
  ): PersistedSettingDescriptor<K> {
    return {
      key,
      read: () => this.readSettingState(key),
      write: value => this.writeSettingState(key, value),
    }
  }

  async init(): Promise<void> {
    const result = await this.runInitWithResult()
    requireOperationValue(result)
  }

  private async runInitWithResult(): Promise<SettingsInitResult> {
    if (this.loaded) {
      return { ok: true, value: SETTINGS_INIT_PHASES }
    }

    if (this.initPromise) {
      return this.initPromise
    }

    this.initPromise = this.runInitPhases()
    try {
      return await this.initPromise
    } finally {
      this.initPromise = null
    }
  }

  private async runInitPhases(): Promise<SettingsInitResult> {
    const result = await runSettingsInitWorkflow({
      loadSettings: () =>
        runOperationWithUIResult(() => loadAllSettings(), {
          errorLabel: '[settingsStore] Failed to load settings:',
          setLastError: next => {
            this.lastError = next
          },
        }),
      applyLoadedSettings: settings => this.applyLoadedSettings(settings),
      syncSystemThemeListener: () => this.ensureSystemThemeListener(),
      applyTheme: () => this.applyTheme(this.theme),
      readLanguage: () => this.language,
      initLanguage: language => this.initLanguage(language),
    })

    this.loaded = result.ok
    if (!result.ok) {
      this.recordFailure(result.error)
      return result
    }

    this.clearFailureState()
    return result
  }

  private async initLanguage(language: RegisteredLocaleCode): Promise<OperationResult<void>> {
    const initResult = await initI18n(language)
    if (!initResult.ok) {
      return {
        ok: false,
        error: createStoreOperationFailure(initResult.error.message, {
          code: 'I18nInitFailed',
          cause: initResult.error.cause ?? initResult.error.message,
        }),
      }
    }

    return { ok: true, value: undefined }
  }

  private applyLoadedSettings(settings: AppSettings): void {
    for (const key of SETTING_KEY_LIST) {
      const property = SETTING_STATE_PROPERTY_BY_KEY[key]
      this.writeSettingState(key, settings[property] as AppSettingValue<typeof key>)
    }
  }

  private ensureSystemThemeListener(): void {
    const handle = attachSystemThemeListener(prefersDark => {
      this.systemPrefersDark = prefersDark
      if (this.theme === 'system') {
        this.applyTheme('system')
      }
    })
    if (!handle) {
      return
    }

    this.systemPrefersDark = handle.media.matches

    if (this.systemThemeListenerHandle?.media === handle.media) {
      detachSystemThemeListener(handle)
      return
    }

    this.removeSystemThemeListener()
    this.systemThemeListenerHandle = handle
  }

  private removeSystemThemeListener(): void {
    detachSystemThemeListener(this.systemThemeListenerHandle)
    this.systemThemeListenerHandle = null
  }

  dispose(): void {
    this.initPromise = null
    this.removeSystemThemeListener()
  }

  private applyTheme(theme: AppSettings['theme']): void {
    applyThemeToDocument(theme, this.systemPrefersDark)
  }

  private normalizeOperationError(
    error: unknown,
    code: StoreOperationFailureCode = 'SettingsOperationFailed'
  ): StoreOperationFailure {
    const normalized = normalizeStoreOperationFailure(error)
    if (normalized.code === 'StoreOperationFailed' && code !== 'StoreOperationFailed') {
      return {
        ...normalized,
        code,
        message: toErrorMessage(error),
      }
    }

    return normalized
  }

  private clearFailureState(): void {
    this.lastError = null
    this.lastFailureContext = null
  }

  private recordFailure(primary: StoreOperationFailure, rollback?: StoreOperationFailure): void {
    this.lastFailureContext = { primary, rollback }
    this.lastError = rollback
      ? `${primary.message} | rollback failed: ${rollback.message}`
      : primary.message
  }

  private applyPersistedSettingState<K extends SettingKey>(
    descriptor: PersistedSettingDescriptor<K>,
    nextValue: AppSettingValue<K>,
    sideEffects?: PersistedSettingSideEffects<K>
  ): AppSettingValue<K> {
    const previous = descriptor.read()
    descriptor.write(nextValue)
    sideEffects?.afterStateApplied?.(nextValue)
    return previous
  }

  private rollbackPersistedSettingState<K extends SettingKey>(
    descriptor: PersistedSettingDescriptor<K>,
    previous: AppSettingValue<K>,
    sideEffects?: PersistedSettingSideEffects<K>
  ): void {
    descriptor.write(previous)
    sideEffects?.afterStateRolledBack?.(previous)
  }

  private resolvePersistedSettingValue<K extends SettingKey>(
    nextValue: AppSettingValue<K>,
    options: PersistedSettingWriteOptions<K>
  ): AppSettingValue<K> {
    return options.toPersistedValue ? options.toPersistedValue(nextValue) : nextValue
  }

  private async persistSettingValue<K extends SettingKey>(
    descriptor: PersistedSettingDescriptor<K>,
    value: AppSettingValue<K>
  ): Promise<OperationResult<void>> {
    return runOperationWithUIResult(() => saveSetting(descriptor.key, value))
  }

  private async setPersistedSetting<K extends SettingKey>(
    descriptor: PersistedSettingDescriptor<K>,
    nextValue: AppSettingValue<K>,
    options: PersistedSettingWriteOptions<K> = {}
  ): Promise<void> {
    const previous = this.applyPersistedSettingState(descriptor, nextValue, options.sideEffects)
    const persistedValue = this.resolvePersistedSettingValue(nextValue, options)
    const saveResult = await this.persistSettingValue(descriptor, persistedValue)

    if (saveResult.ok) {
      this.clearFailureState()
      return
    }

    const failure = this.normalizeOperationError(saveResult.error)
    this.rollbackPersistedSettingState(descriptor, previous, options.sideEffects)
    this.recordFailure(failure)
    throw toStoreOperationException(failure)
  }

  private async applyLocale(
    locale: RegisteredLocaleCode,
    code: StoreOperationFailureCode = 'LocaleApplyFailed'
  ): Promise<void> {
    const localeResult = await setLocale(locale)
    if (!localeResult.ok) {
      throw createStoreOperationException(localeResult.error.message, {
        code,
        cause: localeResult.error.cause ?? localeResult.error.message,
      })
    }
  }

  private async persistLanguage(locale: RegisteredLocaleCode): Promise<void> {
    requireOperationValue(
      await runOperationWithUIResult(() => saveSetting(SETTING_KEYS.LANGUAGE, locale))
    )
  }

  async setTheme(theme: AppSettings['theme']): Promise<void> {
    await this.setPersistedSetting(this.persistedSettings.theme, theme, {
      sideEffects: {
        afterStateApplied: value => this.applyTheme(value),
        afterStateRolledBack: previous => this.applyTheme(previous),
      },
    })
  }

  async setLanguage(lang: RegisteredLocaleCode): Promise<void> {
    const previous = this.language

    const result = await runSettingsLanguageTransaction({
      previousLanguage: previous,
      nextLanguage: lang,
      assignLanguage: language => {
        this.language = language
      },
      applyLocale: (language, code) => this.applyLocale(language, code),
      persistLanguage: language => this.persistLanguage(language),
      normalizeFailure: (error, code) => this.normalizeOperationError(error, code),
    })

    if (result.ok) {
      this.clearFailureState()
      return
    }

    this.recordFailure(result.failure.primary, result.failure.rollback)
    throw toStoreOperationException(result.failure.primary)
  }

  async setDefaultZoomMode(mode: AppSettings['defaultZoomMode']): Promise<void> {
    await this.setPersistedSetting(this.persistedSettings.defaultZoomMode, mode)
  }

  async setDefaultZoomLevel(level: number): Promise<void> {
    const clamped = Math.min(Math.max(level, 0.1), 10.0)
    await this.setPersistedSetting(this.persistedSettings.defaultZoomLevel, clamped)
  }

  async setSidebarVisible(visible: boolean): Promise<void> {
    await this.setPersistedSetting(this.persistedSettings.sidebarVisible, visible)
  }

  async setSidebarWidth(width: number): Promise<void> {
    const clamped = Math.min(Math.max(width, 180), 480)
    await this.setPersistedSetting(this.persistedSettings.sidebarWidth, clamped)
  }

  async setScrollMode(mode: AppSettings['scrollMode']): Promise<void> {
    await this.setPersistedSetting(this.persistedSettings.scrollMode, mode)
  }

  async setShowPageNumbers(show: boolean): Promise<void> {
    await this.setPersistedSetting(this.persistedSettings.showPageNumbers, show)
  }

  async setHighQualityRender(enabled: boolean): Promise<void> {
    await this.setPersistedSetting(this.persistedSettings.highQualityRender, enabled)
  }

  async resetAll(): Promise<void> {
    if (this.initPromise) {
      requireOperationValue(await this.initPromise)
    }

    const resetResult = await runOperationWithUIResult(() => resetAllSettings(), {
      errorLabel: '[settingsStore] Failed to reset settings:',
      setLastError: next => {
        this.lastError = next
      },
    })

    if (!resetResult.ok) {
      const failure = this.normalizeOperationError(resetResult.error)
      this.recordFailure(failure)
      throw toStoreOperationException(failure)
    }

    this.removeSystemThemeListener()
    this.loaded = false
    this.clearFailureState()
    await this.init()
  }
}

export function createSettingsStore(): SettingsStore {
  return new SettingsStore()
}

const settingsStoreLifecycle = createSingletonLifecycle(createSettingsStore, {
  dispose: store => store.dispose(),
})

export const ensureDefaultSettingsStore = settingsStoreLifecycle.ensureDefault
export const resetDefaultSettingsStore = settingsStoreLifecycle.resetDefault

export const settingsStore = settingsStoreLifecycle.singleton
