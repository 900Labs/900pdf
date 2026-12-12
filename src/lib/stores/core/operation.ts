import {
  createBoundaryFailure,
  normalizeFailureMessage,
  type BoundaryFailure,
  type FailureDetails,
} from '$lib/contracts/failure.js'
import { err, ok, type Result } from '$lib/contracts/result.js'

export const STORE_OPERATION_FAILURE_CODES = [
  'StoreOperationFailed',
  'InvalidState',
  'I18nInitFailed',
  'LocaleApplyFailed',
  'LocaleRollbackFailed',
  'SettingsOperationFailed',
] as const

export type StoreOperationFailureCode = (typeof STORE_OPERATION_FAILURE_CODES)[number]

export interface StoreOperationFailure extends BoundaryFailure<StoreOperationFailureCode> {}

export type OperationResult<T> = Result<T, StoreOperationFailure>

function extractErrorCode(error: Error): unknown {
  const code = (error as { code?: unknown }).code
  return code
}

function isKnownStoreOperationCode(code: unknown): code is StoreOperationFailureCode {
  return (
    typeof code === 'string' &&
    STORE_OPERATION_FAILURE_CODES.includes(code as StoreOperationFailureCode)
  )
}

function normalizeStoreOperationCode(code: unknown): StoreOperationFailureCode {
  if (isKnownStoreOperationCode(code)) {
    return code
  }

  return 'StoreOperationFailed'
}

function extractFailureDetails(error: unknown): FailureDetails | undefined {
  if (typeof error !== 'object' || error == null) {
    return undefined
  }

  const candidate = error as { details?: unknown }
  if (typeof candidate.details === 'object' && candidate.details != null) {
    return candidate.details as FailureDetails
  }

  return undefined
}

function isMessageFailureRecord(
  error: unknown
): error is { code?: unknown; message: string; cause?: unknown } {
  return (
    typeof error === 'object' &&
    error != null &&
    typeof (error as { message?: unknown }).message === 'string'
  )
}

export function toErrorMessage(error: unknown): string {
  if (typeof error === 'object' && error != null) {
    const candidate = error as { message?: unknown }
    if (typeof candidate.message === 'string' && candidate.message.trim().length > 0) {
      return candidate.message
    }
  }

  return normalizeFailureMessage(error, String(error))
}

function detailsForSourceCode(sourceCode: unknown, fallback: unknown): FailureDetails | undefined {
  if (!isKnownStoreOperationCode(sourceCode) && typeof sourceCode === 'string') {
    return {
      sourceCode,
    }
  }

  return extractFailureDetails(fallback)
}

function normalizeErrorInstance(error: Error): StoreOperationFailure {
  const extractedCode = extractErrorCode(error)
  const knownCode = normalizeStoreOperationCode(extractedCode)
  const details = detailsForSourceCode(extractedCode, error)

  return createBoundaryFailure(knownCode, error.message, {
    cause: error,
    ...(details ? { details } : {}),
  })
}

function normalizeMessageFailureRecord(
  error: { code?: unknown; message: string; cause?: unknown },
  original: unknown
): StoreOperationFailure {
  const knownCode = normalizeStoreOperationCode(error.code)
  const details = detailsForSourceCode(error.code, original)

  return createBoundaryFailure(knownCode, error.message, {
    cause: error.cause ?? original,
    ...(details ? { details } : {}),
  })
}

export function normalizeStoreOperationFailure(error: unknown): StoreOperationFailure {
  if (error instanceof Error) {
    return normalizeErrorInstance(error)
  }

  if (isMessageFailureRecord(error)) {
    return normalizeMessageFailureRecord(error, error)
  }

  return createBoundaryFailure('StoreOperationFailed', toErrorMessage(error), {
    cause: error,
  })
}

export interface StoreOperationFailureAdapter {
  fromUnknown(error: unknown): StoreOperationFailure
}

const defaultFailureAdapter: StoreOperationFailureAdapter = {
  fromUnknown: normalizeStoreOperationFailure,
}

export function createStoreOperationFailure(
  message: string,
  options: {
    readonly code?: StoreOperationFailureCode
    readonly cause?: unknown
    readonly details?: FailureDetails
  } = {}
): StoreOperationFailure {
  return createBoundaryFailure(options.code ?? 'InvalidState', message, {
    ...(options.cause === undefined ? {} : { cause: options.cause }),
    ...(options.details === undefined ? {} : { details: options.details }),
  })
}

/**
 * Executes an operation and returns a pure typed result without side effects.
 */
export async function runOperationResult<T>(
  run: () => T | Promise<T>,
  failureAdapter: StoreOperationFailureAdapter = defaultFailureAdapter
): Promise<OperationResult<T>> {
  try {
    const value = await Promise.resolve(run())
    return ok(value)
  } catch (error) {
    return err(failureAdapter.fromUnknown(error))
  }
}
