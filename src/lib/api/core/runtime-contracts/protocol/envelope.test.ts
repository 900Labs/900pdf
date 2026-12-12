import { describe, expect, it } from 'vitest'
import {
  API_COMPATIBILITY_MANIFEST,
  API_MANIFEST_MISMATCH_CODE,
  API_RUNTIME_PROTOCOL_VERSION,
} from '../../../../contracts/governance/api.js'
import { assertRequestContract, createRequestEnvelope } from './envelope.js'
import { IPC_CONTRACT_VERSION } from './types.js'

describe('runtime contract protocol envelope', () => {
  it('includes compatibility manifest in request envelopes', () => {
    const envelope = createRequestEnvelope('open_file', {
      path: '/tmp/doc.pdf',
      password: null,
    })

    expect(IPC_CONTRACT_VERSION).toBe(API_RUNTIME_PROTOCOL_VERSION)
    expect(envelope.version).toBe(IPC_CONTRACT_VERSION)
    expect(envelope.manifest).toEqual(API_COMPATIBILITY_MANIFEST)
  })

  it('rejects request envelopes with manifest mismatch code', () => {
    const envelope = createRequestEnvelope('open_file', {
      path: '/tmp/doc.pdf',
      password: null,
    })

    const badEnvelope = {
      ...envelope,
      manifest: {
        ...envelope.manifest,
        commandContractVersion: (envelope.manifest.commandContractVersion +
          1) as unknown as typeof envelope.manifest.commandContractVersion,
      },
    }

    try {
      assertRequestContract(badEnvelope)
      throw new Error('expected manifest validation to fail')
    } catch (error) {
      expect(error).toMatchObject({
        code: 'runtime_contract_validation_failed',
        details: {
          kind: 'manifest_mismatch',
          command: 'open_file',
        },
      })
      expect(
        (error as { cause?: { details?: { sourceCode?: unknown } } }).cause?.details
      ).toMatchObject({
        sourceCode: API_MANIFEST_MISMATCH_CODE,
      })
    }
  })
})
