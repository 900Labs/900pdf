import { describe, expect, it } from 'vitest'
import { createI18nBoundary } from '../bootstrap/locale-boundary.js'
import { ensureCompleteCatalog } from '../catalog-processing/complete-catalog.js'
import type { TranslationKey } from '../contracts/keys.js'
import { createI18nContext } from './state.js'
import { createI18nRuntime } from './runtime.js'

function flushRuntimeDiagnostics(): Promise<void> {
  return new Promise(resolve => queueMicrotask(resolve))
}

describe('i18n runtime', () => {
  it('translates keys from the active locale dictionary', () => {
    const context = createI18nContext()
    const i18nRuntime = createI18nRuntime(context)
    context.setLocaleCatalogs(
      'fr',
      { 'toolbar.open': 'Ouvrir' },
      ensureCompleteCatalog({ 'toolbar.open': 'Open File' })
    )

    expect(i18nRuntime.t('toolbar.open')).toBe('Ouvrir')
  })

  it('supports interpolation for canonical keys', () => {
    const context = createI18nContext()
    const i18nRuntime = createI18nRuntime(context)
    context.setLocaleCatalogs(
      'en',
      { 'viewer.pageOf': 'Page {current} of {total}' },
      ensureCompleteCatalog({})
    )

    expect(i18nRuntime.t('viewer.pageOf', { current: 2, total: 9 })).toBe('Page 2 of 9')
  })

  it('falls back to complete fallback catalog and records a warning', async () => {
    const context = createI18nContext()
    const i18nRuntime = createI18nRuntime(context)
    context.setLocaleCatalogs(
      'es',
      {},
      ensureCompleteCatalog({ 'errors.unknown': 'Unknown error' })
    )
    context.clearDiagnostics()

    expect(i18nRuntime.t('errors.unknown')).toBe('Unknown error')
    await flushRuntimeDiagnostics()
    expect(context.state.diagnostics.at(-1)?.code).toBe('runtime_missing_translation')
    expect(context.state.diagnostics.at(-1)?.message).toContain('missing in locale')
  })

  it('does not spam duplicate missing-key diagnostics on repeated lookups', async () => {
    const context = createI18nContext()
    const i18nRuntime = createI18nRuntime(context)
    context.setLocaleCatalogs(
      'es',
      {},
      ensureCompleteCatalog({ 'errors.unknown': 'Unknown error' })
    )
    context.clearDiagnostics()

    expect(i18nRuntime.t('errors.unknown')).toBe('Unknown error')
    expect(i18nRuntime.t('errors.unknown')).toBe('Unknown error')
    await flushRuntimeDiagnostics()
    expect(context.state.diagnostics).toHaveLength(1)
    expect(context.state.diagnostics[0]?.code).toBe('runtime_missing_translation')
  })

  it('returns the original key when it is absent from the contract', async () => {
    const context = createI18nContext()
    const i18nRuntime = createI18nRuntime(context)
    const translateUnchecked = i18nRuntime.t as (key: string) => string
    context.setLocaleCatalogs('en', {}, ensureCompleteCatalog({}))
    context.clearDiagnostics()

    expect(translateUnchecked('errors.not_real')).toBe('errors.not_real')
    await flushRuntimeDiagnostics()
    expect(context.state.diagnostics.at(-1)?.code).toBe('runtime_unknown_translation_key')
    expect(context.state.diagnostics.at(-1)?.message).toContain('not found in translation contract')
  })

  it('provides isolated runtime instances through explicit boundary/runtime composition', async () => {
    const firstContext = createI18nContext()
    const secondContext = createI18nContext()

    const firstBoundary = createI18nBoundary(firstContext)
    const secondBoundary = createI18nBoundary(secondContext)
    const firstRuntime = createI18nRuntime(firstContext)
    const secondRuntime = createI18nRuntime(secondContext)

    await firstBoundary.initI18n('fr')
    await secondBoundary.initI18n('en')

    expect(firstRuntime.t('toolbar.open')).toBeTypeOf('string')
    expect(secondRuntime.t('toolbar.open')).toBeTypeOf('string')
  })

  it('rejects legacy keys at the runtime boundary', async () => {
    const context = createI18nContext()
    const i18nRuntime = createI18nRuntime(context)
    const translateUnchecked = i18nRuntime.t as (key: string) => string
    context.setLocaleCatalogs(
      'en',
      { 'viewer.noDocument': 'Open a PDF to begin.' },
      ensureCompleteCatalog({ 'viewer.noDocument': 'Open a PDF to begin.' })
    )
    context.clearDiagnostics()

    expect(translateUnchecked('viewer.no_document')).toBe('viewer.no_document')
    await flushRuntimeDiagnostics()
    expect(context.state.diagnostics.at(-1)?.code).toBe('runtime_unknown_translation_key')
  })

  it('still translates canonical keys that replace legacy spellings', () => {
    const context = createI18nContext()
    const i18nRuntime = createI18nRuntime(context)
    const key: TranslationKey = 'viewer.noDocument'
    context.setLocaleCatalogs(
      'en',
      { 'viewer.noDocument': 'Open a PDF to begin.' },
      ensureCompleteCatalog({ 'viewer.noDocument': 'Open a PDF to begin.' })
    )

    expect(i18nRuntime.t(key)).toBe('Open a PDF to begin.')
  })
})
