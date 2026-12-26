import {
  API_COMMAND_CONTRACT_VERSION,
  API_CONTRACT_VERSIONS,
  API_PDF_CONTRACT_VERSION,
  API_RUNTIME_PROTOCOL_VERSION,
} from './api.js'
import { createGovernanceContractError } from './failures.js'

export const APP_CONTRACT_VERSIONS = {
  api: API_CONTRACT_VERSIONS,
  i18n: 13,
  documentStore: 1,
} as const

export interface AppContractManifest {
  readonly api: typeof APP_CONTRACT_VERSIONS.api
  readonly i18n: typeof APP_CONTRACT_VERSIONS.i18n
  readonly documentStore: typeof APP_CONTRACT_VERSIONS.documentStore
}

export const APP_CONTRACT_MANIFEST: AppContractManifest = Object.freeze({
  api: APP_CONTRACT_VERSIONS.api,
  i18n: APP_CONTRACT_VERSIONS.i18n,
  documentStore: APP_CONTRACT_VERSIONS.documentStore,
})

/**
 * Authoritative registry for public boundary contract markers used across modules.
 */
export const CONTRACT_BOUNDARY_REGISTRY = Object.freeze({
  apiCommand: Object.freeze({
    version: API_COMMAND_CONTRACT_VERSION,
    surface: 'api/contracts/commands',
  }),
  apiProtocol: Object.freeze({
    version: API_RUNTIME_PROTOCOL_VERSION,
    surface: 'api/protocol/invoke',
  }),
  apiPdf: Object.freeze({
    version: API_PDF_CONTRACT_VERSION,
    surface: 'api/contracts/pdf',
  }),
  i18nLocales: Object.freeze({
    version: APP_CONTRACT_VERSIONS.i18n,
    surface: 'i18n/contracts/locales',
  }),
  i18nTypes: Object.freeze({
    version: APP_CONTRACT_VERSIONS.i18n,
    surface: 'i18n/contracts/types',
  }),
  i18nResult: Object.freeze({
    version: APP_CONTRACT_VERSIONS.i18n,
    surface: 'i18n/contracts/result',
  }),
  documentStore: Object.freeze({
    version: APP_CONTRACT_VERSIONS.documentStore,
    surface: 'stores/document',
  }),
})

export const BOUNDARY_CONTRACT_VERSIONS = Object.freeze({
  apiCommand: CONTRACT_BOUNDARY_REGISTRY.apiCommand.version,
  apiProtocol: CONTRACT_BOUNDARY_REGISTRY.apiProtocol.version,
  apiPdf: CONTRACT_BOUNDARY_REGISTRY.apiPdf.version,
  i18nLocales: CONTRACT_BOUNDARY_REGISTRY.i18nLocales.version,
  i18nTypes: CONTRACT_BOUNDARY_REGISTRY.i18nTypes.version,
  i18nResult: CONTRACT_BOUNDARY_REGISTRY.i18nResult.version,
  documentStore: CONTRACT_BOUNDARY_REGISTRY.documentStore.version,
})

export type BoundaryContractName = keyof typeof CONTRACT_BOUNDARY_REGISTRY

export function getBoundaryContractVersion(boundary: BoundaryContractName): number {
  return CONTRACT_BOUNDARY_REGISTRY[boundary].version
}

export function assertBoundaryContractVersion(
  boundary: string,
  expectedVersion: number,
  observedVersion: number
): void {
  if (expectedVersion !== observedVersion) {
    const sourceCode = `${boundary.toUpperCase()}_CONTRACT_VERSION_MISMATCH`
    throw createGovernanceContractError('Boundary contract version mismatch.', {
      kind: 'boundary_contract_version_mismatch',
      sourceCode,
      boundary,
      expected: expectedVersion,
      actual: observedVersion,
    })
  }
}
