import { core } from '@tauri-apps/api'
import {
  API_COMPATIBILITY_MANIFEST,
  API_MANIFEST_MISMATCH_CODE,
  API_RUNTIME_PROTOCOL_VERSION,
} from '$lib/contracts/governance/api.js'
import type { ApiContractManifest } from '../contracts/commands/settings.js'
import { createRuntimeValidationError } from '../core/runtime-contracts/guards.js'
import {
  assertRuntimeSchemaHandshake,
  getCommandSchema,
} from '../core/runtime-contracts/validation/schema-registry.js'

let handshakePromise: Promise<void> | null = null

function assertCompatibilityManifestShape(value: unknown): asserts value is ApiContractManifest {
  assertRuntimeSchemaHandshake()
  const schema = getCommandSchema('get_api_contract_manifest')
  if (!schema.result(value)) {
    throw createRuntimeValidationError(
      'API compatibility manifest payload failed contract validation.',
      {
        kind: 'compatibility_manifest_payload_invalid',
        command: 'get_api_contract_manifest',
      }
    )
  }
}

export async function fetchApiCompatibilityManifest(): Promise<ApiContractManifest> {
  const manifest = await core.invoke<unknown>('get_api_contract_manifest')
  assertCompatibilityManifestShape(manifest)
  return manifest
}

function assertCompatibilityManifest(manifest: ApiContractManifest): void {
  if (
    manifest.commandContractVersion !== API_COMPATIBILITY_MANIFEST.commandContractVersion ||
    manifest.pdfContractVersion !== API_COMPATIBILITY_MANIFEST.pdfContractVersion ||
    manifest.runtimeProtocolVersion !== API_RUNTIME_PROTOCOL_VERSION
  ) {
    throw createRuntimeValidationError('Backend API compatibility contract mismatch.', {
      kind: 'compatibility_manifest_mismatch',
      sourceCode: API_MANIFEST_MISMATCH_CODE,
      commandContractVersion: manifest.commandContractVersion,
      pdfContractVersion: manifest.pdfContractVersion,
      runtimeProtocolVersion: manifest.runtimeProtocolVersion,
    })
  }
}

export async function assertApiCompatibilityContract(): Promise<void> {
  if (handshakePromise == null) {
    handshakePromise = fetchApiCompatibilityManifest()
      .then(assertCompatibilityManifest)
      .catch(error => {
        handshakePromise = null
        throw error
      })
  }

  await handshakePromise
}
