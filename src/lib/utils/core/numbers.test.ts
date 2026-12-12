import { describe, expect, it } from 'vitest'
import { clamp } from './numbers.js'

describe('numbers utilities', () => {
  it('clamps values between bounds', () => {
    expect(clamp(12, 0, 10)).toBe(10)
    expect(clamp(-1, 0, 10)).toBe(0)
    expect(clamp(4, 0, 10)).toBe(4)
  })
})
