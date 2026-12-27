import { describe, expect, it } from 'vitest'
import {
  getAvailableLocales,
  getLocaleInfo,
  I18N_LOCALES_CONTRACT_VERSION,
  isRegisteredLocaleCode,
  REGISTERED_LOCALE_CODES,
} from './locales.js'

describe('i18n locales', () => {
  it('exposes all configured locales', () => {
    expect(getAvailableLocales().map(locale => locale.code)).toEqual([
      'en',
      'fr',
      'es',
      'ar',
      'sw',
      'hi',
      'pt-BR',
      'am',
      'bn',
      'sv',
    ])
  })

  it('returns an immutable locales collection', () => {
    const locales = getAvailableLocales()
    expect(Object.isFrozen(locales)).toBe(true)
    expect(Object.isFrozen(locales[0])).toBe(true)
  })

  it('returns locale metadata when code exists', () => {
    expect(getLocaleInfo('ar')).toEqual({
      code: 'ar',
      nameKey: 'settings.languageOption.ar',
      nativeNameKey: 'settings.languageNative.ar',
      direction: 'rtl',
    })
    expect(getLocaleInfo('sv')).toEqual({
      code: 'sv',
      nameKey: 'settings.languageOption.sv',
      nativeNameKey: 'settings.languageNative.sv',
      direction: 'ltr',
    })
  })

  it('returns undefined for unknown locale code', () => {
    expect(getLocaleInfo('xx')).toBeUndefined()
  })

  it('exposes a closed registered locale code contract', () => {
    expect(Array.from(REGISTERED_LOCALE_CODES)).toEqual([
      'en',
      'fr',
      'es',
      'ar',
      'sw',
      'hi',
      'pt-BR',
      'am',
      'bn',
      'sv',
    ])
    expect(isRegisteredLocaleCode('fr')).toBe(true)
    expect(isRegisteredLocaleCode('sv')).toBe(true)
    expect(isRegisteredLocaleCode('sw')).toBe(true)
    expect(isRegisteredLocaleCode('swe')).toBe(false)
    expect(isRegisteredLocaleCode('xx')).toBe(false)
  })

  it('publishes locale metadata contract version marker', () => {
    expect(I18N_LOCALES_CONTRACT_VERSION).toBeGreaterThan(0)
  })
})
