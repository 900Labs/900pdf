import { describe, expect, it, vi } from 'vitest'
import { rejectInvalidTransition } from './transition-policy.js'

describe('state/transition-policy', () => {
  it('builds a rejection payload and notifies with contextual message', () => {
    const notify = vi.fn()
    const event = {
      machine: 'searchStore',
      from: 'idle',
      to: 'stale',
    } as const

    const rejection = rejectInvalidTransition(event, notify)

    expect(rejection).toEqual({
      ok: false,
      message: '[searchStore] Invalid state transition "idle" -> "stale" ignored',
      event,
    })
    expect(notify).toHaveBeenCalledWith(
      '[searchStore] Invalid state transition "idle" -> "stale" ignored'
    )
  })
})
