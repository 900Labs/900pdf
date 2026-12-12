import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import { clearStubbedGlobals, resetModulesWithSvelteGlobals } from '$lib/test/module-harness.js'

async function loadSearchStore() {
  resetModulesWithSvelteGlobals({ derived: true })
  const module = await import('./searchStore.js')
  return module.SearchStore
}

beforeEach(() => {
  clearStubbedGlobals()
})

afterEach(() => {
  clearStubbedGlobals()
})

describe('SearchStore', () => {
  it('opens search and resets result counters when query is empty', async () => {
    const SearchStore = await loadSearchStore()
    const store = new SearchStore()
    store.setSearchResults(4, 2)

    store.openSearch('   ')

    expect(store.search.isOpen).toBe(true)
    expect(store.search.phase).toBe('idle')
    expect(store.search.totalMatches).toBe(0)
    expect(store.search.currentMatch).toBe(0)
  })

  it('updates query and case sensitivity', async () => {
    const SearchStore = await loadSearchStore()
    const store = new SearchStore()
    store.openSearch()

    store.setSearchQuery('Invoice')
    store.toggleCaseSensitive()

    expect(store.search.query).toBe('Invoice')
    expect(store.search.caseSensitive).toBe(true)
  })

  it('moves to results phase when matches are present', async () => {
    const SearchStore = await loadSearchStore()
    const store = new SearchStore()
    store.setSearching(true)

    store.setSearchResults(7, 3)

    expect(store.search.phase).toBe('results')
    expect(store.search.isSearching).toBe(false)
    expect(store.search.totalMatches).toBe(7)
    expect(store.search.currentMatch).toBe(3)
  })

  it('enters and exits searching state based on current match data', async () => {
    const SearchStore = await loadSearchStore()
    const store = new SearchStore()
    store.setSearching(true)
    store.setSearchResults(2, 1)

    store.setSearching(true)
    expect(store.search.phase).toBe('searching')
    expect(store.search.isSearching).toBe(true)

    store.setSearching(false)
    expect(store.search.phase).toBe('results')
    expect(store.search.isSearching).toBe(false)
    expect(store.search.currentMatch).toBe(1)
  })

  it('clears result position when leaving search with no matches', async () => {
    const SearchStore = await loadSearchStore()
    const store = new SearchStore()
    store.openSearch('draft')
    store.setSearchResults(0, 5)

    store.setSearching(true)
    store.setSearching(false)

    expect(store.search.phase).toBe('idle')
    expect(store.search.currentMatch).toBe(0)
    expect(store.search.totalMatches).toBe(0)
  })

  it('closes search and clears result counters', async () => {
    const SearchStore = await loadSearchStore()
    const store = new SearchStore()
    store.openSearch('plan')
    store.setSearchResults(3, 2)

    store.closeSearch()

    expect(store.search.isOpen).toBe(false)
    expect(store.search.phase).toBe('idle')
    expect(store.search.totalMatches).toBe(0)
    expect(store.search.currentMatch).toBe(0)
  })

  it('records search errors in state until the next transition', async () => {
    const SearchStore = await loadSearchStore()
    const store = new SearchStore()
    store.setSearching(true)

    const result = store.setSearchError('search backend unavailable')

    expect(result.ok).toBe(true)
    expect(store.search.phase).toBe('idle')
    expect(store.search.isSearching).toBe(false)
    expect(store.search.errorMessage).toBe('search backend unavailable')

    store.setSearchQuery('invoice')
    expect(store.search.errorMessage).toBeNull()
  })

  it('returns transition diagnostics without callback readback', async () => {
    const SearchStore = await loadSearchStore()
    const store = new SearchStore()

    const result = store.setSearchResults(1, 0)

    expect(result.ok).toBe(false)
    if (!result.ok) {
      expect(result.error).toEqual({
        code: 'transition_rejected',
        message: '[searchStore] Invalid state transition "idle" -> "results" ignored',
        from: 'idle',
        to: 'results',
      })
    }
    expect(store.transitionDiagnostics).toHaveLength(1)
  })
})
