import { describe, expect, it } from 'vitest'
import {
  runOperationResult,
  createStoreOperationFailure,
  normalizeStoreOperationFailure,
  STORE_OPERATION_FAILURE_CODES,
  toErrorMessage,
} from './operation.js'
import {
  StoreOperationException,
  createStoreOperationException,
  requireOperationValue,
} from './operation-exceptions.js'
import { runOperationWithUIResult } from './operation-ui.js'

describe('runOperationResult', () => {
  it('returns typed ok/error outcomes without throwing', async () => {
    const ok = await runOperationResult(() => 'ok')
    expect(ok).toEqual({ ok: true, value: 'ok' })

    const error = await runOperationResult(() => {
      throw new Error('boom')
    })

    expect(error.ok).toBe(false)
    if (!error.ok) {
      expect(error.error.code).toBe('StoreOperationFailed')
      expect(error.error.message).toBe('boom')
    }
  })
})

describe('requireOperationValue', () => {
  it('unwraps successful results and throws failed ones', () => {
    expect(requireOperationValue({ ok: true, value: 42 })).toBe(42)

    const error = new StoreOperationException({
      message: 'boom',
      code: 'StoreOperationFailed',
      cause: new Error('boom'),
    })
    expect(() => requireOperationValue({ ok: false, error })).toThrow(StoreOperationException)
  })
})

describe('toErrorMessage', () => {
  it('normalizes errors and non-errors', () => {
    expect(toErrorMessage(new Error('fail'))).toBe('fail')
    expect(toErrorMessage('nope')).toBe('nope')
    expect(toErrorMessage({ a: 1 })).toBe('[object Object]')
    expect(toErrorMessage({ message: 'from payload' })).toBe('from payload')
  })
})

describe('StoreOperationException', () => {
  it('preserves code and cause', () => {
    const cause = new Error('root')
    const error = new StoreOperationException({
      message: 'root',
      code: 'StoreOperationFailed',
      cause,
    })
    expect(error).toBeInstanceOf(Error)
    expect(error.name).toBe('StoreOperationException')
    expect(error.message).toBe('root')
    expect(error.code).toBe('StoreOperationFailed')
    expect(error.cause).toBe(cause)
  })
})

describe('store operation failure contract', () => {
  it('publishes a closed operation failure code registry', () => {
    expect(STORE_OPERATION_FAILURE_CODES).toEqual([
      'StoreOperationFailed',
      'InvalidState',
      'I18nInitFailed',
      'LocaleApplyFailed',
      'LocaleRollbackFailed',
      'SettingsOperationFailed',
    ])
  })

  it('constructs failures with options object ordering compatible with boundary primitive', () => {
    const failure = createStoreOperationFailure('broken', {
      code: 'SettingsOperationFailed',
      cause: new Error('root'),
      details: { key: 'theme' },
    })

    expect(failure.code).toBe('SettingsOperationFailed')
    expect(failure.message).toBe('broken')
    expect(failure.details).toEqual({ key: 'theme' })
  })

  it('normalizes unknown external error codes into closed store failure taxonomy', () => {
    const error = new Error('nope') as Error & { code: string }
    error.code = 'EUNKNOWN'
    const failure = normalizeStoreOperationFailure(error)

    expect(failure.code).toBe('StoreOperationFailed')
    expect(failure.details).toMatchObject({ sourceCode: 'EUNKNOWN' })
  })
})

describe('runOperationWithUIResult context handling', () => {
  it('manages loading and last error for successful operations', async () => {
    let loading = false
    let lastError: string | null = 'stale'

    const result = await runOperationWithUIResult(
      () => 'ok',
      {
        errorLabel: '[test]',
        setLastError: next => {
          lastError = next
        },
        setLoading: next => {
          loading = next
        },
      },
      { loading: true }
    )

    expect(result).toEqual({ ok: true, value: 'ok' })
    expect(loading).toBe(false)
    expect(lastError).toBeNull()
  })

  it('resets loading state on failures', async () => {
    let loading = false

    const result = await runOperationWithUIResult(
      async () => {
        throw new Error('boom')
      },
      {
        errorLabel: '[test]',
        setLastError: () => undefined,
        setLoading: next => {
          loading = next
        },
      },
      { loading: true }
    )

    expect(result.ok).toBe(false)
    expect(loading).toBe(false)
  })
})

describe('createStoreOperationException', () => {
  it('creates a StoreOperationException with default code', () => {
    const error = createStoreOperationException('No document loaded')
    expect(error).toBeInstanceOf(StoreOperationException)
    expect(error.code).toBe('InvalidState')
    expect(error.message).toBe('No document loaded')
  })
})
