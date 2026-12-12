import {
  BoundaryFailureException,
  createBoundaryFailure,
  type BoundaryFailure,
  type FailureDetails,
} from '../failure.js'

export const GOVERNANCE_CONTRACT_FAILURE_CODE = 'governance_contract_validation_failed' as const

export interface GovernanceContractFailure extends BoundaryFailure<
  typeof GOVERNANCE_CONTRACT_FAILURE_CODE
> {}

export function createGovernanceContractFailure(
  message: string,
  details: FailureDetails,
  cause?: unknown
): GovernanceContractFailure {
  return createBoundaryFailure(GOVERNANCE_CONTRACT_FAILURE_CODE, message, {
    details,
    ...(cause === undefined ? {} : { cause }),
  })
}

export function createGovernanceContractError(
  message: string,
  details: FailureDetails,
  cause?: unknown
): BoundaryFailureException<typeof GOVERNANCE_CONTRACT_FAILURE_CODE> {
  return new BoundaryFailureException(createGovernanceContractFailure(message, details, cause))
}
