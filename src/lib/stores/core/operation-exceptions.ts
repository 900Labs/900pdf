import { BoundaryFailureException, type FailureDetails } from '$lib/contracts/failure.js'
import {
  createStoreOperationFailure,
  type OperationResult,
  type StoreOperationFailure,
  type StoreOperationFailureCode,
} from './operation.js'

export class StoreOperationException extends BoundaryFailureException<StoreOperationFailureCode> {
  constructor(failure: StoreOperationFailure) {
    super(failure)
    this.name = 'StoreOperationException'
  }
}

export function createStoreOperationException(
  message: string,
  options: {
    readonly code?: StoreOperationFailureCode
    readonly cause?: unknown
    readonly details?: FailureDetails
  } = {}
): StoreOperationException {
  return new StoreOperationException(createStoreOperationFailure(message, options))
}

export function toStoreOperationException(failure: StoreOperationFailure): StoreOperationException {
  return new StoreOperationException(failure)
}

export function requireOperationValue<T>(result: OperationResult<T>): T {
  if (result.ok) {
    return result.value
  }

  throw toStoreOperationException(result.error)
}
