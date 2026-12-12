import { toApiError } from '$lib/api/core/errors.js'
import { getErrorTranslationKey } from '$lib/api/error-i18n.js'
import type { TranslationKey } from '$lib/i18n/index.js'

export interface UiOperationErrorPresentationOptions {
  readonly t: (key: TranslationKey) => string
  readonly toastError: (message: string) => void
  readonly logPrefix: string
  readonly fallbackKey: TranslationKey
}

export function presentUiOperationError(
  error: unknown,
  options: UiOperationErrorPresentationOptions
): void {
  const apiError = toApiError(error)
  console.error(`${options.logPrefix}:`, apiError)

  const key =
    apiError.code === 'Unknown' ? options.fallbackKey : getErrorTranslationKey(apiError.code)
  options.toastError(options.t(key))
}
