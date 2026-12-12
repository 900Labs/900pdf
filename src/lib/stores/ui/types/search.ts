export interface SearchState {
  phase: 'idle' | 'searching' | 'results'
  isOpen: boolean
  query: string
  caseSensitive: boolean
  totalMatches: number
  currentMatch: number
  isSearching: boolean
  errorMessage: string | null
}
