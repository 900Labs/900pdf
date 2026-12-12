import { describe, expect, it, vi } from 'vitest'
import { createTransitionMachine } from './transition-machine.js'

describe('transition machine', () => {
  it('accepts configured transitions', () => {
    const machine = createTransitionMachine('testMachine', {
      idle: ['loading'],
      loading: ['idle', 'ready'],
      ready: ['loading'],
    } as const)

    expect(machine.canTransition('idle', 'loading')).toBe(true)
    expect(machine.canTransition('idle', 'ready')).toBe(false)
  })

  it('rejects invalid transitions and notifies caller', () => {
    const machine = createTransitionMachine('testMachine', {
      idle: ['loading'],
      loading: ['idle', 'ready'],
      ready: ['loading'],
    } as const)
    const notify = vi.fn()

    const accepted = machine.transition('idle', 'ready', notify)

    expect(accepted).toBe(false)
    expect(notify).toHaveBeenCalledTimes(1)
    expect(notify.mock.calls[0][0]).toContain('Invalid state transition')
  })
})
