import { describe, expect, it } from 'vitest'
import {
  API_COMMAND_LIST,
  API_COMMAND_MANIFEST,
  API_CONTRACT_VERSION,
} from '../../api/contracts/commands/index.js'
import {
  API_COMMAND_CONTRACT_VERSION,
  API_COMPATIBILITY_MANIFEST,
  API_CONTRACT_VERSIONS,
  API_MANIFEST_MISMATCH_CODE,
  API_PDF_CONTRACT_VERSION,
  API_RUNTIME_PROTOCOL_VERSION,
  assertApiCompatibilityManifest,
} from './api.js'
import {
  assertPdfContractVersion,
  PDF_IPC_CONTRACT_VERSION,
} from '../../api/contracts/pdf/types.js'

describe('contracts/governance/api', () => {
  it('owns API version authority and command manifest coherence', () => {
    expect(API_CONTRACT_VERSIONS.command).toBe(API_COMMAND_CONTRACT_VERSION)
    expect(API_CONTRACT_VERSIONS.pdf).toBe(API_PDF_CONTRACT_VERSION)
    expect(API_CONTRACT_VERSIONS.runtimeProtocol).toBe(API_RUNTIME_PROTOCOL_VERSION)

    expect(API_CONTRACT_VERSION).toBe(API_COMMAND_CONTRACT_VERSION)
    expect(API_COMMAND_MANIFEST.version).toBe(API_COMMAND_CONTRACT_VERSION)
    expect(PDF_IPC_CONTRACT_VERSION).toBe(API_PDF_CONTRACT_VERSION)

    expect(API_COMMAND_MANIFEST.domains.pdf.length).toBeGreaterThan(0)
    expect(API_COMMAND_MANIFEST.domains.annotations.length).toBeGreaterThan(0)
    expect(API_COMMAND_MANIFEST.domains.bookmarks.length).toBeGreaterThan(0)
    expect(API_COMMAND_MANIFEST.domains.settings.length).toBeGreaterThan(0)
    expect(new Set(API_COMMAND_LIST).size).toBe(API_COMMAND_LIST.length)
  })

  it('asserts compatibility manifests with explicit mismatch code', () => {
    expect(() => assertApiCompatibilityManifest(API_COMPATIBILITY_MANIFEST)).not.toThrow()
    expect(() =>
      assertApiCompatibilityManifest({
        ...API_COMPATIBILITY_MANIFEST,
        commandContractVersion: API_COMPATIBILITY_MANIFEST.commandContractVersion + 1,
      })
    ).toThrow('API compatibility manifest mismatch.')

    try {
      assertApiCompatibilityManifest({
        ...API_COMPATIBILITY_MANIFEST,
        commandContractVersion: API_COMPATIBILITY_MANIFEST.commandContractVersion + 1,
      })
      throw new Error('expected compatibility assertion to fail')
    } catch (error) {
      expect(error).toMatchObject({
        code: 'governance_contract_validation_failed',
        details: {
          kind: 'api_compatibility_manifest_mismatch',
          sourceCode: API_MANIFEST_MISMATCH_CODE,
          expected: {
            commandContractVersion: API_COMPATIBILITY_MANIFEST.commandContractVersion,
          },
          actual: {
            commandContractVersion: API_COMPATIBILITY_MANIFEST.commandContractVersion + 1,
          },
        },
      })
    }
  })

  it('provides a PDF contract-version guard with i18n-style mismatch semantics', () => {
    expect(() => assertPdfContractVersion(PDF_IPC_CONTRACT_VERSION)).not.toThrow()
    expect(() => assertPdfContractVersion(PDF_IPC_CONTRACT_VERSION + 1)).toThrow(
      'Boundary contract version mismatch.'
    )

    try {
      assertPdfContractVersion(PDF_IPC_CONTRACT_VERSION + 1)
      throw new Error('expected PDF contract assertion to fail')
    } catch (error) {
      expect(error).toMatchObject({
        code: 'governance_contract_validation_failed',
        details: {
          kind: 'boundary_contract_version_mismatch',
          sourceCode: 'PDF_CONTRACT_VERSION_MISMATCH',
          boundary: 'pdf',
          expected: PDF_IPC_CONTRACT_VERSION,
          actual: PDF_IPC_CONTRACT_VERSION + 1,
        },
      })
    }
  })
})
