export interface ModalOperationWorkflowOptions {
  readonly setWorking: (next: boolean) => void
  readonly resetFeedback: () => void
  readonly run: () => Promise<void>
  readonly onError: (error: unknown) => void
  readonly finish?: () => void
}

export function runModalOperationWorkflow({
  setWorking,
  resetFeedback,
  run,
  onError,
  finish,
}: ModalOperationWorkflowOptions): Promise<void> {
  setWorking(true)
  resetFeedback()

  const finishWorkflow = (): void => {
    finish?.()
    setWorking(false)
  }

  try {
    return run()
      .catch(error => {
        onError(error)
      })
      .finally(finishWorkflow)
  } catch (error) {
    return Promise.resolve()
      .then(() => onError(error))
      .finally(finishWorkflow)
  }
}
