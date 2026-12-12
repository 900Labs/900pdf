import { describe, expect, it } from 'vitest'
import {
  clampDocumentPage,
  clampDocumentZoom,
  getNextZoomInLevel,
  getNextZoomOutLevel,
} from './navigation.js'

describe('document navigation helpers', () => {
  it('clamps page numbers to the available document bounds', () => {
    expect(clampDocumentPage(0.2, 5)).toBe(1)
    expect(clampDocumentPage(4.6, 5)).toBe(5)
    expect(clampDocumentPage(99, 5)).toBe(5)
  })

  it('clamps zoom levels to the supported range', () => {
    expect(clampDocumentZoom(0.01)).toBe(0.1)
    expect(clampDocumentZoom(1.25)).toBe(1.25)
    expect(clampDocumentZoom(42)).toBe(10.0)
  })

  it('steps zoom in and out using the preset ladder', () => {
    expect(getNextZoomInLevel(1.0)).toBe(1.25)
    expect(getNextZoomInLevel(9.9)).toBe(4.0)
    expect(getNextZoomOutLevel(1.0)).toBe(0.75)
    expect(getNextZoomOutLevel(0.05)).toBe(0.1)
  })
})
