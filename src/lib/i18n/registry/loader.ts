import {
  createLocaleLoadFailure,
  normalizeErrorMessage,
  ok,
  type I18nBoundaryResult,
} from '../contracts/result.js'
import { isRegisteredLocaleCode, type RegisteredLocaleCode } from '../contracts/locales.js'
import type { PartialTranslationCatalog } from '../contracts/types.js'
import {
  normalizeLocaleCatalog,
  type CatalogNormalizationDiagnostics,
} from '../catalog-processing/normalize-catalog.js'
import { getLocaleCatalogImporter } from './catalog-loaders.js'

export interface LocaleLoadSuccess {
  readonly code: RegisteredLocaleCode
  readonly source: 'cache' | 'import'
  readonly catalog: PartialTranslationCatalog
  readonly diagnostics: CatalogNormalizationDiagnostics
}

export type LocaleLoadResult = I18nBoundaryResult<LocaleLoadSuccess>

export interface LocaleLoaderDependencies {
  readonly isRegisteredLocaleCode: (code: string) => code is RegisteredLocaleCode
  readonly getImporter: (code: RegisteredLocaleCode) => () => Promise<{ default: unknown }>
  readonly normalizeCatalog: (raw: unknown) => {
    readonly catalog: PartialTranslationCatalog
    readonly diagnostics: CatalogNormalizationDiagnostics
  }
}

export interface LocaleLoader {
  loadRegisteredLocale(code: RegisteredLocaleCode): Promise<LocaleLoadResult>
  loadLocale(code: string): Promise<LocaleLoadResult>
  clearCache(): void
}

type CachedLocale = {
  readonly catalog: PartialTranslationCatalog
  readonly diagnostics: CatalogNormalizationDiagnostics
}

const defaultDependencies: LocaleLoaderDependencies = {
  isRegisteredLocaleCode,
  getImporter: getLocaleCatalogImporter,
  normalizeCatalog: normalizeLocaleCatalog,
}

export function createLocaleLoader(
  dependencies: LocaleLoaderDependencies = defaultDependencies
): LocaleLoader {
  const translationCache = new Map<RegisteredLocaleCode, CachedLocale>()

  const unsupportedLocaleResult = (code: string): LocaleLoadResult => ({
    ok: false,
    error: createLocaleLoadFailure(
      code,
      'registry',
      'unsupported_locale',
      'I18N_UNSUPPORTED_LOCALE',
      `Locale "${code}" is not registered.`
    ),
  })

  const importFailureResult = (code: RegisteredLocaleCode, cause: unknown): LocaleLoadResult => ({
    ok: false,
    error: createLocaleLoadFailure(
      code,
      'import',
      'module_import_failed',
      'I18N_MODULE_IMPORT_FAILED',
      normalizeErrorMessage(cause, `Failed to import locale module "${code}".`),
      cause
    ),
  })

  async function loadRegisteredLocale(code: RegisteredLocaleCode): Promise<LocaleLoadResult> {
    const cached = translationCache.get(code)
    if (cached) {
      return ok({
        code,
        source: 'cache',
        catalog: cached.catalog,
        diagnostics: cached.diagnostics,
      })
    }

    try {
      const module = await dependencies.getImporter(code)()
      const normalized = dependencies.normalizeCatalog(module.default)

      translationCache.set(code, {
        catalog: normalized.catalog,
        diagnostics: normalized.diagnostics,
      })

      return ok({
        code,
        source: 'import',
        catalog: normalized.catalog,
        diagnostics: normalized.diagnostics,
      })
    } catch (error) {
      return importFailureResult(code, error)
    }
  }

  function loadLocale(code: string): Promise<LocaleLoadResult> {
    if (!dependencies.isRegisteredLocaleCode(code)) {
      return Promise.resolve(unsupportedLocaleResult(code))
    }

    return loadRegisteredLocale(code)
  }

  return {
    loadRegisteredLocale,
    loadLocale,
    clearCache(): void {
      translationCache.clear()
    },
  }
}
