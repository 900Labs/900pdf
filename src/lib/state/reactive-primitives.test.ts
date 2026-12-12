import { afterEach, describe, expect, it, vi } from 'vitest'
import { reactiveDerived, reactiveState } from './reactive-primitives.js'

const originalState = (globalThis as Record<string, unknown>).$state
const originalDerived = (globalThis as Record<string, unknown>).$derived

function restoreReactiveGlobals(): void {
  const globals = globalThis as Record<string, unknown>

  if (originalState === undefined) {
    delete globals.$state
  } else {
    globals.$state = originalState
  }

  if (originalDerived === undefined) {
    delete globals.$derived
  } else {
    globals.$derived = originalDerived
  }
}

describe('state/reactive-primitives', () => {
  afterEach(() => {
    restoreReactiveGlobals()
  })

  it('falls back to identity when Svelte reactive globals are unavailable', () => {
    const globals = globalThis as Record<string, unknown>
    delete globals.$state
    delete globals.$derived

    expect(reactiveState({ count: 1 })).toEqual({ count: 1 })
    expect(reactiveDerived('value')).toBe('value')
  })

  it('delegates to provided $state and $derived globals when available', () => {
    const stateMock = vi.fn((value: number) => value + 1)
    const derivedMock = vi.fn((value: string) => value.toUpperCase())
    const globals = globalThis as Record<string, unknown>

    globals.$state = stateMock
    globals.$derived = derivedMock

    expect(reactiveState(2)).toBe(3)
    expect(reactiveDerived('ok')).toBe('OK')
    expect(stateMock).toHaveBeenCalledWith(2)
    expect(derivedMock).toHaveBeenCalledWith('ok')
  })
})
