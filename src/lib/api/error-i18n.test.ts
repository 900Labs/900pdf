import { describe, expect, it } from 'vitest'
import { API_ERROR_CODE_TO_I18N_KEY, getErrorTranslationKey } from './error-i18n.js'

describe('error-i18n map', () => {
  it('maps every API error code to a translation key', () => {
    expect(API_ERROR_CODE_TO_I18N_KEY).toEqual({
      FileSystem: 'errors.fileSystem',
      Unauthorized: 'errors.passwordRequired',
      PdfEngine: 'errors.invalidPdf',
      InvalidInput: 'errors.invalidInput',
      NotFound: 'errors.fileNotFound',
      Database: 'errors.database',
      Unknown: 'errors.unknown',
    })
  })

  it('returns mapped key for a single code lookup', () => {
    expect(getErrorTranslationKey('Database')).toBe('errors.database')
  })
})
