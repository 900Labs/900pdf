import type { AppSettings } from '../../domain/settings/contracts.js'
import type { RegisteredLocaleCode } from '$lib/i18n/contracts/locales.js'
import {
  normalizeStoreOperationFailure,
  type OperationResult,
  type StoreOperationFailure,
} from '../core/operation.js'

export type SettingsInitPhase =
  | 'loadSettings'
  | 'syncSystemThemeListener'
  | 'applyTheme'
  | 'initI18n'

export const SETTINGS_INIT_PHASES = [
  'loadSettings',
  'syncSystemThemeListener',
  'applyTheme',
  'initI18n',
] as const satisfies readonly SettingsInitPhase[]

export type SettingsInitResult = OperationResult<readonly SettingsInitPhase[]>

function createInitPhaseFailure(phase: SettingsInitPhase, error: unknown): StoreOperationFailure {
  const normalized = normalizeStoreOperationFailure(error)

  return {
    ...normalized,
    code: normalized.code === 'StoreOperationFailed' ? 'SettingsOperationFailed' : normalized.code,
    message: `Settings initialization failed during ${phase}: ${normalized.message}`,
    details: {
      ...normalized.details,
      phase,
    },
  }
}

function failInitPhase<T>(phase: SettingsInitPhase, error: unknown): OperationResult<T> {
  return {
    ok: false,
    error: createInitPhaseFailure(phase, error),
  }
}

function runInitPhase(phase: SettingsInitPhase, run: () => void): OperationResult<void> {
  try {
    run()
    return { ok: true, value: undefined }
  } catch (error) {
    return failInitPhase(phase, error)
  }
}

function readInitPhaseValue<T>(phase: SettingsInitPhase, read: () => T): OperationResult<T> {
  try {
    return { ok: true, value: read() }
  } catch (error) {
    return failInitPhase(phase, error)
  }
}

function runAsyncInitPhase<T>(
  phase: SettingsInitPhase,
  run: () => Promise<OperationResult<T>>
): Promise<OperationResult<T>> {
  try {
    return run().catch(error => failInitPhase(phase, error))
  } catch (error) {
    return Promise.resolve(failInitPhase(phase, error))
  }
}

interface SettingsInitWorkflowOptions {
  readonly loadSettings: () => Promise<OperationResult<AppSettings>>
  readonly applyLoadedSettings: (settings: AppSettings) => void
  readonly syncSystemThemeListener: () => void
  readonly applyTheme: () => void
  readonly readLanguage: () => RegisteredLocaleCode
  readonly initLanguage: (language: RegisteredLocaleCode) => Promise<OperationResult<void>>
}

interface SyncInitPhaseDescriptor {
  readonly phase: Exclude<SettingsInitPhase, 'loadSettings' | 'initI18n'>
  readonly run: () => void
}

export async function runSettingsInitWorkflow({
  loadSettings,
  applyLoadedSettings,
  syncSystemThemeListener,
  applyTheme,
  readLanguage,
  initLanguage,
}: SettingsInitWorkflowOptions): Promise<SettingsInitResult> {
  const completed: SettingsInitPhase[] = []

  const settingsResult = await runAsyncInitPhase('loadSettings', loadSettings)
  if (!settingsResult.ok) {
    return settingsResult
  }

  const applyLoadedResult = runInitPhase('loadSettings', () =>
    applyLoadedSettings(settingsResult.value)
  )
  if (!applyLoadedResult.ok) {
    return applyLoadedResult
  }
  completed.push('loadSettings')

  const syncPhases: readonly SyncInitPhaseDescriptor[] = [
    { phase: 'syncSystemThemeListener', run: syncSystemThemeListener },
    { phase: 'applyTheme', run: applyTheme },
  ]
  for (const { phase, run } of syncPhases) {
    const result = runInitPhase(phase, run)
    if (!result.ok) {
      return result
    }
    completed.push(phase)
  }

  const languageResult = readInitPhaseValue('initI18n', readLanguage)
  if (!languageResult.ok) {
    return languageResult
  }

  const initResult = await runAsyncInitPhase('initI18n', () => initLanguage(languageResult.value))
  if (!initResult.ok) {
    return initResult
  }

  completed.push('initI18n')
  return { ok: true, value: completed }
}
