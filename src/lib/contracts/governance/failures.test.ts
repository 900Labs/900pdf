import { describe, expect, it } from 'vitest'
import {
  GOVERNANCE_CONTRACT_FAILURE_CODE,
  createGovernanceContractError,
  createGovernanceContractFailure,
} from './failures.js'

describe('contracts/governance/failures', () => {
  it('creates structured governance failures with details and optional cause', () => {
    const cause = new Error('raw mismatch')
    const failure = createGovernanceContractFailure(
      'Contract mismatch.',
      {
        kind: 'boundary_contract_version_mismatch',
        sourceCode: 'API_CONTRACT_VERSION_MISMATCH',
        expected: 1,
        actual: 2,
      },
      cause
    )

    expect(failure).toEqual({
      code: GOVERNANCE_CONTRACT_FAILURE_CODE,
      message: 'Contract mismatch.',
      details: {
        kind: 'boundary_contract_version_mismatch',
        sourceCode: 'API_CONTRACT_VERSION_MISMATCH',
        expected: 1,
        actual: 2,
      },
      cause,
    })
  })

  it('wraps governance failures in boundary exceptions', () => {
    const error = createGovernanceContractError('Contract mismatch.', {
      kind: 'api_compatibility_manifest_mismatch',
      sourceCode: 'IPC_MANIFEST_MISMATCH',
    })

    expect(error).toMatchObject({
      name: 'BoundaryFailureException',
      code: GOVERNANCE_CONTRACT_FAILURE_CODE,
      message: 'Contract mismatch.',
      details: {
        kind: 'api_compatibility_manifest_mismatch',
        sourceCode: 'IPC_MANIFEST_MISMATCH',
      },
    })
  })
})
