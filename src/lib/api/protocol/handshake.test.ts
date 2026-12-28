import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  API_COMPATIBILITY_MANIFEST,
  API_MANIFEST_MISMATCH_CODE,
  API_RUNTIME_PROTOCOL_VERSION,
} from '$lib/contracts/governance/api.js'

const invokeMock = vi.fn()
const resultGuardMock = vi.fn()
const schemaHandshakeMock = vi.fn()

vi.mock('@tauri-apps/api', () => ({
  core: {
    invoke: (...args: unknown[]) => invokeMock(...args),
  },
}))

vi.mock('../core/runtime-contracts/validation/schema-registry.js', () => ({
  assertRuntimeSchemaHandshake: () => schemaHandshakeMock(),
  getCommandSchema: () => ({
    result: (value: unknown) => resultGuardMock(value),
  }),
}))

function loadHandshakeModule() {
  vi.resetModules()
  return import('./handshake.js')
}

describe('api protocol handshake', () => {
  beforeEach(() => {
    invokeMock.mockReset()
    resultGuardMock.mockReset()
    resultGuardMock.mockReturnValue(true)
    schemaHandshakeMock.mockReset()
  })

  it('loads and validates the runtime manifest shape', async () => {
    const manifest = {
      commandContractVersion: API_COMPATIBILITY_MANIFEST.commandContractVersion,
      pdfContractVersion: API_COMPATIBILITY_MANIFEST.pdfContractVersion,
      runtimeProtocolVersion: API_RUNTIME_PROTOCOL_VERSION,
    }
    invokeMock.mockResolvedValue(manifest)

    const { fetchApiCompatibilityManifest } = await loadHandshakeModule()
    await expect(fetchApiCompatibilityManifest()).resolves.toEqual(manifest)
    expect(invokeMock).toHaveBeenCalledWith('get_api_contract_manifest')
    expect(schemaHandshakeMock).toHaveBeenCalledTimes(1)
    expect(resultGuardMock).toHaveBeenCalledWith(manifest)
  })

  it('rejects invalid manifest payloads before contract comparison', async () => {
    invokeMock.mockResolvedValue({ invalid: true })
    resultGuardMock.mockReturnValue(false)

    const { fetchApiCompatibilityManifest } = await loadHandshakeModule()
    await expect(fetchApiCompatibilityManifest()).rejects.toMatchObject({
      code: 'runtime_contract_validation_failed',
      details: {
        kind: 'compatibility_manifest_payload_invalid',
        command: 'get_api_contract_manifest',
      },
    })
  })

  it('caches a successful compatibility contract assertion', async () => {
    invokeMock.mockResolvedValue({
      commandContractVersion: API_COMPATIBILITY_MANIFEST.commandContractVersion,
      pdfContractVersion: API_COMPATIBILITY_MANIFEST.pdfContractVersion,
      runtimeProtocolVersion: API_RUNTIME_PROTOCOL_VERSION,
    })

    const { assertApiCompatibilityContract } = await loadHandshakeModule()
    await assertApiCompatibilityContract()
    await assertApiCompatibilityContract()

    expect(invokeMock).toHaveBeenCalledTimes(1)
  })

  it.each([
    { commandContractVersion: 20, pdfContractVersion: 21 },
    { commandContractVersion: 19, pdfContractVersion: 20 },
    { commandContractVersion: 18, pdfContractVersion: 19 },
    { commandContractVersion: 17, pdfContractVersion: 18 },
    { commandContractVersion: 16, pdfContractVersion: 17 },
    { commandContractVersion: 15, pdfContractVersion: 16 },
    { commandContractVersion: 14, pdfContractVersion: 15 },
    { commandContractVersion: 13, pdfContractVersion: 14 },
    { commandContractVersion: 12, pdfContractVersion: 13 },
    { commandContractVersion: 11, pdfContractVersion: 12 },
    { commandContractVersion: 10, pdfContractVersion: 11 },
    { commandContractVersion: 9, pdfContractVersion: 10 },
    { commandContractVersion: 8, pdfContractVersion: 9 },
    { commandContractVersion: 7, pdfContractVersion: 8 },
    { commandContractVersion: 6, pdfContractVersion: 7 },
    { commandContractVersion: 5, pdfContractVersion: 6 },
    { commandContractVersion: 4, pdfContractVersion: 5 },
    { commandContractVersion: 3, pdfContractVersion: 4 },
    { commandContractVersion: 2, pdfContractVersion: 3 },
    { commandContractVersion: 1, pdfContractVersion: 2 },
    { commandContractVersion: 1, pdfContractVersion: 3 },
    { commandContractVersion: 2, pdfContractVersion: 2 },
  ])('rejects older native contracts: %o', async versions => {
    invokeMock.mockResolvedValue({ ...versions, runtimeProtocolVersion: 1 })

    const { assertApiCompatibilityContract } = await loadHandshakeModule()
    await expect(assertApiCompatibilityContract()).rejects.toMatchObject({
      code: 'runtime_contract_validation_failed',
      details: {
        kind: 'compatibility_manifest_mismatch',
        sourceCode: API_MANIFEST_MISMATCH_CODE,
        ...versions,
      },
    })
  })

  it('reports manifest mismatches with the compatibility code', async () => {
    invokeMock.mockResolvedValue({
      commandContractVersion: API_COMPATIBILITY_MANIFEST.commandContractVersion + 1,
      pdfContractVersion: API_COMPATIBILITY_MANIFEST.pdfContractVersion,
      runtimeProtocolVersion: API_RUNTIME_PROTOCOL_VERSION,
    })

    const { assertApiCompatibilityContract } = await loadHandshakeModule()
    await expect(assertApiCompatibilityContract()).rejects.toMatchObject({
      code: 'runtime_contract_validation_failed',
      details: {
        kind: 'compatibility_manifest_mismatch',
        sourceCode: API_MANIFEST_MISMATCH_CODE,
      },
    })
  })
})
