import { describe, expect, it, vi } from 'vitest'
import { runModalOperationWorkflow } from './operationWorkflow.js'

describe('runModalOperationWorkflow', () => {
  it('sets working state around successful operations', async () => {
    const transitions: boolean[] = []
    const sequence: string[] = []
    const resetFeedback = vi.fn(() => {
      sequence.push('reset')
    })
    const run = vi.fn(async () => {
      sequence.push('run')
    })
    const onError = vi.fn()

    await runModalOperationWorkflow({
      setWorking: next => transitions.push(next),
      resetFeedback,
      run,
      onError,
    })

    expect(transitions).toEqual([true, false])
    expect(sequence).toEqual(['reset', 'run'])
    expect(onError).not.toHaveBeenCalled()
  })

  it('reports operation errors and still clears working state', async () => {
    const transitions: boolean[] = []
    const error = new Error('failed')
    const onError = vi.fn()
    const finish = vi.fn()

    await runModalOperationWorkflow({
      setWorking: next => transitions.push(next),
      resetFeedback: vi.fn(),
      run: vi.fn().mockRejectedValue(error),
      onError,
      finish,
    })

    expect(onError).toHaveBeenCalledWith(error)
    expect(finish).toHaveBeenCalledOnce()
    expect(transitions).toEqual([true, false])
  })
})
