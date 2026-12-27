import { describe, expect, it } from 'vitest'
import {
  I18N_LOCALES_CONTRACT_VERSION,
  LOCALE_INFOS,
  REGISTERED_LOCALE_CODES,
  getAvailableLocales,
  getLocaleInfo,
  isRegisteredLocaleCode,
} from '../../contracts/locales.js'
import { TRANSLATION_KEYS } from '../../contracts/schema.js'

describe('i18n locales contract', () => {
  it('defines a closed declarative locale list', () => {
    expect(LOCALE_INFOS.map(locale => locale.code)).toEqual([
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

  it('keeps locale contract entries immutable', () => {
    expect(Object.isFrozen(LOCALE_INFOS)).toBe(true)
    expect(Object.isFrozen(LOCALE_INFOS[0])).toBe(true)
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
  })

  it('publishes locale metadata contract version marker', () => {
    expect(I18N_LOCALES_CONTRACT_VERSION).toBeGreaterThan(0)
  })

  it('keeps locale display keys inside canonical translation schema', () => {
    const translationKeySet = new Set(TRANSLATION_KEYS)
    for (const locale of LOCALE_INFOS) {
      expect(translationKeySet.has(locale.nameKey)).toBe(true)
      expect(translationKeySet.has(locale.nativeNameKey)).toBe(true)
    }
  })
})

describe('i18n locale registry', () => {
  it('returns locale metadata when code exists', () => {
    expect(getLocaleInfo('ar')).toEqual({
      code: 'ar',
      nameKey: 'settings.languageOption.ar',
      nativeNameKey: 'settings.languageNative.ar',
      direction: 'rtl',
    })
  })

  it('returns undefined for unknown locale code', () => {
    expect(getLocaleInfo('xx')).toBeUndefined()
  })

  it('exposes locale list and guard helpers', () => {
    expect(getAvailableLocales()).toEqual(LOCALE_INFOS)
    expect(isRegisteredLocaleCode('fr')).toBe(true)
    expect(isRegisteredLocaleCode('xx')).toBe(false)
  })
})
