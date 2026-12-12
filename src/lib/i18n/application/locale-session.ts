import {
  asLocaleLoadFailureDetails,
  createDiagnostic,
  createLocaleLoadDiagnostic,
  failBoundary,
  failBoundaryFromDiagnostic,
  ok,
  type I18nBoundaryResult,
  type I18nDiagnostic,
} from '../contracts/result.js'
import type { RegisteredLocaleCode } from '../contracts/locales.js'
import type { I18nContext } from '../core/state.js'
import type {
  EnglishFallbackLoadResult,
  LocaleCatalogWorkflowResult,
} from '../workflow/locale-catalog-workflow.js'
import type { LocaleResolution } from '../workflow/locale-policy.js'

export interface LocaleSessionPorts {
  readonly detectInitialLocale: () => RegisteredLocaleCode
  readonly resolveLocaleRequest: (requestedCode: string) => LocaleResolution
  readonly loadEnglishFallbackCatalog: () => Promise<EnglishFallbackLoadResult>
  readonly loadLocaleCatalogBundle: (
    code: RegisteredLocaleCode
  ) => Promise<LocaleCatalogWorkflowResult>
  readonly syncLocaleSideEffects: (localeCode: RegisteredLocaleCode) => void
}

export interface LocaleSession {
  readonly context: I18nContext
  initI18n(preferredLocale?: string): Promise<I18nBoundaryResult<void>>
  setLocale(code: string): Promise<I18nBoundaryResult<void>>
}

interface LocaleRequestTracker {
  begin(): number
  isCurrent(token: number): boolean
}

function replaceDiagnostics(
  context: I18nContext,
  diagnostics: readonly I18nDiagnostic[] = []
): void {
  if (diagnostics.length === 0) {
    context.clearDiagnostics()
    return
  }

  context.setDiagnostics(diagnostics)
}

function createResolutionDiagnostics(
  requestedCode: string,
  resolution: LocaleResolution
): readonly I18nDiagnostic[] {
  if (!resolution.warning) {
    return []
  }

  return [
    createDiagnostic('locale_resolution_warning', resolution.warning, {
      details: {
        requestedCode,
        resolvedCode: resolution.resolvedCode,
      },
    }),
  ]
}

function transitionToLoading(context: I18nContext): I18nBoundaryResult<void> | null {
  if (context.transitionPhase('loading')) {
    return null
  }

  const transitionDiagnostic = createDiagnostic(
    'transition_rejected',
    'Unable to transition i18n context to loading phase.'
  )
  replaceDiagnostics(context, [transitionDiagnostic])
  return failBoundaryFromDiagnostic('transition_rejected', transitionDiagnostic)
}

function applyWorkflowFailure(
  context: I18nContext,
  result: Extract<LocaleCatalogWorkflowResult, { ok: false }>
): I18nBoundaryResult<void> {
  const failureDiagnostic = createLocaleLoadDiagnostic(result.error.source, result.error.failure)
  context.applyLocaleLoadFailure(result.error.diagnostics.primary, [failureDiagnostic])
  return failBoundaryFromDiagnostic('locale_load_failed', failureDiagnostic)
}

function applyWorkflowSuccess(
  context: I18nContext,
  ports: LocaleSessionPorts,
  resolution: LocaleResolution,
  resolutionDiagnostics: readonly I18nDiagnostic[],
  result: Extract<LocaleCatalogWorkflowResult, { ok: true }>
): I18nBoundaryResult<void> {
  const bundle = result.value

  context.applyLocaleLoadSuccess(
    resolution.resolvedCode,
    bundle.primary,
    bundle.fallback,
    bundle.diagnostics.primary,
    [...bundle.notices, ...resolutionDiagnostics]
  )

  ports.syncLocaleSideEffects(resolution.resolvedCode)
  return ok(undefined)
}

