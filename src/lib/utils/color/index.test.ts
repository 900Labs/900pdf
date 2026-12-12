import { describe, expect, it } from 'vitest'
import { hexToRgba } from './index.js'

describe('color utilities', () => {
  it('converts hex to rgba with clamped alpha and passthrough for invalid values', () => {
    expect(hexToRgba('#20808d', 0.4)).toBe('rgba(32, 128, 141, 0.4)')
    expect(hexToRgba('20808d', 5)).toBe('rgba(32, 128, 141, 1)')
    expect(hexToRgba('bad')).toBe('bad')
  })
})
