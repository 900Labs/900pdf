import type { SearchResult } from '$lib/api/pdf/index.js'

export function countSearchMatches(results: readonly SearchResult[]): number {
  return results.reduce((sum, result) => sum + result.bounds.length, 0)
}

export function getMatchPageForGlobalIndex(
  results: readonly SearchResult[],
  globalMatchIndex: number
): number | null {
  let offset = 0
  for (const result of results) {
    const matchesOnPage = result.bounds.length
    if (globalMatchIndex < offset + matchesOnPage) {
      return result.pageIndex
    }
    offset += matchesOnPage
  }
  return null
}

export function getNextMatchIndex(totalMatches: number, currentMatch: number): number {
  return (currentMatch + 1) % totalMatches
}

export function getPrevMatchIndex(totalMatches: number, currentMatch: number): number {
  return (currentMatch - 1 + totalMatches) % totalMatches
}
