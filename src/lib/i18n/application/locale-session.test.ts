import { describe, expect, it, vi } from 'vitest'
import { createEmptyCatalogDiagnostics } from '../catalog-processing/normalize-catalog.js'
import { createEmptyCompleteCatalog } from '../catalog-processing/complete-catalog.js'
import { createLocaleLoadFailure, ok } from '../contracts/result.js'
import { createI18nContext } from '../core/state.js'
import { createLocaleSession, type LocaleSessionPorts } from './locale-session.js'

function createPorts(overrides: Partial<LocaleSessionPorts> = {}): LocaleSessionPorts {
  return {
    detectInitialLocale: () => 'en',
    resolveLocaleRequest: requestedCode => ({
      resolvedCode: requestedCode === 'fr' ? 'fr' : 'en',
      warning:
        requestedCode === 'xx' ? 'Locale "xx" is not supported. Falling back to English.' : null,
    }),
    loadEnglishFallbackCatalog: async () =>
      ok({
        catalog: createEmptyCompleteCatalog(),
        diagnostics: createEmptyCatalogDiagnostics(),
      }),
    loadLocaleCatalogBundle: async code =>
      ok({
        primary: code === 'fr' ? { 'toolbar.open': 'Ouvrir' } : { 'toolbar.open': 'Open' },
        fallback: createEmptyCompleteCatalog(),
        notices: [],
        diagnostics: {
          primary: createEmptyCatalogDiagnostics(),
          fallback: createEmptyCatalogDiagnostics(),
        },
      }),
    syncLocaleSideEffects: () => undefined,
    ...overrides,
  }
}

describe('locale session', () => {
  it('initializes once and reapplies a later preferred locale after init resolves', async () => {
    const context = createI18nContext()
    const loadEnglishFallbackCatalog = vi.fn(async () =>
      ok({
        catalog: createEmptyCompleteCatalog(),
        diagnostics: createEmptyCatalogDiagnostics(),
      })
    )
    const loadLocaleCatalogBundle = vi.fn(async code =>
      ok({
        primary: code === 'fr' ? { 'toolbar.open': 'Ouvrir' } : { 'toolbar.open': 'Open' },
        fallback: createEmptyCompleteCatalog(),
        notices: [],
        diagnostics: {
          primary: createEmptyCatalogDiagnostics(),
          fallback: createEmptyCatalogDiagnostics(),
        },
      })
    )

    const session = createLocaleSession(
      context,
      createPorts({ loadEnglishFallbackCatalog, loadLocaleCatalogBundle })
    )

    const [first, second] = await Promise.all([session.initI18n(), session.initI18n('fr')])

    expect(first.ok).toBe(true)
    expect(second.ok).toBe(true)
    expect(loadEnglishFallbackCatalog).toHaveBeenCalledTimes(1)
    expect(loadLocaleCatalogBundle).toHaveBeenNthCalledWith(1, 'en')
    expect(loadLocaleCatalogBundle).toHaveBeenNthCalledWith(2, 'fr')
    expect(context.state.locale).toBe('fr')
  })

  it('keeps the latest locale request when older loads resolve later', async () => {
    const context = createI18nContext()
    type CatalogLoadResult = Awaited<ReturnType<LocaleSessionPorts['loadLocaleCatalogBundle']>>
    let resolveFrench: ((value: CatalogLoadResult) => void) | undefined

    const session = createLocaleSession(
      context,
      createPorts({
        loadLocaleCatalogBundle: code =>
          new Promise(resolve => {
            if (code === 'fr') {
              resolveFrench = resolve
              return
            }

            resolve(
              ok({
                primary: { 'toolbar.open': 'Open' },
                fallback: createEmptyCompleteCatalog(),
                notices: [],
                diagnostics: {
                  primary: createEmptyCatalogDiagnostics(),
                  fallback: createEmptyCatalogDiagnostics(),
                },
              })
            )
          }),
      })
    )

    const first = session.setLocale('fr')
    const second = session.setLocale('en')
    expect(resolveFrench).toBeTypeOf('function')
    resolveFrench?.(
      ok({
        primary: { 'toolbar.open': 'Ouvrir' },
        fallback: createEmptyCompleteCatalog(),
        notices: [],
        diagnostics: {
          primary: createEmptyCatalogDiagnostics(),
          fallback: createEmptyCatalogDiagnostics(),
        },
      })
    )

    await expect(first).resolves.toMatchObject({
      ok: false,
      error: {
        code: 'locale_request_superseded',
      },
    })
    await expect(second).resolves.toEqual({ ok: true, value: undefined })
    expect(context.state.locale).toBe('en')
  })

  it('returns typed fallback failures and records diagnostics', async () => {
    const context = createI18nContext()
    const session = createLocaleSession(
      context,
      createPorts({
        loadEnglishFallbackCatalog: async () => ({
          ok: false,
          error: createLocaleLoadFailure(
            'en',
            'import',
            'module_import_failed',
            'I18N_MODULE_IMPORT_FAILED',
            'failed fallback'
          ),
        }),
      })
    )

    const result = await session.initI18n('en')

    expect(result.ok).toBe(false)
    if (!result.ok) {
      expect(result.error.code).toBe('fallback_load_failed')
    }
    expect(context.state.diagnostics.at(-1)?.code).toBe('fallback_load_failed')
  })
})
