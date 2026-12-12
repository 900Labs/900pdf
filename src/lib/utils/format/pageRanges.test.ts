import { describe, expect, it } from 'vitest'
import {
  formatPageRange,
  indicesToContiguousRanges,
  indicesToRangeString,
  isValidPageRange,
  parsePageRanges,
} from './pageRanges.js'

describe('page range utilities', () => {
  it('formats page ranges', () => {
    expect(formatPageRange(3, 3)).toBe('3')
    expect(formatPageRange(2, 7)).toBe('2–7')
  })

  it('validates range expressions', () => {
    expect(isValidPageRange('1-3, 5, 8-10', 12)).toBe(true)
    expect(isValidPageRange('0-3', 12)).toBe(false)
    expect(isValidPageRange('5-3', 12)).toBe(false)
    expect(isValidPageRange('2-20', 12)).toBe(false)
  })

  it('parses page ranges into sorted unique 0-based indices', () => {
    expect(parsePageRanges('1-3, 2, 5', 10)).toEqual([0, 1, 2, 4])
    expect(parsePageRanges('bad', 10)).toEqual([])
  })

  it('converts indices back to compact range string', () => {
    expect(indicesToRangeString([0, 1, 2, 4, 6, 7])).toBe('1–3, 5, 7–8')
    expect(indicesToRangeString([])).toBe('')
  })

  it('groups unsorted duplicate indices into contiguous 0-based ranges', () => {
    expect(indicesToContiguousRanges([4, 0, 1, 1, 2, 7, 6])).toEqual([
      { start: 0, end: 2 },
      { start: 4, end: 4 },
      { start: 6, end: 7 },
    ])
    expect(indicesToContiguousRanges([])).toEqual([])
  })
})
