import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  clearStubbedGlobals,
  resetModulesWithSvelteGlobals,
  stubDocumentLanguage,
} from '$lib/test/module-harness.js'
import { createEmptyCompleteCatalog } from '../catalog-processing/complete-catalog.js'

async function loadBoundaryModules() {
  resetModulesWithSvelteGlobals()

  const state = await import('../core/state.js')
  const boundary = await import('./locale-boundary.js')
  const diagnostics = await import('../catalog-processing/normalize-catalog.js')
  const localeRegistry = await import('../contracts/locales.js')

  return { state, boundary, diagnostics, localeRegistry }
}

afterEach(() => {
  clearStubbedGlobals()
})

describe('i18n locale boundary', () => {
  it('initializes with a preferred locale and synchronizes document language', async () => {
    stubDocumentLanguage()

    const { boundary, state, localeRegistry } = await loadBoundaryModules()
    const context = state.createI18nContext()
    const i18nBoundary = boundary.createI18nBoundary(context)

    const result = await i18nBoundary.initI18n('fr')

    expect(result.ok).toBe(true)
    expect(context.state.locale).toBe('fr')
    expect(context.state.ready).toBe(true)
    expect(context.state.lastDiagnostics).not.toBeNull()
    expect(localeRegistry.getLocaleInfo(context.state.locale)?.code).toBe('fr')
    expect(localeRegistry.getLocaleInfo(context.state.locale)?.direction).toBe('ltr')
    expect(document.documentElement.lang).toBe('fr')
    expect(document.documentElement.dir).toBe('ltr')
  })

  it('detects browser locale when preferred locale is not provided', async () => {
    vi.stubGlobal('navigator', { languages: ['ar-EG'] })
    stubDocumentLanguage()

    const { boundary, state, localeRegistry } = await loadBoundaryModules()
    const context = state.createI18nContext()
    const i18nBoundary = boundary.createI18nBoundary(context)

    const result = await i18nBoundary.initI18n(undefined)

    expect(result.ok).toBe(true)
    expect(context.state.locale).toBe('ar')
    expect(localeRegistry.getLocaleInfo(context.state.locale)?.direction).toBe('rtl')
    expect(document.documentElement.lang).toBe('ar')
    expect(document.documentElement.dir).toBe('rtl')
  })

  it('falls back to English for unsupported locale requests', async () => {
    stubDocumentLanguage()

    const { boundary, state } = await loadBoundaryModules()
    const context = state.createI18nContext()
    const i18nBoundary = boundary.createI18nBoundary(context)
    await i18nBoundary.initI18n('en')

    context.clearDiagnostics()
    const result = await i18nBoundary.setLocale('xx')

    expect(result.ok).toBe(true)
    expect(context.state.locale).toBe('en')
    expect(document.documentElement.lang).toBe('en')
    expect(document.documentElement.dir).toBe('ltr')
    expect(context.state.diagnostics.at(-1)?.message).toContain('not supported')
    expect(context.state.diagnostics.at(-1)?.code).toBe('locale_resolution_warning')
  })

  it('composes locale boundary and runtime services around one context', async () => {
    const { boundary, state } = await loadBoundaryModules()
    const context = state.createI18nContext()
    const i18nBoundary = boundary.createI18nBoundary(context)

    const services = boundary.createI18nRuntimeServices(i18nBoundary)

    expect(services.boundary).toBe(i18nBoundary)
    expect(services.runtime.t('toolbar.open')).toBeTypeOf('string')
  })

  it('keeps the most recent concurrent locale request', async () => {
    stubDocumentLanguage()

    const { boundary, state } = await loadBoundaryModules()
    const context = state.createI18nContext()
    const i18nBoundary = boundary.createI18nBoundary(context)
    await i18nBoundary.initI18n('en')

    const first = i18nBoundary.setLocale('fr')
    const second = i18nBoundary.setLocale('es')
    const [firstResult, secondResult] = await Promise.all([first, second])

    expect(firstResult).toMatchObject({
      ok: false,
      error: {
        code: 'locale_request_superseded',
      },
    })
    expect(secondResult.ok).toBe(true)
    expect(context.state.locale).toBe('es')
  })

  it('returns typed failure results instead of throwing on fallback load failures', async () => {
    const { state, boundary, diagnostics } = await loadBoundaryModules()
    const context = state.createI18nContext()

    const i18nBoundary = boundary.createI18nBoundary(context, {
      detectInitialLocale: () => 'en',
      resolveLocaleRequest: (requestedCode: string) => ({
        resolvedCode: 'en',
        warning: requestedCode === 'en' ? null : 'fallback',
      }),
      loadEnglishFallbackCatalog: async () => ({
        ok: false,
        error: {
          code: 'locale_load_failed',
          message: 'failed fallback',
          details: {
            locale: 'en',
            stage: 'import',
            reason: 'module_import_failed',
            loaderCode: 'I18N_MODULE_IMPORT_FAILED',
          },
        },
      }),
      loadLocaleCatalogBundle: async () => ({
        ok: true,
        value: {
          primary: {},
          fallback: createEmptyCompleteCatalog(),
          notices: [],
          diagnostics: {
            primary: diagnostics.createEmptyCatalogDiagnostics(),
            fallback: diagnostics.createEmptyCatalogDiagnostics(),
          },
        },
      }),
      syncLocaleSideEffects: () => undefined,
    })

    const result = await i18nBoundary.initI18n('en')

    expect(result.ok).toBe(false)
    if (!result.ok) {
      expect(result.error.code).toBe('fallback_load_failed')
    }
  })
})
