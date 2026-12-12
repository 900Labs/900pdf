import { describe, expect, it } from 'vitest'
import {
  APP_CONTRACT_MANIFEST,
  APP_CONTRACT_VERSIONS,
  BOUNDARY_CONTRACT_VERSIONS,
  CONTRACT_BOUNDARY_REGISTRY,
  assertBoundaryContractVersion,
  getBoundaryContractVersion,
} from './versions.js'

describe('contracts/governance/versions', () => {
  it('publishes one manifest for boundary versions', () => {
    expect(APP_CONTRACT_MANIFEST.api).toEqual(APP_CONTRACT_VERSIONS.api)
    expect(APP_CONTRACT_MANIFEST.i18n).toBe(APP_CONTRACT_VERSIONS.i18n)
    expect(APP_CONTRACT_MANIFEST.documentStore).toBe(APP_CONTRACT_VERSIONS.documentStore)
  })

  it('publishes one flat registry for public contract markers', () => {
    expect(BOUNDARY_CONTRACT_VERSIONS.apiCommand).toBe(APP_CONTRACT_VERSIONS.api.command)
    expect(BOUNDARY_CONTRACT_VERSIONS.apiProtocol).toBe(APP_CONTRACT_VERSIONS.api.runtimeProtocol)
    expect(BOUNDARY_CONTRACT_VERSIONS.apiPdf).toBe(APP_CONTRACT_VERSIONS.api.pdf)
    expect(BOUNDARY_CONTRACT_VERSIONS.i18nLocales).toBe(APP_CONTRACT_VERSIONS.i18n)
    expect(BOUNDARY_CONTRACT_VERSIONS.i18nTypes).toBe(APP_CONTRACT_VERSIONS.i18n)
    expect(BOUNDARY_CONTRACT_VERSIONS.i18nResult).toBe(APP_CONTRACT_VERSIONS.i18n)
    expect(BOUNDARY_CONTRACT_VERSIONS.documentStore).toBe(APP_CONTRACT_VERSIONS.documentStore)
    expect(getBoundaryContractVersion('apiProtocol')).toBe(BOUNDARY_CONTRACT_VERSIONS.apiProtocol)
    expect(CONTRACT_BOUNDARY_REGISTRY.i18nResult.surface).toBe('i18n/contracts/result')
  })

  it('throws explicit mismatch errors when a boundary version drifts', () => {
    expect(() => assertBoundaryContractVersion('i18nResult', 2, 2)).not.toThrow()
    expect(() => assertBoundaryContractVersion('i18nResult', 2, 3)).toThrow(
      'Boundary contract version mismatch.'
    )

    try {
      assertBoundaryContractVersion('i18nResult', 2, 3)
      throw new Error('expected boundary version assertion to fail')
    } catch (error) {
      expect(error).toMatchObject({
        code: 'governance_contract_validation_failed',
        details: {
          kind: 'boundary_contract_version_mismatch',
          sourceCode: 'I18NRESULT_CONTRACT_VERSION_MISMATCH',
          boundary: 'i18nResult',
          expected: 2,
          actual: 3,
        },
      })
    }
  })
})
