import {
  createBoundaryFailure,
  normalizeFailureMessage,
  type BoundaryFailure,
  type FailureDetailValue,
  type FailureDetails,
} from '$lib/contracts/failure.js'
import { err, type Result } from '$lib/contracts/result.js'
import { BOUNDARY_CONTRACT_VERSIONS } from '$lib/contracts/governance/index.js'

export { err, ok, type Result } from '$lib/contracts/result.js'

export const I18N_RESULT_CONTRACT_VERSION = BOUNDARY_CONTRACT_VERSIONS.i18nResult

export type I18nDiagnosticDetailValue = FailureDetailValue

export interface I18nDiagnosticDetails extends FailureDetails {
  readonly [key: string]: I18nDiagnosticDetailValue
}

export type I18nDiagnosticCode =
  | 'fallback_load_failed'
  | 'locale_catalog_partial'
  | 'locale_load_failed'
  | 'locale_request_superseded'
  | 'locale_resolution_warning'
  | 'runtime_missing_translation'
  | 'runtime_unknown_translation_key'
  | 'transition_rejected'
  | 'unexpected_error'

export interface I18nDiagnostic extends BoundaryFailure<I18nDiagnosticCode> {
  readonly details?: I18nDiagnosticDetails
}

export type I18nBoundaryFailureCode =
  | 'fallback_load_failed'
  | 'locale_load_failed'
  | 'locale_request_superseded'
  | 'transition_rejected'
  | 'unexpected_error'

export interface I18nBoundaryFailure extends BoundaryFailure<I18nBoundaryFailureCode> {
  readonly details?: I18nDiagnosticDetails
}

export type I18nBoundaryResult<T> = Result<T, I18nBoundaryFailure>

export type LocaleLoadFailureStage = 'registry' | 'import'
export type LocaleLoadFailureReason = 'unsupported_locale' | 'module_import_failed'
export type LocaleLoadFailureCode = 'I18N_UNSUPPORTED_LOCALE' | 'I18N_MODULE_IMPORT_FAILED'

export interface LocaleLoadFailureDetails extends I18nDiagnosticDetails {
  readonly locale: string
  readonly stage: LocaleLoadFailureStage
  readonly reason: LocaleLoadFailureReason
  readonly loaderCode: LocaleLoadFailureCode
}

export function createDiagnostic(
  code: I18nDiagnosticCode,
  message: string,
  options: {
    readonly cause?: unknown
    readonly details?: I18nDiagnosticDetails
  } = {}
): I18nDiagnostic {
  return createBoundaryFailure(code, message, options)
}

export function normalizeErrorMessage(cause: unknown, fallbackMessage: string): string {
  return normalizeFailureMessage(cause, fallbackMessage)
}

export function failBoundary<T>(
  code: I18nBoundaryFailureCode,
  message: string,
  options: {
    readonly cause?: unknown
    readonly details?: I18nDiagnosticDetails
  } = {}
): I18nBoundaryResult<T> {
  return err(createBoundaryFailure(code, message, options))
}

export function failBoundaryFromDiagnostic<T>(
  code: I18nBoundaryFailureCode,
  diagnostic: I18nDiagnostic
): I18nBoundaryResult<T> {
  return failBoundary(code, diagnostic.message, {
    cause: diagnostic.cause,
    details: diagnostic.details,
  })
}

export function createLocaleLoadFailure(
  locale: string,
  stage: LocaleLoadFailureStage,
  reason: LocaleLoadFailureReason,
  loaderCode: LocaleLoadFailureCode,
  message: string,
  cause?: unknown
): I18nBoundaryFailure {
  return createBoundaryFailure('locale_load_failed', message, {
    cause,
    details: {
      locale,
      stage,
      reason,
      loaderCode,
    },
  })
}

export function asLocaleLoadFailureDetails(
  failure: Pick<I18nBoundaryFailure, 'details'>
): LocaleLoadFailureDetails | null {
  const details = failure.details as Partial<LocaleLoadFailureDetails> | undefined
  if (!details) {
    return null
  }

  if (
    typeof details.locale === 'string' &&
    typeof details.stage === 'string' &&
    typeof details.reason === 'string' &&
    typeof details.loaderCode === 'string'
  ) {
    return details as LocaleLoadFailureDetails
  }

  return null
}

export function createLocaleLoadDiagnostic(
  source: 'primary' | 'fallback',
  failure: I18nBoundaryFailure
): I18nDiagnostic {
  const details = asLocaleLoadFailureDetails(failure)
  return createDiagnostic('locale_load_failed', failure.message, {
    cause: failure.cause,
    details: {
      source,
      ...(details ? { ...details } : {}),
    },
  })
}
