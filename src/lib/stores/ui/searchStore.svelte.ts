import type { SearchState } from './types/search.js'
import { createTransitionMachine } from '$lib/state/transition-machine.js'
import { err, ok, type Result } from '$lib/contracts/result.js'

export interface SearchTransitionDiagnostic {
  readonly code: 'transition_rejected'
  readonly message: string
  readonly from: SearchState['phase']
  readonly to: SearchState['phase']
}

export type SearchTransitionResult = Result<void, SearchTransitionDiagnostic>

interface SearchTransitionOptions {
  readonly clearError?: boolean
}

export class SearchStore {
  search = $state<SearchState>({
    phase: 'idle',
    isOpen: false,
    query: '',
    caseSensitive: false,
    totalMatches: 0,
    currentMatch: 0,
    isSearching: false,
    errorMessage: null,
  })
  transitionDiagnostics = $state<readonly SearchTransitionDiagnostic[]>([])

  private readonly machine = createTransitionMachine<SearchState['phase']>('searchStore', {
    idle: ['searching', 'idle'],
    searching: ['results', 'idle', 'searching'],
    results: ['searching', 'idle', 'results'],
  })

  private createTransitionDiagnostic(
    from: SearchState['phase'],
    to: SearchState['phase']
  ): SearchTransitionDiagnostic {
    return {
      code: 'transition_rejected',
      message: `[searchStore] Invalid state transition "${from}" -> "${to}" ignored`,
      from,
      to,
    }
  }

  private transition(
    phase: SearchState['phase'],
    patch: Partial<SearchState> = {},
    options: SearchTransitionOptions = {}
  ): SearchTransitionResult {
    const currentPhase = this.search.phase
    if (!this.machine.canTransition(currentPhase, phase)) {
      const diagnostic = this.createTransitionDiagnostic(currentPhase, phase)
      this.transitionDiagnostics = Object.freeze(
        [...this.transitionDiagnostics, diagnostic].slice(-10)
      )
      return err(diagnostic)
    }

    this.transitionDiagnostics = []
    this.search = {
      ...this.search,
      ...patch,
      phase,
      isSearching: phase === 'searching',
      errorMessage: Object.prototype.hasOwnProperty.call(patch, 'errorMessage')
        ? (patch.errorMessage ?? null)
        : options.clearError === true
          ? null
          : this.search.errorMessage,
    }
    return ok(undefined)
  }

  private patchCurrentPhase(
    patch: Partial<SearchState>,
    options: SearchTransitionOptions = {}
  ): SearchTransitionResult {
    return this.transition(this.search.phase, patch, options)
  }

  openSearch(initialQuery?: string): SearchTransitionResult {
    const query = initialQuery ?? this.search.query
    const isEmptyQuery = query.trim().length === 0

    if (isEmptyQuery) {
      return this.transition(
        'idle',
        {
          isOpen: true,
          query,
          totalMatches: 0,
          currentMatch: 0,
        },
        { clearError: true }
      )
    }

    return this.patchCurrentPhase(
      {
        isOpen: true,
        query,
      },
      { clearError: true }
    )
  }

  closeSearch(): SearchTransitionResult {
    return this.transition(
      'idle',
      {
        isOpen: false,
        totalMatches: 0,
        currentMatch: 0,
      },
      { clearError: true }
    )
  }

  setSearchQuery(query: string): SearchTransitionResult {
    if (!query.trim()) {
      return this.transition(
        'idle',
        { query, totalMatches: 0, currentMatch: 0 },
        { clearError: true }
      )
    }

    return this.patchCurrentPhase({ query }, { clearError: true })
  }

  toggleCaseSensitive(): SearchTransitionResult {
    return this.patchCurrentPhase(
      {
        caseSensitive: !this.search.caseSensitive,
      },
      { clearError: true }
    )
  }

  setSearchResults(totalMatches: number, currentMatch: number): SearchTransitionResult {
    return this.transition(
      totalMatches > 0 ? 'results' : 'idle',
      { totalMatches, currentMatch },
      { clearError: true }
    )
  }

  setSearchError(message: string): SearchTransitionResult {
    return this.transition('idle', {
      totalMatches: 0,
      currentMatch: 0,
      errorMessage: message,
    })
  }

  setSearching(isSearching: boolean): SearchTransitionResult {
    if (isSearching) {
      return this.transition('searching', {}, { clearError: true })
    }
    const hasMatches = this.search.totalMatches > 0
    return this.transition(hasMatches ? 'results' : 'idle', hasMatches ? {} : { currentMatch: 0 }, {
      clearError: true,
    })
  }
}

export function createSearchStore(): SearchStore {
  return new SearchStore()
}
