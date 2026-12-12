import { afterEach, describe, expect, it, vi } from 'vitest'
import { debounce, throttle } from './timing.js'

afterEach(() => {
  vi.useRealTimers()
})

describe('timing utilities', () => {
  it('debounces calls and supports cancel', () => {
    vi.useFakeTimers()
    const fn = vi.fn<(value: string) => void>()
    const debounced = debounce(fn, 100)

    debounced('a')
    debounced('b')
    vi.advanceTimersByTime(99)
    expect(fn).not.toHaveBeenCalled()

    vi.advanceTimersByTime(1)
    expect(fn).toHaveBeenCalledTimes(1)
    expect(fn).toHaveBeenLastCalledWith('b')

    debounced('c')
    debounced.cancel()
    vi.advanceTimersByTime(200)
    expect(fn).toHaveBeenCalledTimes(1)
  })

  it('throttles rapid calls', () => {
    vi.useFakeTimers()
    vi.setSystemTime(new Date('2026-03-05T12:00:00.000Z'))

    const fn = vi.fn<(value: string) => void>()
    const throttled = throttle(fn, 100)

    throttled('first')
    expect(fn).toHaveBeenCalledTimes(1)
    expect(fn).toHaveBeenLastCalledWith('first')

    throttled('second')
    throttled('third')
    expect(fn).toHaveBeenCalledTimes(1)

    vi.advanceTimersByTime(100)
    expect(fn).toHaveBeenCalledTimes(2)
    expect(fn).toHaveBeenLastCalledWith('third')
  })
})
