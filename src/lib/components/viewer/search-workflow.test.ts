import { describe, expect, it, vi } from 'vitest'
import type { SearchResult } from '$lib/api/pdf/index.js'
import { err, ok } from '$lib/contracts/result.js'
import type { SearchTransitionDiagnostic } from '$lib/stores/ui/index.js'
import { createViewerSearchWorkflow } from './search-workflow.js'

const RESULTS: SearchResult[] = [
  {
    pageIndex: 2,
    text: 'needle',
    bounds: [
      { x: 1, y: 2, width: 3, height: 4 },
      { x: 5, y: 6, width: 7, height: 8 },
    ],
  },
]

function deferred<T>() {
  let resolve!: (value: T) => void
  const promise = new Promise<T>(done => {
    resolve = done
  })
  return { promise, resolve }
}

describe('viewer search workflow', () => {
  it('publishes search totals and navigates to the first matching page', async () => {
    const setSearchResults = vi.fn().mockReturnValue(ok(undefined))
    const setPage = vi.fn()
    const workflow = createViewerSearchWorkflow({
      searchDocument: vi.fn().mockResolvedValue(RESULTS),
      setSearchResults,
      setSearchError: vi.fn().mockReturnValue(ok(undefined)),
      setPage,
      toErrorMessage: error => String(error),
    })

    await workflow.runSearch('doc-1', ' needle ', false)

    expect(setSearchResults).toHaveBeenCalledWith(2, 0)
    expect(setPage).toHaveBeenCalledWith(3)
    expect(workflow.results).toEqual(RESULTS)
  })

  it('ignores stale async search results', async () => {
    const first = deferred<SearchResult[]>()
    const setSearchResults = vi.fn().mockReturnValue(ok(undefined))
    const searchDocument = vi.fn().mockReturnValueOnce(first.promise).mockResolvedValueOnce([])

    const workflow = createViewerSearchWorkflow({
      searchDocument,
      setSearchResults,
      setSearchError: vi.fn().mockReturnValue(ok(undefined)),
      setPage: vi.fn(),
      toErrorMessage: error => String(error),
    })

    const firstSearch = workflow.runSearch('doc-1', 'older', false)
    await workflow.runSearch('doc-1', 'newer', false)
    first.resolve(RESULTS)
    await firstSearch

    expect(setSearchResults).toHaveBeenCalledTimes(1)
    expect(setSearchResults).toHaveBeenCalledWith(0, 0)
    expect(workflow.results).toEqual([])
  })

  it('ignores a search that finishes after the active document changes', async () => {
    const pending = deferred<SearchResult[]>()
    let activeDocId = 'doc-1'
    const setPage = vi.fn()
    const setSearchResults = vi.fn().mockReturnValue(ok(undefined))
    const workflow = createViewerSearchWorkflow({
      getActiveDocId: () => activeDocId,
      searchDocument: vi.fn().mockReturnValue(pending.promise),
      setSearchResults,
      setSearchError: vi.fn().mockReturnValue(ok(undefined)),
      setPage,
      toErrorMessage: String,
    })
    const search = workflow.runSearch('doc-1', 'needle', false)
    activeDocId = 'doc-2'
    pending.resolve(RESULTS)
    await search
    expect(setPage).not.toHaveBeenCalled()
    expect(setSearchResults).not.toHaveBeenCalled()
    expect(workflow.results).toEqual([])
  })

  it('cancels a pending search when cleared or closed', async () => {
    const pending = deferred<SearchResult[]>()
    const searchDocument = vi.fn().mockReturnValueOnce(pending.promise).mockResolvedValue([])
    const setPage = vi.fn()
    const workflow = createViewerSearchWorkflow({
      searchDocument,
      setSearchResults: vi.fn().mockReturnValue(ok(undefined)),
      setSearchError: vi.fn().mockReturnValue(ok(undefined)),
      setPage,
      toErrorMessage: String,
    })
    const search = workflow.runSearch('doc-1', 'needle', false)
    workflow.cancel()
    expect(searchDocument).toHaveBeenCalledTimes(2)
    expect(searchDocument.mock.calls[1].slice(0, 3)).toEqual(['doc-1', '', false])
    expect(searchDocument.mock.calls[1][3]).toBeGreaterThan(searchDocument.mock.calls[0][3])
    pending.resolve(RESULTS)
    await search
    expect(setPage).not.toHaveBeenCalled()
  })

  it('navigates between published matches', async () => {
    const setSearchResults = vi.fn().mockReturnValue(ok(undefined))
    const setPage = vi.fn()
    const workflow = createViewerSearchWorkflow({
      searchDocument: vi.fn().mockResolvedValue(RESULTS),
      setSearchResults,
      setSearchError: vi.fn().mockReturnValue(ok(undefined)),
      setPage,
      toErrorMessage: error => String(error),
    })

    await workflow.runSearch('doc-1', 'needle', false)
    workflow.nextMatch(2, 0)
    workflow.prevMatch(2, 1)

    expect(setSearchResults).toHaveBeenLastCalledWith(2, 0)
    expect(setPage).toHaveBeenLastCalledWith(3)
  })

  it('publishes backend search errors', async () => {
    const setSearchError = vi.fn().mockReturnValue(ok(undefined))
    const logError = vi.fn()
    const workflow = createViewerSearchWorkflow({
      searchDocument: vi.fn().mockRejectedValue(new Error('backend unavailable')),
      setSearchResults: vi.fn().mockReturnValue(ok(undefined)),
      setSearchError,
      setPage: vi.fn(),
      toErrorMessage: error => (error instanceof Error ? error.message : String(error)),
      logError,
    })

    await workflow.runSearch('doc-1', 'needle', false)

    expect(setSearchError).toHaveBeenCalledWith('backend unavailable')
    expect(logError).toHaveBeenCalled()
    expect(workflow.results).toEqual([])
  })

  it('returns and logs rejected search transition results', async () => {
    const diagnostic: SearchTransitionDiagnostic = {
      code: 'transition_rejected',
      message: '[searchStore] Invalid state transition "idle" -> "results" ignored',
      from: 'idle',
      to: 'results',
    }
    const rejected = err<void, SearchTransitionDiagnostic>(diagnostic)
    const logTransitionFailure = vi.fn()
    const workflow = createViewerSearchWorkflow({
      searchDocument: vi.fn().mockResolvedValue(RESULTS),
      setSearchResults: vi.fn().mockReturnValue(rejected),
      setSearchError: vi.fn().mockReturnValue(ok(undefined)),
      setPage: vi.fn(),
      toErrorMessage: error => String(error),
      logTransitionFailure,
    })

    const result = await workflow.runSearch('doc-1', 'needle', false)

    expect(result).toBe(rejected)
    expect(logTransitionFailure).toHaveBeenCalledWith(rejected)
  })
})
