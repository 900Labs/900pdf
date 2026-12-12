import type {
  ApiCommandArgs,
  ApiCommandName,
  ApiCommandResult,
} from '../../../contracts/commands/index.js'
import {
  API_COMPATIBILITY_MANIFEST,
  assertApiCompatibilityManifest,
} from '../../../../contracts/governance/api.js'
import { createRuntimeValidationError, isLiteral, isUndefined } from '../guards.js'
import { assertRuntimeSchemaHandshake, getCommandSchema } from '../validation/schema-registry.js'
import type { ApiRequestEnvelope, ApiResponseEnvelope } from './types.js'
import { IPC_CONTRACT_VERSION } from './types.js'

function diagnosticValue(value: unknown): string | number | boolean | null {
  if (
    typeof value === 'string' ||
    typeof value === 'number' ||
    typeof value === 'boolean' ||
    value === null
  ) {
    return value
  }

  return Array.isArray(value) ? 'array' : typeof value
}

function assertEnvelopeVersion(version: unknown, context: 'request' | 'response'): void {
  if (!isLiteral(IPC_CONTRACT_VERSION)(version)) {
    throw createRuntimeValidationError(`IPC ${context} envelope version mismatch.`, {
      kind: 'envelope_version_mismatch',
      context,
      expected: IPC_CONTRACT_VERSION,
      actual: diagnosticValue(version),
    })
  }
}

export function createRequestEnvelope<C extends ApiCommandName>(
  command: C,
  args: ApiCommandArgs<C>
): ApiRequestEnvelope<C> {
  return {
    version: IPC_CONTRACT_VERSION,
    manifest: API_COMPATIBILITY_MANIFEST,
    command,
    args,
  }
}

export function createResponseEnvelope<C extends ApiCommandName>(
  command: C,
  result: unknown
): ApiResponseEnvelope<C> {
  // Tauri serializes Rust () as JSON null. Only unit commands use the
  // undefined result guard. Preserve null for Option<T> and validate all other
  // payloads normally, including unexpected nulls for required results.
  const isUnit = result === null && getCommandSchema(command).result === isUndefined
  return {
    version: IPC_CONTRACT_VERSION,
    command,
    result: (isUnit ? undefined : result) as ApiCommandResult<C>,
  }
}

export function assertRequestContract<C extends ApiCommandName>(
  envelope: ApiRequestEnvelope<C>
): void {
  assertEnvelopeVersion(envelope.version, 'request')
  try {
    assertApiCompatibilityManifest(envelope.manifest)
  } catch (error) {
    throw createRuntimeValidationError(
      'IPC request compatibility manifest failed contract validation.',
      {
        kind: 'manifest_mismatch',
        command: envelope.command,
      },
      error
    )
  }
  assertRuntimeSchemaHandshake()
  const schema = getCommandSchema(envelope.command)
  if (!schema.args(envelope.args)) {
    throw createRuntimeValidationError(
      `IPC request for "${envelope.command}" failed contract validation.`,
      {
        kind: 'request_payload_invalid',
        command: envelope.command,
      }
    )
  }
}

export function assertResponseContract<C extends ApiCommandName>(
  envelope: ApiResponseEnvelope<C>
): void {
  assertEnvelopeVersion(envelope.version, 'response')
  assertRuntimeSchemaHandshake()
  const schema = getCommandSchema(envelope.command)
  if (!schema.result(envelope.result)) {
    throw createRuntimeValidationError(
      `IPC response for "${envelope.command}" failed contract validation.`,
      {
        kind: 'response_payload_invalid',
        command: envelope.command,
      }
    )
  }
}
