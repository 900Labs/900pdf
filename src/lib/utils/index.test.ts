import { describe, expect, it } from 'vitest'
import * as utils from './index.js'

describe('utils index entrypoint', () => {
  it('re-exports the supported utility boundary', () => {
    expect(typeof utils.generateId).toBe('function')
    expect(typeof utils.clamp).toBe('function')
    expect(typeof utils.debounce).toBe('function')
    expect(typeof utils.throttle).toBe('function')
    expect(typeof utils.formatDate).toBe('function')
    expect(typeof utils.formatFileSize).toBe('function')
    expect(typeof utils.formatZoomPercent).toBe('function')
    expect(typeof utils.formatShortcut).toBe('function')
    expect(typeof utils.matchesShortcut).toBe('function')
    expect(typeof utils.basename).toBe('function')
    expect(typeof utils.stripExtension).toBe('function')
    expect(typeof utils.hexToRgba).toBe('function')
    expect(typeof utils.formatPageRange).toBe('function')
    expect(typeof utils.parsePageRanges).toBe('function')
    expect(typeof utils.isValidPageRange).toBe('function')
    expect(typeof utils.indicesToRangeString).toBe('function')
  })
})
