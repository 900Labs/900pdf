import { afterEach, describe, expect, it, vi } from 'vitest'
import { ApiError } from '$lib/api/core/errors.js'
import { presentUiOperationError } from './operation-errors.js'

describe('UI operation error presenter', () => {
  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('logs normalized API errors and presents their translated code message', () => {
    vi.spyOn(console, 'error').mockImplementation(() => undefined)
    const toastError = vi.fn()

    presentUiOperationError(new ApiError('InvalidInput(bad page range)'), {
      t: key => `translated:${key}`,
      toastError,
      logPrefix: '[Sidebar] Failed to import annotations',
      fallbackKey: 'errors.invalidInput',
    })

    expect(console.error).toHaveBeenCalledWith(
      '[Sidebar] Failed to import annotations:',
      expect.objectContaining({ code: 'InvalidInput' })
    )
    expect(toastError).toHaveBeenCalledWith('translated:errors.invalidInput')
  })

  it('falls back to the operation-specific message for unknown errors', () => {
    vi.spyOn(console, 'error').mockImplementation(() => undefined)
    const toastError = vi.fn()

    presentUiOperationError(new Error('plain failure'), {
      t: key => `translated:${key}`,
      toastError,
      logPrefix: '[ShortcutStore] Handler failed',
      fallbackKey: 'errors.unknown',
    })

    expect(toastError).toHaveBeenCalledWith('translated:errors.unknown')
  })
})
