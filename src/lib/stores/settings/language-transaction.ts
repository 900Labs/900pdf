import type { RegisteredLocaleCode } from '$lib/i18n/contracts/locales.js'
import type { StoreOperationFailure, StoreOperationFailureCode } from '../core/operation.js'

export interface SettingsRollbackFailureContext {
  readonly primary: StoreOperationFailure
  readonly rollback?: StoreOperationFailure
}

export type SettingsLanguageTransactionResult =
  | { readonly ok: true }
  | { readonly ok: false; readonly failure: SettingsRollbackFailureContext }

interface SettingsLanguageTransactionOptions {
  readonly previousLanguage: RegisteredLocaleCode
  readonly nextLanguage: RegisteredLocaleCode
  readonly assignLanguage: (language: RegisteredLocaleCode) => void
  readonly applyLocale: (
    language: RegisteredLocaleCode,
    code?: StoreOperationFailureCode
  ) => Promise<void>
  readonly persistLanguage: (language: RegisteredLocaleCode) => Promise<void>
  readonly normalizeFailure: (
    error: unknown,
    code?: StoreOperationFailureCode
  ) => StoreOperationFailure
}

export function runSettingsLanguageTransaction({
  previousLanguage,
  nextLanguage,
  assignLanguage,
  applyLocale,
  persistLanguage,
  normalizeFailure,
}: SettingsLanguageTransactionOptions): Promise<SettingsLanguageTransactionResult> {
  assignLanguage(nextLanguage)

  return runLanguageTransaction()

  async function runLanguageTransaction(): Promise<SettingsLanguageTransactionResult> {
    try {
      await applyLocale(nextLanguage)
      await persistLanguage(nextLanguage)
      return { ok: true }
    } catch (error) {
      const primary = normalizeFailure(error)
      assignLanguage(previousLanguage)

      try {
        await applyLocale(previousLanguage, 'LocaleRollbackFailed')
        return { ok: false, failure: { primary } }
      } catch (rollbackError) {
        return {
          ok: false,
          failure: {
            primary,
            rollback: normalizeFailure(rollbackError, 'LocaleRollbackFailed'),
          },
        }
      }
    }
  }
}
