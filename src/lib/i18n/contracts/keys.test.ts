import { describe, expect, it } from 'vitest'
import {
  isTranslationKey,
  normalizeIngressTranslationKey,
  TRANSLATION_KEY_CONVENTION,
  TRANSLATION_KEY_MIGRATION_BOUNDARY,
} from './keys.js'

describe('i18n key contract', () => {
  it('documents the canonical translation key naming convention', () => {
    expect(TRANSLATION_KEY_CONVENTION).toBe('dot-delimited camelCase segments')
  })

  it('keeps canonical region tags intact before legacy key normalization', () => {
    for (const key of ['settings.languageNative.pt-BR', 'settings.languageOption.pt-BR']) {
      expect(normalizeIngressTranslationKey(key)).toBe(key)
    }
    expect(normalizeIngressTranslationKey('settings.languageNative.unknown-XX')).toBeNull()
  })

  it('maps legacy snake_case aliases to canonical keys', () => {
    expect(normalizeIngressTranslationKey('toolbar.previous_page')).toBe('toolbar.previousPage')
    expect(normalizeIngressTranslationKey('viewer.no_document')).toBe('viewer.noDocument')
  })

  it('normalizes mixed-case legacy segments', () => {
    expect(normalizeIngressTranslationKey('error_codes.Database')).toBe('errorCodes.database')
  })

  it('returns null for unknown translation keys', () => {
    expect(normalizeIngressTranslationKey('errors.not_real')).toBeNull()
  })

  it('guards canonical translation-key membership', () => {
    expect(isTranslationKey('toolbar.open')).toBe(true)
    expect(isTranslationKey('toolbar.not_real')).toBe(false)
  })

  it('publishes the legacy translation-key migration boundary', () => {
    expect(TRANSLATION_KEY_MIGRATION_BOUNDARY.canonicalConvention).toBe(TRANSLATION_KEY_CONVENTION)
    expect(TRANSLATION_KEY_MIGRATION_BOUNDARY.acceptedLegacyConventions).toContain(
      'snake_case segments'
    )
    expect(TRANSLATION_KEY_MIGRATION_BOUNDARY.acceptedAt).toBe('catalog ingress only')
    expect(TRANSLATION_KEY_MIGRATION_BOUNDARY.aliases['viewer.no_document']).toBe(
      'viewer.noDocument'
    )
  })
})
