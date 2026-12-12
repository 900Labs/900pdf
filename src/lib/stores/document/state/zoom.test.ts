import { describe, expect, it } from 'vitest'
import { ZOOM_PRESETS, ZOOM_STEPS } from './zoom.js'

describe('document/zoom', () => {
  it('keeps ascending zoom steps used by zoom in/out navigation', () => {
    expect(ZOOM_STEPS[0]).toBe(0.1)
    expect(ZOOM_STEPS[ZOOM_STEPS.length - 1]).toBe(4.0)
    expect([...ZOOM_STEPS].sort((a, b) => a - b)).toEqual(ZOOM_STEPS)
  })

  it('publishes both numeric presets and fit-mode presets', () => {
    expect(ZOOM_PRESETS.some(preset => preset.value === 1.0)).toBe(true)
    expect(ZOOM_PRESETS.some(preset => preset.value === 'fit-width')).toBe(true)
    expect(ZOOM_PRESETS.some(preset => preset.value === 'fit-page')).toBe(true)
  })
})
