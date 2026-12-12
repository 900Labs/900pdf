import { ensureCompleteCatalog } from '../catalog-processing/complete-catalog.js'
import {
  createEmptyCatalogDiagnostics,
  type CatalogNormalizationDiagnostics,
} from '../catalog-processing/normalize-catalog.js'
import {
  createDiagnostic,
  createLocaleLoadDiagnostic,
  err,
  ok,
  type I18nBoundaryFailure,
  type I18nDiagnostic,
  type Result,
} from '../contracts/result.js'
import type { CompleteTranslationCatalog, PartialTranslationCatalog } from '../contracts/types.js'
import { createLocaleLoader, type LocaleLoader, type LocaleLoadResult } from '../registry/loader.js'
import type { RegisteredLocaleCode } from '../contracts/locales.js'

export interface LocaleCatalogBundle {
  readonly primary: PartialTranslationCatalog
  readonly fallback: CompleteTranslationCatalog
  readonly notices: readonly I18nDiagnostic[]
  readonly diagnostics: {
    readonly primary: CatalogNormalizationDiagnostics
    readonly fallback: CatalogNormalizationDiagnostics
  }
}

export interface LocaleCatalogWorkflowFailure {
  readonly source: 'primary' | 'fallback'
  readonly failure: I18nBoundaryFailure
  readonly diagnostics: {
    readonly primary: CatalogNormalizationDiagnostics
    readonly fallback: CatalogNormalizationDiagnostics
  }
}

export type LocaleCatalogWorkflowResult = Result<LocaleCatalogBundle, LocaleCatalogWorkflowFailure>

export interface EnglishFallbackLoadSuccess {
  readonly catalog: CompleteTranslationCatalog
  readonly diagnostics: CatalogNormalizationDiagnostics
}

export type EnglishFallbackLoadResult = Result<EnglishFallbackLoadSuccess, I18nBoundaryFailure>

export interface LocaleCatalogWorkflowDependencies {
  readonly loader: Pick<LocaleLoader, 'loadRegisteredLocale'>
}

export interface LocaleCatalogWorkflow {
  loadEnglishFallbackCatalog(): Promise<EnglishFallbackLoadResult>
  loadLocaleCatalogBundle(code: RegisteredLocaleCode): Promise<LocaleCatalogWorkflowResult>
}

function createDefaultDependencies(): LocaleCatalogWorkflowDependencies {
  return {
    loader: createLocaleLoader(),
  }
}

type PrimaryCatalogResolution = {
  readonly catalog: PartialTranslationCatalog
  readonly diagnostics: CatalogNormalizationDiagnostics
  readonly notices: readonly I18nDiagnostic[]
}

function createPrimaryLoadFailure(failure: I18nBoundaryFailure): LocaleCatalogWorkflowResult {
  const primaryDiagnostics = createEmptyCatalogDiagnostics()
  return err({
    source: 'primary',
    failure,
    diagnostics: {
      primary: primaryDiagnostics,
      fallback: primaryDiagnostics,
    },
  })
}

function createFallbackLoadFailure(
  primaryResult: LocaleLoadResult,
  failure: I18nBoundaryFailure
): LocaleCatalogWorkflowResult {
  return err({
    source: 'fallback',
    failure,
    diagnostics: {
      primary: primaryResult.ok ? primaryResult.value.diagnostics : createEmptyCatalogDiagnostics(),
      fallback: createEmptyCatalogDiagnostics(),
    },
  })
}

function createPartialCatalogNotice(
  code: RegisteredLocaleCode,
  diagnostics: CatalogNormalizationDiagnostics
): I18nDiagnostic | null {
  if (diagnostics.droppedEntries === 0) {
    return null
  }

  return createDiagnostic(
    'locale_catalog_partial',
    `Locale "${code}" normalized with dropped entries.`,
    {
      details: {
        locale: code,
        droppedEntries: diagnostics.droppedEntries,
        unknownKeys: diagnostics.unknownKeys,
        aliasCollisions: diagnostics.aliasCollisions,
        nonStringLeaves: diagnostics.nonStringLeaves,
      },
    }
  )
}

function resolvePrimaryCatalog(
  code: RegisteredLocaleCode,
  primaryResult: LocaleLoadResult
): PrimaryCatalogResolution {
  if (!primaryResult.ok) {
    return {
      catalog: {},
      diagnostics: createEmptyCatalogDiagnostics(),
      notices: Object.freeze([createLocaleLoadDiagnostic('primary', primaryResult.error)]),
    }
  }

  const partialCatalogNotice = createPartialCatalogNotice(code, primaryResult.value.diagnostics)
  return {
    catalog: primaryResult.value.catalog,
    diagnostics: primaryResult.value.diagnostics,
    notices: partialCatalogNotice ? Object.freeze([partialCatalogNotice]) : Object.freeze([]),
  }
}

function resolveFallbackCatalog(
  primaryCatalog: PartialTranslationCatalog,
  primaryResult: LocaleLoadResult,
  englishFallbackResult: LocaleLoadResult | null
): {
  readonly catalog: CompleteTranslationCatalog
  readonly diagnostics: CatalogNormalizationDiagnostics
} {
  if (englishFallbackResult?.ok) {
    return {
      catalog: ensureCompleteCatalog(englishFallbackResult.value.catalog),
      diagnostics: englishFallbackResult.value.diagnostics,
    }
  }

  return {
    catalog: ensureCompleteCatalog(primaryCatalog),
    diagnostics: primaryResult.ok
      ? primaryResult.value.diagnostics
      : createEmptyCatalogDiagnostics(),
  }
}

export async function loadEnglishFallbackCatalog(
  dependencies: LocaleCatalogWorkflowDependencies = createDefaultDependencies()
): Promise<EnglishFallbackLoadResult> {
  const english = await dependencies.loader.loadRegisteredLocale('en')
  if (!english.ok) {
    return err(english.error)
  }

  return ok({
    catalog: ensureCompleteCatalog(english.value.catalog),
    diagnostics: english.value.diagnostics,
  })
}

export async function loadLocaleCatalogBundle(
  code: RegisteredLocaleCode,
  dependencies: LocaleCatalogWorkflowDependencies = createDefaultDependencies()
): Promise<LocaleCatalogWorkflowResult> {
  const [primaryResult, englishFallbackResult] = await Promise.all([
    dependencies.loader.loadRegisteredLocale(code),
    code === 'en'
      ? Promise.resolve<LocaleLoadResult | null>(null)
      : dependencies.loader.loadRegisteredLocale('en'),
  ])

  if (!primaryResult.ok && code === 'en') {
    return createPrimaryLoadFailure(primaryResult.error)
  }

  if (englishFallbackResult && !englishFallbackResult.ok) {
    return createFallbackLoadFailure(primaryResult, englishFallbackResult.error)
  }

  const primary = resolvePrimaryCatalog(code, primaryResult)
  const fallback = resolveFallbackCatalog(primary.catalog, primaryResult, englishFallbackResult)

  return ok({
    primary: primary.catalog,
    fallback: fallback.catalog,
    notices: primary.notices,
    diagnostics: {
      primary: primary.diagnostics,
      fallback: fallback.diagnostics,
    },
  })
}

export function createLocaleCatalogWorkflow(
  dependencies: LocaleCatalogWorkflowDependencies = createDefaultDependencies()
): LocaleCatalogWorkflow {
  return {
    loadEnglishFallbackCatalog: () => loadEnglishFallbackCatalog(dependencies),
    loadLocaleCatalogBundle: (code: RegisteredLocaleCode) =>
      loadLocaleCatalogBundle(code, dependencies),
  }
}
