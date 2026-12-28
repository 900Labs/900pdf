import {
  BoundaryFailureException,
  createBoundaryFailure,
  type BoundaryFailure,
  type FailureDetails,
} from '$lib/contracts/failure.js'
import type { RuntimeValidator } from './types.js'

export type { RuntimeValidator } from './types.js'

export interface RuntimeValidationDiagnostic extends BoundaryFailure<'runtime_contract_validation_failed'> {}

export type ShapeValidationResult =
  | { readonly ok: true }
  | { readonly ok: false; readonly diagnostic: RuntimeValidationDiagnostic }

export function createRuntimeValidationDiagnostic(
  message: string,
  details: FailureDetails,
  cause?: unknown
): RuntimeValidationDiagnostic {
  return createBoundaryFailure('runtime_contract_validation_failed', message, {
    details,
    ...(cause === undefined ? {} : { cause }),
  })
}

export function createRuntimeValidationError(
  message: string,
  details: FailureDetails,
  cause?: unknown
): BoundaryFailureException<'runtime_contract_validation_failed'> {
  return new BoundaryFailureException(createRuntimeValidationDiagnostic(message, details, cause))
}

export function isObject(value: unknown): value is Record<string, unknown> {
  return typeof value === 'object' && value !== null && !Array.isArray(value)
}

export function isString(value: unknown): value is string {
  return typeof value === 'string'
}

export function isUuid(value: unknown): value is string {
  return (
    isString(value) &&
    value.length === 36 &&
    /^[0-9a-f]{8}-(?:[0-9a-f]{4}-){3}[0-9a-f]{12}$/i.test(value)
  )
}

export function isNullableString(value: unknown): value is string | null {
  return value === null || isString(value)
}

export function isNumber(value: unknown): value is number {
  return typeof value === 'number' && Number.isFinite(value)
}

export function isBoolean(value: unknown): value is boolean {
  return typeof value === 'boolean'
}

export function isUndefined(value: unknown): value is undefined {
  return value === undefined
}

export function isArrayOf<T>(value: unknown, itemGuard: RuntimeValidator<T>): value is T[] {
  return Array.isArray(value) && value.every(itemGuard)
}

export function isLiteral<T extends string | number | boolean>(literal: T): RuntimeValidator<T> {
  return (value: unknown): value is T => value === literal
}

export function isOneOf<T extends string | number | boolean>(
  ...literals: readonly T[]
): RuntimeValidator<T> {
  return (value: unknown): value is T => literals.includes(value as T)
}

export function validateShape(
  value: unknown,
  required: Record<string, RuntimeValidator>,
  optional: Record<string, RuntimeValidator> = {},
  options: { readonly strict?: boolean } = {}
): ShapeValidationResult {
  if (!isObject(value)) {
    return {
      ok: false,
      diagnostic: createRuntimeValidationDiagnostic('Expected an object payload.', {
        kind: 'not_object',
      }),
    }
  }

  const payload = value
  const allowedKeys = new Set([...Object.keys(required), ...Object.keys(optional)])

  if (options.strict) {
    for (const key of Object.keys(payload)) {
      if (!allowedKeys.has(key)) {
        return {
          ok: false,
          diagnostic: createRuntimeValidationDiagnostic('Payload contains unknown fields.', {
            kind: 'unknown_key',
            key,
            allowedKeys: [...allowedKeys],
          }),
        }
      }
    }
  }

  for (const [key, validator] of Object.entries(required)) {
    if (!Object.prototype.hasOwnProperty.call(payload, key)) {
      return {
        ok: false,
        diagnostic: createRuntimeValidationDiagnostic('Payload is missing a required field.', {
          kind: 'missing_required_key',
          key,
        }),
      }
    }

    if (!validator(payload[key])) {
      return {
        ok: false,
        diagnostic: createRuntimeValidationDiagnostic('Payload required field failed validation.', {
          kind: 'invalid_required_field',
          key,
        }),
      }
    }
  }

  for (const [key, validator] of Object.entries(optional)) {
    if (Object.prototype.hasOwnProperty.call(payload, key) && !validator(payload[key])) {
      return {
        ok: false,
        diagnostic: createRuntimeValidationDiagnostic('Payload optional field failed validation.', {
          kind: 'invalid_optional_field',
          key,
        }),
      }
    }
  }

  return { ok: true }
}

export function hasShape(
  value: unknown,
  required: Record<string, RuntimeValidator>,
  optional: Record<string, RuntimeValidator> = {},
  options: { readonly strict?: boolean } = {}
): value is Record<string, unknown> {
  const result = validateShape(value, required, optional, options)
  return result.ok
}

export function hasStrictShape(
  value: unknown,
  required: Record<string, RuntimeValidator>,
  optional: Record<string, RuntimeValidator> = {}
): value is Record<string, unknown> {
  const result = validateShape(value, required, optional, { strict: true })
  return result.ok
}
