import { err, type Result } from './result.js'

export type FailureDetailValue =
  | string
  | number
  | boolean
  | null
  | { readonly [key: string]: FailureDetailValue }
  | readonly FailureDetailValue[]

export interface FailureDetails {
  readonly [key: string]: FailureDetailValue
}

export interface BoundaryFailure<Code extends string = string> {
  readonly code: Code
  readonly message: string
  readonly cause?: unknown
  readonly details?: FailureDetails
}

export function normalizeFailureMessage(cause: unknown, fallbackMessage: string): string {
  if (typeof cause === 'string' && cause.trim().length > 0) {
    return cause
  }

  if (cause instanceof Error && cause.message.trim().length > 0) {
    return cause.message
  }

  return fallbackMessage
}

export function createBoundaryFailure<Code extends string>(
  code: Code,
  message: string,
  options: {
    readonly cause?: unknown
    readonly details?: FailureDetails
  } = {}
): BoundaryFailure<Code> {
  return {
    code,
    message,
    ...(options.cause === undefined ? {} : { cause: options.cause }),
    ...(options.details === undefined ? {} : { details: options.details }),
  }
}

export function failResult<T, Code extends string>(
  code: Code,
  message: string,
  options: {
    readonly cause?: unknown
    readonly details?: FailureDetails
  } = {}
): Result<T, BoundaryFailure<Code>> {
  return err(createBoundaryFailure(code, message, options))
}

export class BoundaryFailureException<Code extends string = string> extends Error {
  readonly code: Code
  readonly cause?: unknown
  readonly details?: FailureDetails

  constructor(failure: BoundaryFailure<Code>) {
    super(failure.message)
    this.name = 'BoundaryFailureException'
    this.code = failure.code
    this.cause = failure.cause
    this.details = failure.details
  }
}
