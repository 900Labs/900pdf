import { describe, expect, it } from 'vitest'
import { ensureCompleteCatalog } from '../catalog-processing/complete-catalog.js'
import { createI18nContext } from './state.js'

describe('i18n state', () => {
  it('enforces allowed lifecycle transitions and ready flag', () => {
    const context = createI18nContext()

    expect(context.state.phase).toBe('idle')
    expect(context.state.ready).toBe(false)

    context.transitionPhase('ready')
    expect(context.state.phase).toBe('idle')
    expect(context.state.ready).toBe(false)

    context.transitionPhase('loading')
    expect(context.state.phase).toBe('loading')
    expect(context.state.ready).toBe(false)

    context.transitionPhase('ready')
    expect(context.state.phase).toBe('ready')
    expect(context.state.ready).toBe(true)
  })

  it('stores structured diagnostics in an append-only diagnostics channel', () => {
    const context = createI18nContext()

    context.reportDiagnostic({
      code: 'runtime_missing_translation',
      message: 'missing key',
      details: {
        key: 'toolbar.open',
      },
    })

    expect(context.state.diagnostics.at(-1)?.message).toBe('missing key')
    expect(context.state.diagnostics.at(-1)?.code).toBe('runtime_missing_translation')
    expect(context.state.latestDiagnostic?.code).toBe('runtime_missing_translation')
  })

  it('deduplicates repeated diagnostics with the same signature', () => {
    const context = createI18nContext()
    const diagnostic = {
      code: 'runtime_missing_translation' as const,
      message: 'missing key',
      details: {
        key: 'toolbar.open',
      },
    }

    context.reportDiagnostic(diagnostic)
    context.reportDiagnostic(diagnostic)

    expect(context.state.diagnostics).toHaveLength(1)
    expect(context.state.latestDiagnostic?.message).toBe('missing key')
  })

  it('deduplicates repeated diagnostics to avoid churn', () => {
    const context = createI18nContext()
    const diagnostic = {
      code: 'runtime_missing_translation' as const,
      message: 'missing key',
      details: {
        key: 'toolbar.open',
      },
    }

    context.reportDiagnostic(diagnostic)
    context.reportDiagnostic(diagnostic)

    expect(context.state.diagnostics).toHaveLength(1)
    expect(context.state.latestDiagnostic?.code).toBe('runtime_missing_translation')
  })

  it('stores last normalization diagnostics', () => {
    const context = createI18nContext()

    context.setLastDiagnostics({
      acceptedEntries: 1,
      droppedEntries: 2,
      unknownKeys: 1,
      aliasCollisions: 1,
      nonStringLeaves: 0,
      issues: [],
    })

    expect(context.state.lastDiagnostics?.droppedEntries).toBe(2)
  })

  it('stores locale catalogs as immutable snapshots', () => {
    const context = createI18nContext()

    context.setLocaleCatalogs(
      'fr',
      { 'toolbar.open': 'Ouvrir' },
      ensureCompleteCatalog({ 'toolbar.open': 'Open' })
    )

    expect(Object.isFrozen(context.state.dict)).toBe(true)
    expect(Object.isFrozen(context.state.fallback)).toBe(true)
    expect(context.state.locale).toBe('fr')
    expect(context.state.fallback['toolbar.open']).toBe('Open')
  })

  it('applies locale-load failure policy through one context method', () => {
    const context = createI18nContext()
    context.transitionPhase('loading')

    context.applyLocaleLoadFailure(
      {
        acceptedEntries: 0,
        droppedEntries: 0,
        unknownKeys: 0,
        aliasCollisions: 0,
        nonStringLeaves: 0,
        issues: [],
      },
      [{ code: 'locale_load_failed', message: 'failed to load locale' }]
    )

    expect(context.state.phase).toBe('idle')
    expect(context.state.ready).toBe(false)
    expect(context.state.diagnostics.at(-1)?.code).toBe('locale_load_failed')
  })
})
