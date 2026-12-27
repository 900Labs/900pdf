import { beforeEach, describe, expect, it } from 'vitest'
import type { TranslationKey } from '../contracts/keys.js'
import { REGISTERED_LOCALE_CODES } from '../contracts/locales.js'
import { TRANSLATION_KEYS } from '../contracts/schema.js'
import { asLocaleLoadFailureDetails } from '../contracts/result.js'
import { createLocaleLoader } from './loader.js'

let loader = createLocaleLoader()

beforeEach(() => {
  loader = createLocaleLoader()
})

describe('i18n loader', () => {
  it('loads a known locale dictionary', async () => {
    const result = await loader.loadLocale('en')

    expect(result.ok).toBe(true)
    if (result.ok) {
      expect(result.value.catalog['toolbar.open']).toBeTypeOf('string')
      expect(result.value.diagnostics.acceptedEntries).toBeGreaterThan(0)
    }
  })

  it('returns explicit unsupported-locale failure for unknown locale codes', async () => {
    const result = await loader.loadLocale('xx')

    expect(result.ok).toBe(false)
    if (!result.ok) {
      expect(result.error.code).toBe('locale_load_failed')
      const details = asLocaleLoadFailureDetails(result.error)
      expect(details).toMatchObject({
        reason: 'unsupported_locale',
        loaderCode: 'I18N_UNSUPPORTED_LOCALE',
        locale: 'xx',
        stage: 'registry',
      })
    }
  })

  it('caches loaded dictionaries by locale code', async () => {
    const first = await loader.loadLocale('fr')
    const second = await loader.loadLocale('fr')

    expect(first.ok).toBe(true)
    expect(second.ok).toBe(true)
    if (first.ok && second.ok) {
      expect(second.value.source).toBe('cache')
      expect(first.value.catalog).toBe(second.value.catalog)
    }
  })

  it('loads dictionaries through the closed registered-locale contract', async () => {
    const result = await loader.loadRegisteredLocale('en')

    expect(result.ok).toBe(true)
    if (result.ok) {
      expect(result.value.catalog['viewer.pageOf']).toBeTypeOf('string')
    }
  })

  it('stores canonical keys only in the normalized catalog', async () => {
    const result = await loader.loadLocale('en')

    expect(result.ok).toBe(true)
    if (result.ok) {
      expect(result.value.catalog['toolbar.zoomLevel']).toBeTypeOf('string')
      expect(
        result.value.catalog['toolbar.zoom_level' as keyof typeof result.value.catalog]
      ).toBeUndefined()
    }
  })

  it.each(REGISTERED_LOCALE_CODES)(
    'loads every message and placeholder in %s without fallback',
    async locale => {
      const english = await loader.loadRegisteredLocale('en')
      const result = await loader.loadRegisteredLocale(locale)
      if (!result.ok || !english.ok) throw new Error('Failed to load locale ' + locale)

      const { catalog, diagnostics } = result.value
      expect(diagnostics.issues).toEqual([])
      expect(catalog['settings.languageNative.sv']).toBe('Svenska')
      expect(english.value.catalog['settings.languageOption.sv']).toBe('Swedish')
      expect(Object.keys(catalog).sort()).toEqual([...TRANSLATION_KEYS].sort())
      const placeholders = (value: string) => (value.match(/\{[a-zA-Z0-9_]+\}/g) ?? []).sort()
      for (const key of TRANSLATION_KEYS) {
        const message = catalog[key] ?? ''
        expect(message.trim(), key).not.toBe('')
        expect(placeholders(message), key).toEqual(placeholders(english.value.catalog[key] ?? ''))
      }
    }
  )

  it('requires notification accessibility labels in every registered locale', async () => {
    const requiredKeys: TranslationKey[] = [
      'accessibility.notifications',
      'accessibility.dismissNotification',
    ]

    for (const locale of REGISTERED_LOCALE_CODES) {
      const result = await loader.loadRegisteredLocale(locale)

      expect(result.ok).toBe(true)
      if (!result.ok) continue

      for (const key of requiredKeys) {
        expect(result.value.catalog[key], `${locale}:${key}`).toBeTypeOf('string')
      }
    }
  })
})
