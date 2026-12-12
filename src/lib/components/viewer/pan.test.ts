import { describe, expect, it } from 'vitest'
import { applyPanDelta, getPanDelta } from './pan.js'

describe('viewer pan helpers', () => {
  it('converts hand-drag movement into scroll deltas', () => {
    expect(getPanDelta({ x: 120, y: 90 }, { x: 100, y: 130 })).toEqual({
      x: 20,
      y: -40,
    })
  })

  it('applies deltas to scrollable viewer state', () => {
    const target = { scrollLeft: 10, scrollTop: 25 }

    applyPanDelta(target, { x: 15, y: -5 })

    expect(target).toEqual({ scrollLeft: 25, scrollTop: 20 })
  })
})
