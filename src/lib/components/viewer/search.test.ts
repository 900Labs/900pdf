import { describe, expect, it } from 'vitest'
import type { SearchResult } from '$lib/api/pdf/index.js'
import {
  countSearchMatches,
  getMatchPageForGlobalIndex,
  getNextMatchIndex,
  getPrevMatchIndex,
} from './search.js'

const SEARCH_RESULTS: SearchResult[] = [
  {
    pageIndex: 0,
    text: 'first',
    bounds: [
      { x: 1, y: 1, width: 10, height: 10 },
      { x: 2, y: 2, width: 10, height: 10 },
    ],
  },
  {
    pageIndex: 3,
    text: 'second',
    bounds: [{ x: 3, y: 3, width: 10, height: 10 }],
  },
]

describe('viewer search helpers', () => {
  it('counts matches across pages', () => {
    expect(countSearchMatches(SEARCH_RESULTS)).toBe(3)
  })

  it('maps a global match index back to its page', () => {
    expect(getMatchPageForGlobalIndex(SEARCH_RESULTS, 0)).toBe(0)
    expect(getMatchPageForGlobalIndex(SEARCH_RESULTS, 1)).toBe(0)
    expect(getMatchPageForGlobalIndex(SEARCH_RESULTS, 2)).toBe(3)
    expect(getMatchPageForGlobalIndex(SEARCH_RESULTS, 3)).toBeNull()
  })

  it('wraps search navigation indices', () => {
    expect(getNextMatchIndex(3, 0)).toBe(1)
    expect(getNextMatchIndex(3, 2)).toBe(0)
    expect(getPrevMatchIndex(3, 0)).toBe(2)
    expect(getPrevMatchIndex(3, 2)).toBe(1)
  })
})