function createFallbackFailureResult(
  context: I18nContext,
  fallbackResult: Extract<EnglishFallbackLoadResult, { ok: false }>
): I18nBoundaryResult<void> {
  const details = asLocaleLoadFailureDetails(fallbackResult.error)
  const fallbackDiagnostic = createDiagnostic(
    'fallback_load_failed',
    fallbackResult.error.message,
    {
      cause: fallbackResult.error.cause,
      details: details
        ? {
            source: 'fallback',
            ...details,
          }
        : { source: 'fallback' },
    }
  )

  replaceDiagnostics(context, [fallbackDiagnostic])
  return failBoundaryFromDiagnostic<void>('fallback_load_failed', fallbackDiagnostic)
}

function createSupersededRequestResult(requestedCode: string): I18nBoundaryResult<void> {
  return failBoundary(
    'locale_request_superseded',
    `Locale request "${requestedCode}" was superseded by a newer request.`,
    {
      details: {
        requestedCode,
      },
    }
  )
}

function createLocaleRequestTracker(): LocaleRequestTracker {
  let localeRequestToken = 0

  return {
    begin(): number {
      localeRequestToken += 1
      return localeRequestToken
    },
    isCurrent(token: number): boolean {
      return token === localeRequestToken
    },
  }
}

async function loadLocaleIntoContext(
  context: I18nContext,
  ports: LocaleSessionPorts,
  requestTracker: LocaleRequestTracker,
  code: string
): Promise<I18nBoundaryResult<void>> {
  const requestToken = requestTracker.begin()
  const resolution = ports.resolveLocaleRequest(code)
  const resolutionDiagnostics = createResolutionDiagnostics(code, resolution)

  const transitionFailure = transitionToLoading(context)
  if (transitionFailure) {
    return transitionFailure
  }

  const result = await ports.loadLocaleCatalogBundle(resolution.resolvedCode)

  if (!requestTracker.isCurrent(requestToken)) {
    return createSupersededRequestResult(code)
  }

  if (!result.ok) {
    return applyWorkflowFailure(context, result)
  }

  return applyWorkflowSuccess(context, ports, resolution, resolutionDiagnostics, result)
}

async function initializeLocaleContext(
  context: I18nContext,
  ports: LocaleSessionPorts,
  requestTracker: LocaleRequestTracker,
  preferredLocale?: string
): Promise<I18nBoundaryResult<void>> {
  const fallbackResult = await ports.loadEnglishFallbackCatalog()
  if (!fallbackResult.ok) {
    return createFallbackFailureResult(context, fallbackResult)
  }

  context.setFallback(fallbackResult.value.catalog)
  const initialLocale = preferredLocale ?? ports.detectInitialLocale()
  return loadLocaleIntoContext(context, ports, requestTracker, initialLocale)
}

async function finalizeInitRequest(
  context: I18nContext,
  ports: LocaleSessionPorts,
  requestTracker: LocaleRequestTracker,
  pendingInit: Promise<I18nBoundaryResult<void>> | null,
  preferredLocale?: string
): Promise<I18nBoundaryResult<void>> {
  if (!pendingInit) {
    return failBoundary('unexpected_error', 'I18n init promise was not initialized.')
  }

  const initResult = await pendingInit
  if (!initResult.ok || !preferredLocale || preferredLocale === context.state.locale) {
    return initResult.ok ? ok(undefined) : initResult
  }

  return loadLocaleIntoContext(context, ports, requestTracker, preferredLocale)
}

export function createLocaleSession(
  context: I18nContext,
  ports: LocaleSessionPorts
): LocaleSession {
  const requestTracker = createLocaleRequestTracker()
  let initPromise: Promise<I18nBoundaryResult<void>> | null = null

  return {
    context,
    setLocale(code: string): Promise<I18nBoundaryResult<void>> {
      return loadLocaleIntoContext(context, ports, requestTracker, code)
    },
    initI18n(preferredLocale?: string): Promise<I18nBoundaryResult<void>> {
      if (!initPromise) {
        initPromise = initializeLocaleContext(context, ports, requestTracker, preferredLocale)
      }

      return finalizeInitRequest(context, ports, requestTracker, initPromise, preferredLocale)
    },
  }
}
