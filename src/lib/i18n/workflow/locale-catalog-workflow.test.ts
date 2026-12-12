import { describe, expect, it } from 'vitest'
import { createEmptyCatalogDiagnostics } from '../catalog-processing/normalize-catalog.js'
import { createLocaleLoadFailure, ok } from '../contracts/result.js'
import {
  createLocaleCatalogWorkflow,
  loadEnglishFallbackCatalog,
  loadLocaleCatalogBundle,
} from './locale-catalog-workflow.js'

describe('i18n locale catalog workflow', () => {
  it('loads a complete English fallback catalog', async () => {
    const result = await loadEnglishFallbackCatalog()
    expect(result.ok).toBe(true)
    if (!result.ok) {
      return
    }
    const fallback = result.value.catalog

    expect(fallback['toolbar.open']).toBeTypeOf('string')
    expect(fallback['errors.unknown']).toBeTypeOf('string')
  })

  it('loads primary + fallback catalogs for non-English locales', async () => {
    const result = await loadLocaleCatalogBundle('fr')
    expect(result.ok).toBe(true)
    if (!result.ok) {
      return
    }
    const bundle = result.value

    expect(bundle.primary['toolbar.open']).toBeTypeOf('string')
    expect(bundle.fallback['toolbar.open']).toBeTypeOf('string')
    expect(bundle.notices).toHaveLength(0)
    expect(bundle.diagnostics.primary.acceptedEntries).toBeGreaterThan(0)
  })

  it('produces complete fallback catalogs for English bundles', async () => {
    const result = await loadLocaleCatalogBundle('en')
    expect(result.ok).toBe(true)
    if (!result.ok) {
      return
    }
    const bundle = result.value

    expect(bundle.fallback['toolbar.open']).toBeTypeOf('string')
    expect(bundle.fallback['viewer.noDocument']).toBeTypeOf('string')
    expect(bundle.notices.every(notice => notice.code !== 'locale_load_failed')).toBe(true)
    expect(bundle.diagnostics.fallback.acceptedEntries).toBeGreaterThan(0)
  })

  it('surfaces fallback load failures for non-English bundles', async () => {
    const workflow = createLocaleCatalogWorkflow({
      loader: {
        async loadRegisteredLocale(code) {
          if (code === 'fr') {
            return ok({
              code: 'fr',
              source: 'import',
              catalog: { 'toolbar.open': 'Ouvrir' },
              diagnostics: createEmptyCatalogDiagnostics(),
            })
          }

          return {
            ok: false,
            error: createLocaleLoadFailure(
              'en',
              'import',
              'module_import_failed',
              'I18N_MODULE_IMPORT_FAILED',
              'missing english fallback'
            ),
          }
        },
      },
    })

    const result = await workflow.loadLocaleCatalogBundle('fr')

    expect(result.ok).toBe(false)
    if (!result.ok) {
      expect(result.error.source).toBe('fallback')
    }
  })

  it('keeps English fallback usable when a non-English primary locale fails', async () => {
    const workflow = createLocaleCatalogWorkflow({
      loader: {
        async loadRegisteredLocale(code) {
          if (code === 'en') {
            return ok({
              code: 'en',
              source: 'import',
              catalog: { 'toolbar.open': 'Open', 'viewer.noDocument': 'No document' },
              diagnostics: createEmptyCatalogDiagnostics(),
            })
          }

          return {
            ok: false,
            error: createLocaleLoadFailure(
              'fr',
              'import',
              'module_import_failed',
              'I18N_MODULE_IMPORT_FAILED',
              'missing french locale'
            ),
          }
        },
      },
    })

    const result = await workflow.loadLocaleCatalogBundle('fr')

    expect(result.ok).toBe(true)
    if (!result.ok) {
      return
    }
    expect(result.value.primary).toEqual({})
    expect(result.value.fallback['toolbar.open']).toBe('Open')
    expect(result.value.notices.map(notice => notice.code)).toContain('locale_load_failed')
  })
})
