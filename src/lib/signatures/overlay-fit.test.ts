import { describe, expect, it } from 'vitest'
import { overlayTextSize } from './overlay-fit.js'

describe('overlay text fitting', () => {
  it('uses the different advances of wide and narrow letters', () => {
    expect(overlayTextSize('stamp', 'WWWWW', 20, 40)).toBe(3.389)
    expect(overlayTextSize('stamp', 'iiiiii', 20, 40)).toBe(9.592)
    expect(overlayTextSize('initials', 'WWWWW', 20, 40)).toBe(3.841)
  })

  it('measures WinAnsi accents and preserves fitting text at the role size', () => {
    expect(overlayTextSize('stamp', 'Café', 20, 40)).toBe(7.383)
    expect(overlayTextSize('signature', 'Café', 100, 40)).toBe(18.4)
    expect(overlayTextSize('stamp', 'A\nB', 100, 40)).toBe(overlayTextSize('stamp', 'A B', 100, 40))
  })

  it('fits a default watermark to a narrow visible crop and limits height', () => {
    const size = overlayTextSize('watermark', 'Confidential', 24, 40)
    expect(size).toBeGreaterThan(1)
    expect(size).toBeLessThan(18)
    expect(overlayTextSize('watermark', 'I', 100, 5)).toBe(5)
  })
})
