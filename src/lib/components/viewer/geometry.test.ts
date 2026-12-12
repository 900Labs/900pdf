import { describe, expect, it } from 'vitest'
import {
  getFitZoom,
  getPageDisplayHeight,
  getPageDisplayWidth,
  getPageScrollTop,
  getViewportCenterPage,
  getVisiblePages,
} from './geometry.js'

describe('viewer geometry helpers', () => {
  it('calculates page display size from PDF points and zoom', () => {
    const dimensions = { width: 612, height: 792 }

    expect(getPageDisplayWidth(dimensions, 900, 1)).toBe(816)
    expect(getPageDisplayHeight(dimensions, 816, 1)).toBe(1056)
  })

  it('uses stable fallback dimensions before page metadata is loaded', () => {
    expect(getPageDisplayWidth(undefined, 900, 1)).toBe(836)
    expect(getPageDisplayHeight(undefined, 836, 1)).toBe(1182)
  })

  it('calculates fit-width and fit-page zoom against viewer bounds', () => {
    const dimensions = { width: 612, height: 792 }

    expect(getFitZoom('fit-width', dimensions, 880, 900)).toBeCloseTo(1)
    expect(getFitZoom('fit-page', dimensions, 880, 900)).toBeCloseTo(0.7917, 4)
    expect(getFitZoom('fit-width', undefined, 880, 900)).toBeNull()
  })

  it('maps pages to scroll positions', () => {
    expect(getPageScrollTop(1, () => 1000)).toBe(32)
    expect(getPageScrollTop(3, () => 1000)).toBe(2080)
  })

  it('returns visible pages with buffer pages', () => {
    const pages = getVisiblePages({
      pageCount: 5,
      scrollTop: 1100,
      viewerHeight: 700,
      getPageHeight: () => 1000,
    })

    expect(Array.from(pages).sort((a, b) => a - b)).toEqual([0, 1, 2])
  })

  it('maps viewport center to a 1-based current page', () => {
    expect(
      getViewportCenterPage({
        pageCount: 3,
        scrollTop: 1100,
        viewerHeight: 700,
        getPageHeight: () => 1000,
      })
    ).toBe(2)
  })
})
