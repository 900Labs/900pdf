import type { I18nBoundaryResult } from '../contracts/result.js'
import {
  createLocaleSession,
  type LocaleSession,
  type LocaleSessionPorts,
} from '../application/locale-session.js'
import { createLocaleCatalogWorkflow } from '../workflow/locale-catalog-workflow.js'
import { detectInitialLocale, resolveLocaleRequest } from '../workflow/locale-policy.js'
import { syncLocaleSideEffects } from '../workflow/locale-side-effects.js'
import { createI18nContext, type I18nContext } from '../core/state.js'
import { createI18nRuntime, type I18nRuntime } from '../core/runtime.js'
import { assertI18nContractVersion, I18N_CONTRACT_VERSION } from '../contracts/governance.js'

export const I18N_BOUNDARY_CONTRACT_VERSION = I18N_CONTRACT_VERSION

function createDefaultLocaleSessionPorts(): LocaleSessionPorts {
  const catalogWorkflow = createLocaleCatalogWorkflow()

  return {
    detectInitialLocale,
    resolveLocaleRequest,
    loadEnglishFallbackCatalog: catalogWorkflow.loadEnglishFallbackCatalog,
    loadLocaleCatalogBundle: catalogWorkflow.loadLocaleCatalogBundle,
    syncLocaleSideEffects,
  }
}

export type I18nLocaleBoundary = LocaleSession

export type I18nRuntimeServices = Readonly<{
  readonly boundary: I18nLocaleBoundary
  readonly runtime: I18nRuntime
}>

export function createI18nBoundary(
  context: I18nContext = createI18nContext(),
  dependencies: LocaleSessionPorts = createDefaultLocaleSessionPorts()
): I18nLocaleBoundary {
  assertI18nContractVersion(I18N_BOUNDARY_CONTRACT_VERSION)
  return createLocaleSession(context, dependencies)
}

export function createI18nRuntimeServices(
  boundary: I18nLocaleBoundary = createI18nBoundary()
): I18nRuntimeServices {
  return { boundary, runtime: createI18nRuntime(boundary.context) }
}

let defaultContext: I18nContext | null = null
let defaultBoundary: I18nLocaleBoundary | null = null
let defaultRuntimeServices: I18nRuntimeServices | null = null

function getDefaultContext(): I18nContext {
  if (defaultContext == null) {
    defaultContext = createI18nContext()
  }

  return defaultContext
}

export function getDefaultI18nBoundary(): I18nLocaleBoundary {
  if (defaultBoundary == null) {
    defaultBoundary = createI18nBoundary(getDefaultContext())
  }

  return defaultBoundary
}

export function getDefaultI18nRuntimeServices(): I18nRuntimeServices {
  if (defaultRuntimeServices == null) {
    defaultRuntimeServices = createI18nRuntimeServices(getDefaultI18nBoundary())
  }

  return defaultRuntimeServices
}

export function initI18n(preferredLocale?: string): Promise<I18nBoundaryResult<void>> {
  return getDefaultI18nBoundary().initI18n(preferredLocale)
}

export function setLocale(code: string): Promise<I18nBoundaryResult<void>> {
  return getDefaultI18nBoundary().setLocale(code)
}
