import { describe, expect, it, vi } from 'vitest'
import type { RegisteredLocaleCode } from '$lib/i18n/contracts/locales.js'
import {
  createStoreOperationFailure,
  toErrorMessage,
  type StoreOperationFailureCode,
} from '../core/operation.js'
import { runSettingsLanguageTransaction } from './language-transaction.js'

function normalizeFailure(
  error: unknown,
  code: StoreOperationFailureCode = 'SettingsOperationFailed'
) {
  return createStoreOperationFailure(toErrorMessage(error), {
    code,
    cause: error,
  })
}

describe('settings language transaction', () => {
  it('applies the next language and persists it when both side effects succeed', async () => {
    let language: RegisteredLocaleCode = 'en'
    const assignLanguage = vi.fn((nextLanguage: RegisteredLocaleCode) => {
      language = nextLanguage
    })
    const applyLocale = vi.fn(async () => undefined)
    const persistLanguage = vi.fn(async () => undefined)

    const result = await runSettingsLanguageTransaction({
      previousLanguage: 'en',
      nextLanguage: 'fr',
      assignLanguage,
      applyLocale,
      persistLanguage,
      normalizeFailure,
    })

    expect(result).toEqual({ ok: true })
    expect(language).toBe('fr')
    expect(assignLanguage).toHaveBeenCalledWith('fr')
    expect(applyLocale).toHaveBeenCalledWith('fr')
    expect(persistLanguage).toHaveBeenCalledWith('fr')
  })

  it('rolls back language state and locale after persistence fails', async () => {
    let language: RegisteredLocaleCode = 'en'
    const assignLanguage = vi.fn((nextLanguage: RegisteredLocaleCode) => {
      language = nextLanguage
    })
    const applyLocale = vi.fn(async () => undefined)
    const persistLanguage = vi.fn(async () => {
      throw new Error('persist failed')
    })

    const result = await runSettingsLanguageTransaction({
      previousLanguage: 'en',
      nextLanguage: 'fr',
      assignLanguage,
      applyLocale,
      persistLanguage,
      normalizeFailure,
    })

    expect(result.ok).toBe(false)
    if (!result.ok) {
      expect(result.failure.primary.message).toBe('persist failed')
      expect(result.failure.primary.code).toBe('SettingsOperationFailed')
      expect(result.failure.rollback).toBeUndefined()
    }
    expect(language).toBe('en')
    expect(applyLocale).toHaveBeenNthCalledWith(1, 'fr')
    expect(applyLocale).toHaveBeenNthCalledWith(2, 'en', 'LocaleRollbackFailed')
  })

  it('preserves rollback failure context when locale restoration fails', async () => {
    const assignLanguage = vi.fn()
    const applyLocale = vi.fn(
      async (_language: RegisteredLocaleCode, code?: StoreOperationFailureCode) => {
        if (code === 'LocaleRollbackFailed') {
          throw new Error('rollback failed')
        }
      }
    )
    const persistLanguage = vi.fn(async () => {
      throw new Error('persist failed')
    })

    const result = await runSettingsLanguageTransaction({
      previousLanguage: 'en',
      nextLanguage: 'fr',
      assignLanguage,
      applyLocale,
      persistLanguage,
      normalizeFailure,
    })

    expect(result.ok).toBe(false)
    if (!result.ok) {
      expect(result.failure.primary.message).toBe('persist failed')
      expect(result.failure.rollback?.code).toBe('LocaleRollbackFailed')
      expect(result.failure.rollback?.message).toBe('rollback failed')
    }
  })
})
