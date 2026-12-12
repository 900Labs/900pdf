import {
  runOperationResult,
  toErrorMessage,
  type OperationResult,
  type StoreOperationFailure,
} from './operation.js'

export interface OperationUIContext {
  readonly errorLabel: string
  readonly setLastError?: (message: string | null) => void
  readonly setLoading?: (loading: boolean) => void
  readonly reportError?: (label: string, error: StoreOperationFailure) => void
}

interface OperationRunOptions {
  readonly loading?: boolean
}

export function runOperationWithUIResult<T>(
  run: () => T | Promise<T>,
  context?: OperationUIContext,
  options: OperationRunOptions = {}
): Promise<OperationResult<T>> {
  if (options.loading) {
    context?.setLoading?.(true)
  }
  context?.setLastError?.(null)

  return runOperationResult(run)
    .then(result => {
      if (!result.ok && context != null) {
        context.setLastError?.(toErrorMessage(result.error))
        context.reportError?.(context.errorLabel, result.error)
      }
      return result
    })
    .finally(() => {
      if (options.loading) {
        context?.setLoading?.(false)
      }
    })
}
