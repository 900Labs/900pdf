import { describe, expect, expectTypeOf, it } from 'vitest'
import { I18N_CONTRACT_VERSION, assertI18nContractVersion } from './governance.js'
import type {
  CompleteTranslationCatalog,
  InterpolationParams,
  LocaleInfo,
  PartialTranslationCatalog,
} from './types.js'
import type { IngressTranslationKey, RuntimeTranslationKey, TranslationKey } from './keys.js'
import type { RegisteredLocaleCode } from './locales.js'

describe('i18n types', () => {
  it('contains canonical translation keys and excludes _meta paths', () => {
    type ToolbarOpen = Extract<TranslationKey, 'toolbar.open'>
    type LegacyToolbarOpen = Extract<TranslationKey, 'toolbar.open_file'>
    type MetaPaths = Extract<TranslationKey, '_meta' | '_meta.code'>

    expectTypeOf<ToolbarOpen>().toEqualTypeOf<'toolbar.open'>()
    expectTypeOf<LegacyToolbarOpen>().toEqualTypeOf<never>()
    expectTypeOf<MetaPaths>().toEqualTypeOf<never>()
  })

  it('keeps legacy compatibility at ingress-only boundaries', () => {
    const legacy: IngressTranslationKey = 'toolbar.page_of'

    expect(legacy).toBe('toolbar.page_of')
    expectTypeOf(legacy).toMatchTypeOf<IngressTranslationKey>()
    expectTypeOf<RuntimeTranslationKey>().toEqualTypeOf<TranslationKey>()
    expectTypeOf<Extract<TranslationKey, 'toolbar.page_of'>>().toEqualTypeOf<never>()
    expectTypeOf<Extract<RuntimeTranslationKey, 'toolbar.page_of'>>().toEqualTypeOf<never>()
  })

  it('models partial and complete flattened catalogs', () => {
    const partial: PartialTranslationCatalog = {
      'toolbar.open': 'Open File',
      'actions.close': 'Close',
    }

    const complete = partial as unknown as CompleteTranslationCatalog

    expect(Object.keys(partial)).toEqual(['toolbar.open', 'actions.close'])
    expect(partial['toolbar.open']).toBe('Open File')
    expect(complete['actions.close']).toBe('Close')
    expectTypeOf(partial).toMatchTypeOf<PartialTranslationCatalog>()
    expectTypeOf(complete).toMatchTypeOf<CompleteTranslationCatalog>()
  })

  it('models interpolation params and locale info contracts', () => {
    const params: InterpolationParams = { count: 2, name: 'sample' }
    const locale: LocaleInfo<RegisteredLocaleCode> = {
      code: 'en',
      nameKey: 'settings.languageOption.en',
      nativeNameKey: 'settings.languageNative.en',
      direction: 'ltr',
    }

    expect(params).toEqual({ count: 2, name: 'sample' })
    expect(locale).toEqual({
      code: 'en',
      nameKey: 'settings.languageOption.en',
      nativeNameKey: 'settings.languageNative.en',
      direction: 'ltr',
    })
    expectTypeOf(params).toMatchTypeOf<Record<string, string | number>>()
    expectTypeOf(locale.direction).toEqualTypeOf<'ltr' | 'rtl'>()
    expectTypeOf(locale.code).toEqualTypeOf<RegisteredLocaleCode>()
  })

  it('publishes and enforces i18n contract version compatibility', () => {
    expect(I18N_CONTRACT_VERSION).toBe(11)
    expect(() => assertI18nContractVersion(11)).not.toThrow()
    expect(() => assertI18nContractVersion(10)).toThrow('Boundary contract version mismatch.')

    try {
      assertI18nContractVersion(10)
      throw new Error('expected i18n contract assertion to fail')
    } catch (error) {
      expect(error).toMatchObject({
        code: 'governance_contract_validation_failed',
        details: {
          kind: 'boundary_contract_version_mismatch',
          sourceCode: 'I18N_CONTRACT_VERSION_MISMATCH',
          boundary: 'i18n',
          expected: I18N_CONTRACT_VERSION,
          actual: 10,
        },
      })
    }
  })
})
