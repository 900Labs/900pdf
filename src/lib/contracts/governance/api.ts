import { createGovernanceContractError } from './failures.js'

export const API_CONTRACT_VERSIONS = {
  command: 11,
  pdf: 12,
  runtimeProtocol: 1,
} as const

export const API_COMMAND_CONTRACT_VERSION = API_CONTRACT_VERSIONS.command
export const API_PDF_CONTRACT_VERSION = API_CONTRACT_VERSIONS.pdf
export const API_RUNTIME_PROTOCOL_VERSION = API_CONTRACT_VERSIONS.runtimeProtocol

export const API_MANIFEST_MISMATCH_CODE = 'IPC_MANIFEST_MISMATCH' as const

export interface ApiCompatibilityManifest {
  readonly commandContractVersion: typeof API_COMMAND_CONTRACT_VERSION
  readonly pdfContractVersion: typeof API_PDF_CONTRACT_VERSION
  readonly runtimeProtocolVersion: typeof API_RUNTIME_PROTOCOL_VERSION
}

export const API_COMPATIBILITY_MANIFEST: ApiCompatibilityManifest = {
  commandContractVersion: API_COMMAND_CONTRACT_VERSION,
  pdfContractVersion: API_PDF_CONTRACT_VERSION,
  runtimeProtocolVersion: API_RUNTIME_PROTOCOL_VERSION,
} as const

function manifestVersionForDiagnostics(
  manifest: Partial<ApiCompatibilityManifest> | null,
  key: keyof ApiCompatibilityManifest
): number | string | null {
  const value = manifest?.[key]
  return typeof value === 'number' ? value : value === undefined ? null : typeof value
}

export function assertApiCompatibilityManifest(
  manifest: unknown
): asserts manifest is ApiCompatibilityManifest {
  const candidate = manifest as Partial<ApiCompatibilityManifest> | null
  if (
    !candidate ||
    typeof candidate !== 'object' ||
    candidate.commandContractVersion !== API_COMPATIBILITY_MANIFEST.commandContractVersion ||
    candidate.pdfContractVersion !== API_COMPATIBILITY_MANIFEST.pdfContractVersion ||
    candidate.runtimeProtocolVersion !== API_COMPATIBILITY_MANIFEST.runtimeProtocolVersion
  ) {
    throw createGovernanceContractError('API compatibility manifest mismatch.', {
      kind: 'api_compatibility_manifest_mismatch',
      sourceCode: API_MANIFEST_MISMATCH_CODE,
      expected: {
        commandContractVersion: API_COMPATIBILITY_MANIFEST.commandContractVersion,
        pdfContractVersion: API_COMPATIBILITY_MANIFEST.pdfContractVersion,
        runtimeProtocolVersion: API_COMPATIBILITY_MANIFEST.runtimeProtocolVersion,
      },
      actual: {
        commandContractVersion: manifestVersionForDiagnostics(candidate, 'commandContractVersion'),
        pdfContractVersion: manifestVersionForDiagnostics(candidate, 'pdfContractVersion'),
        runtimeProtocolVersion: manifestVersionForDiagnostics(candidate, 'runtimeProtocolVersion'),
      },
    })
  }
}
