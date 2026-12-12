import type { TranslationKey } from '$lib/i18n/contracts/keys.js'
import type { ApiErrorCode } from './core/errors.js'

export const API_ERROR_CODE_TO_I18N_KEY: Record<ApiErrorCode, TranslationKey> = {
  FileSystem: 'errors.fileSystem',
  Unauthorized: 'errors.passwordRequired',
  PdfEngine: 'errors.invalidPdf',
  InvalidInput: 'errors.invalidInput',
  NotFound: 'errors.fileNotFound',
  Database: 'errors.database',
  Unknown: 'errors.unknown',
}

export function getErrorTranslationKey(code: ApiErrorCode): TranslationKey {
  return API_ERROR_CODE_TO_I18N_KEY[code]
}
