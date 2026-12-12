import type { SearchResult } from '$lib/api/pdf/index.js'
import { ok } from '$lib/contracts/result.js'
import type { SearchTransitionResult } from '$lib/stores/ui/index.js'
import {
  countSearchMatches,
  getMatchPageForGlobalIndex,
  getNextMatchIndex,
  getPrevMatchIndex,
} from './search.js'

export interface ViewerSearchWorkflowDeps {
  getActiveDocId?: () => string | null
  searchDocument: (
    docId: string,
    query: string,
    caseSensitive: boolean,
    requestSequence?: number
  ) => Promise<SearchResult[]>
  setSearchResults: (totalMatches: number, currentMatch: number) => SearchTransitionResult
  setSearchError: (message: string) => SearchTransitionResult
  setPage: (page: number) => void
  toErrorMessage: (error: unknown) => string
  logError?: (error: unknown) => void
  logTransitionFailure?: (result: SearchTransitionResult) => void
}

export interface ViewerSearchWorkflow {
  readonly results: readonly SearchResult[]
  cancel: () => void
  runSearch: (
    docId: string | null,
    query: string,
    caseSensitive: boolean
  ) => Promise<SearchTransitionResult>
  nextMatch: (totalMatches: number, currentMatch: number) => SearchTransitionResult
  prevMatch: (totalMatches: number, currentMatch: number) => SearchTransitionResult
}

function reportTransitionFailure(
  deps: ViewerSearchWorkflowDeps,
  transition: SearchTransitionResult
): boolean {
  if (transition.ok) return false
  deps.logTransitionFailure?.(transition)
  return true
}

function navigateToMatchPage(
  deps: ViewerSearchWorkflowDeps,
  results: readonly SearchResult[],
  matchIndex: number
): void {
  const pageIndex = getMatchPageForGlobalIndex(results, matchIndex)
  if (pageIndex !== null) {
    deps.setPage(pageIndex + 1)
  }
}

function publishSearchResults(
  deps: ViewerSearchWorkflowDeps,
  results: readonly SearchResult[],
  currentMatch: number
): SearchTransitionResult {
  const totalMatches = countSearchMatches(results)
  const transition = deps.setSearchResults(totalMatches, currentMatch)
  if (reportTransitionFailure(deps, transition) || totalMatches === 0) {
    return transition
  }

  navigateToMatchPage(deps, results, currentMatch)
  return transition
}

function publishSearchError(
  deps: ViewerSearchWorkflowDeps,
  error: unknown
): SearchTransitionResult {
  const transition = deps.setSearchError(deps.toErrorMessage(error))
  reportTransitionFailure(deps, transition)
  deps.logError?.(error)
  return transition
}

// Safe integer with a wall-clock epoch and a monotonic counter, shared by all
// workflow instances in this webview so delayed IPC cannot revive older work.
let lastSearchSequence = 0
function nextSearchSequence(): number {
  lastSearchSequence = Math.max(lastSearchSequence + 1, Date.now() * 1000)
  return lastSearchSequence
}

export function createViewerSearchWorkflow(deps: ViewerSearchWorkflowDeps): ViewerSearchWorkflow {
  let searchResults: SearchResult[] = []
  let requestId = 0
  let resultsDocId: string | null = null
  let pendingDocId: string | null = null

  function cancel(): void {
    ++requestId
    const docId = pendingDocId
    pendingDocId = null
    searchResults = []
    resultsDocId = null
    if (docId) void deps.searchDocument(docId, '', false, nextSearchSequence()).catch(() => {})
  }

  const isCurrent = (docId: string) => !deps.getActiveDocId || deps.getActiveDocId() === docId

  function replaceResults(results: SearchResult[]): SearchTransitionResult {
    searchResults = results
    return publishSearchResults(deps, results, 0)
  }

  return {
    cancel,
    get results() {
      return resultsDocId && isCurrent(resultsDocId) ? searchResults : []
    },

    async runSearch(docId, query, caseSensitive) {
      const currentRequest = ++requestId
      const trimmedQuery = query.trim()
      resultsDocId = docId
      searchResults = []

      if (!docId || !trimmedQuery) {
        cancel()
        return replaceResults([])
      }

      if (pendingDocId && pendingDocId !== docId) {
        void deps.searchDocument(pendingDocId, '', false, nextSearchSequence()).catch(() => {})
      }
      pendingDocId = docId
      const sequence = nextSearchSequence()

      try {
        const results = await deps.searchDocument(docId, trimmedQuery, caseSensitive, sequence)
        if (currentRequest !== requestId || !isCurrent(docId)) return ok(undefined)
        pendingDocId = null
        return replaceResults(results)
      } catch (error) {
        if (currentRequest !== requestId || !isCurrent(docId)) return ok(undefined)
        pendingDocId = null
        searchResults = []
        return publishSearchError(deps, error)
      }
    },

    nextMatch(totalMatches, currentMatch) {
      if (totalMatches === 0 || !resultsDocId || !isCurrent(resultsDocId)) return ok(undefined)
      const nextMatch = getNextMatchIndex(totalMatches, currentMatch)
      return publishSearchResults(deps, searchResults, nextMatch)
    },

    prevMatch(totalMatches, currentMatch) {
      if (totalMatches === 0 || !resultsDocId || !isCurrent(resultsDocId)) return ok(undefined)
      const prevMatch = getPrevMatchIndex(totalMatches, currentMatch)
      return publishSearchResults(deps, searchResults, prevMatch)
    },
  }
}
