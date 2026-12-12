import type { FailureDetails } from '$lib/contracts/failure.js'

export type ApiErrorCode =
  | 'FileSystem'
  | 'Unauthorized'
  | 'PdfEngine'
  | 'InvalidInput'
  | 'NotFound'
  | 'Database'
  | 'Unknown'

const KNOWN_ERROR_CODES: ReadonlySet<string> = new Set([
  'FileSystem',
  'Unauthorized',
  'PdfEngine',
  'InvalidInput',
  'NotFound',
  'Database',
  'Unknown',
])

function toKnownErrorCode(value: unknown): ApiErrorCode {
  if (value === 'runtime_contract_validation_failed') {
    return 'InvalidInput'
  }

  return typeof value === 'string' && KNOWN_ERROR_CODES.has(value)
    ? (value as ApiErrorCode)
    : 'Unknown'
}

function isErrorRecord(value: unknown): value is {
  code?: unknown
  kind?: unknown
  message?: unknown
  cause?: unknown
  details?: unknown
} {
  return typeof value === 'object' && value !== null
}

function isStructuredErrorRecord(error: unknown): error is {
  code?: unknown
  kind?: unknown
  message?: unknown
  cause?: unknown
  details?: unknown
} {
  return isErrorRecord(error) && ('kind' in error || 'message' in error)
}

function isFailureDetails(value: unknown): value is FailureDetails {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

function toApiErrorDetails(sourceCode: unknown, details: unknown): FailureDetails | undefined {
  const normalizedDetails = isFailureDetails(details) ? details : undefined
  if (typeof sourceCode === 'string' && !KNOWN_ERROR_CODES.has(sourceCode)) {
    return {
      ...(normalizedDetails ?? {}),
      sourceCode,
    }
  }

  return normalizedDetails
}

function formatRawMessage(sourceCode: string, message: string): string {
  return `${sourceCode}(${message})`
}

export interface ApiErrorOptions {
  readonly code?: ApiErrorCode
  readonly cause?: unknown
  readonly details?: FailureDetails
  readonly message?: string
}

export class ApiError extends Error {
  readonly code: ApiErrorCode
  readonly rawMessage: string
  readonly cause?: unknown
  readonly details?: FailureDetails

  constructor(rawMessage: string, options: ApiErrorOptions = {}) {
    const match = /^(\w+)\((.+)\)$/.exec(rawMessage) ?? /^(\w+)$/.exec(rawMessage)
    const code = options.code ?? toKnownErrorCode(match?.[1])
    const message = options.message ?? match?.[2] ?? rawMessage

    super(message)
    this.name = 'ApiError'
    this.code = code
    this.rawMessage = rawMessage
    this.cause = options.cause
    this.details = options.details
  }
}

function createApiErrorFromPayload(
  sourceCode: unknown,
  message: string,
  cause: unknown,
  detailsSource: unknown
): ApiError {
  const code = toKnownErrorCode(sourceCode)
  const details = toApiErrorDetails(sourceCode, detailsSource)
  return new ApiError(formatRawMessage(String(sourceCode ?? code), message), {
    code,
    cause,
    ...(details ? { details } : {}),
    message,
  })
}

function createApiErrorFromError(error: Error): ApiError {
  const errorRecord = error as Error & { code?: unknown; kind?: unknown; details?: unknown }
  const sourceCode = errorRecord.kind ?? errorRecord.code
  const message = error.message.trim().length > 0 ? error.message : String(error)
  return createApiErrorFromPayload(sourceCode, message, error, errorRecord.details)
}

function createApiErrorFromRecord(error: {
  code?: unknown
  kind?: unknown
  message?: unknown
  cause?: unknown
  details?: unknown
}): ApiError {
  const sourceCode = error.kind ?? error.code
  const message = typeof error.message === 'string' ? error.message : String(error.message ?? error)
  return createApiErrorFromPayload(sourceCode, message, error.cause ?? error, error.details)
}

export function toApiError(error: unknown): ApiError {
  if (error instanceof ApiError) {
    return error
  }

  if (typeof error === 'string') {
    return new ApiError(error)
  }

  if (error instanceof Error) {
    return createApiErrorFromError(error)
  }

  if (isStructuredErrorRecord(error)) {
    return createApiErrorFromRecord(error)
  }

  return new ApiError(String(error))
}
