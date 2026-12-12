<script lang="ts">
  import { onMount, onDestroy } from 'svelte'
  import { searchStore } from '$lib/stores/ui/index.js'
  import type { SearchTransitionResult } from '$lib/stores/ui/index.js'
  import { t } from '$lib/i18n/index.js'
  import { debounce } from '$lib/utils/core/timing.js'

  // ── Props ───────────────────────────────────────────────────────────────────
  interface Props {
    docId: string | null
    onClose: () => void
    onCancelSearch: () => void
    onSearch: (query: string, caseSensitive: boolean) => Promise<void>
    onNextMatch: () => void
    onPrevMatch: () => void
  }

  const { docId, onClose, onCancelSearch, onSearch, onNextMatch, onPrevMatch }: Props = $props()

  // ── Local state ─────────────────────────────────────────────────────────────

  let inputEl: HTMLInputElement | null = null

  // ── Derived ─────────────────────────────────────────────────────────────────

  const hasResults = $derived(searchStore.search.totalMatches > 0)
  const noQuery = $derived(!searchStore.search.query.trim())
  const searchError = $derived(searchStore.search.errorMessage)
  const matchLabel = $derived(
    searchError
      ? searchError
      : hasResults
        ? t('viewer.pageOf', {
            current: searchStore.search.currentMatch + 1,
            total: searchStore.search.totalMatches,
          })
        : noQuery
          ? ''
          : t('search.noResults')
  )

  // ── Debounced search trigger ────────────────────────────────────────────────

  const debouncedSearch = debounce((targetDocId: string, query: string, caseSensitive: boolean) => {
    if (docId === targetDocId) void onSearch(query, caseSensitive)
  }, 300)

  $effect(() => {
    // Drop queued input from the previous tab before searching the new tab.
    if (docId) return debouncedSearch.cancel
  })

  onDestroy(debouncedSearch.cancel)

  function commitSearchTransition(result: SearchTransitionResult): boolean {
    if (result.ok) return true
    console.warn('[SearchPanel] Search state transition failed:', result.error)
    return false
  }

  // ── Input handlers ──────────────────────────────────────────────────────────

  function onInput(e: Event) {
    const query = (e.target as HTMLInputElement).value
    if (!commitSearchTransition(searchStore.setSearchQuery(query))) return
    updateSearch(false)
  }

  function onKeyDown(e: KeyboardEvent) {
    if (e.key === 'Escape') {
      onClose()
      return
    }
    if (e.key === 'Enter') {
      e.preventDefault()
      if (e.shiftKey) {
        onPrevMatch()
      } else {
        onNextMatch()
      }
    }
  }

  function toggleCase() {
    if (!commitSearchTransition(searchStore.toggleCaseSensitive())) return
    updateSearch(true)
  }

  function updateSearch(immediate: boolean): void {
    debouncedSearch.cancel()
    onCancelSearch()
    if (!commitSearchTransition(searchStore.setSearchResults(0, 0))) return

    const { query, caseSensitive } = searchStore.search
    if (!docId || !query.trim() || !commitSearchTransition(searchStore.setSearching(true))) return

    if (immediate) void onSearch(query, caseSensitive)
    else debouncedSearch(docId, query, caseSensitive)
  }

  // ── Focus management ────────────────────────────────────────────────────────

  onMount(() => {
    // Auto-focus the input when the panel opens
    inputEl?.focus()
    inputEl?.select()
  })
</script>

<div class="search-panel" role="search" aria-label={t('search.panelLabel')}>
  <!-- ── Search input row ─────────────────────────────────────────────────── -->
  <div class="search-row">
    <!-- Search icon -->
    <svg
      class="search-icon"
      width="14"
      height="14"
      viewBox="0 0 14 14"
      fill="none"
      aria-hidden="true"
    >
      <circle cx="6" cy="6" r="4" stroke="currentColor" stroke-width="1.5" />
      <path d="M9 9l3 3" stroke="currentColor" stroke-width="1.5" stroke-linecap="round" />
    </svg>

    <!-- Query input -->
    <input
      bind:this={inputEl}
      class="search-input selectable"
      type="search"
      placeholder={t('search.searchPlaceholder')}
      value={searchStore.search.query}
      oninput={onInput}
      onkeydown={onKeyDown}
      aria-label={t('search.searchPlaceholder')}
      autocomplete="off"
      spellcheck={false}
    />

    <!-- Match count / status -->
    {#if searchStore.search.isSearching}
      <span class="search-status searching" aria-live="polite" aria-label={t('search.searching')}>
        <svg
          class="animate-spin"
          width="12"
          height="12"
          viewBox="0 0 12 12"
          fill="none"
          aria-hidden="true"
        >
          <circle
            cx="6"
            cy="6"
            r="4.5"
            stroke="currentColor"
            stroke-width="1.5"
            stroke-dasharray="14 10"
          />
        </svg>
      </span>
    {:else if searchStore.search.query.trim()}
      <span
        class="search-count"
        class:no-results={!hasResults || Boolean(searchError)}
        aria-live="polite"
        role="status"
      >
        {matchLabel}
      </span>
    {/if}

    <!-- Case sensitivity toggle -->
    <button
      class="search-option-btn icon-btn"
      class:active={searchStore.search.caseSensitive}
      onclick={toggleCase}
      aria-label={t('search.caseSensitive')}
      aria-pressed={searchStore.search.caseSensitive}
      title={t('search.caseSensitive')}
    >
      <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
        <text
          x="1"
          y="10"
          font-size="9"
          font-family="monospace"
          fill="currentColor"
          font-weight="600">Aa</text
        >
      </svg>
    </button>

    <!-- Navigation buttons -->
    <div class="search-nav" role="group" aria-label={t('search.navigationLabel')}>
      <button
        class="icon-btn search-nav-btn"
        onclick={onPrevMatch}
        disabled={!hasResults}
        aria-label="{t('search.previousMatch')} (Shift+Enter)"
        title="{t('search.previousMatch')} · Shift+Enter"
      >
        <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
          <path
            d="M3 7l3-3 3 3"
            stroke="currentColor"
            stroke-width="1.5"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
        </svg>
      </button>

      <button
        class="icon-btn search-nav-btn"
        onclick={onNextMatch}
        disabled={!hasResults}
        aria-label="{t('search.nextMatch')} (Enter)"
        title="{t('search.nextMatch')} · Enter"
      >
        <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
          <path
            d="M3 5l3 3 3-3"
            stroke="currentColor"
            stroke-width="1.5"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
        </svg>
      </button>
    </div>

    <!-- Close button -->
    <button
      class="icon-btn search-close-btn"
      onclick={onClose}
      aria-label="{t('search.closeSearch')} (Escape)"
      title="{t('search.closeSearch')} · Esc"
    >
      <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
        <path
          d="M2 2l8 8M10 2L2 10"
          stroke="currentColor"
          stroke-width="1.5"
          stroke-linecap="round"
        />
      </svg>
    </button>
  </div>
</div>

<style>
  /* ── Panel shell ────────────────────────────────────────────────────────── */

  .search-panel {
    position: absolute;
    top: 0;
    right: var(--space-8);
    z-index: var(--z-raised);
    background-color: var(--surface-panel);
    border: var(--border-width) solid var(--border-default);
    border-top: none;
    border-radius: 0 0 var(--border-radius-md) var(--border-radius-md);
    box-shadow: var(--shadow-md);
    padding: var(--space-3) var(--space-4);
    animation: slide-in-top var(--duration-normal) var(--ease-out) forwards;
  }

  /* ── Search input row ───────────────────────────────────────────────────── */

  .search-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 320px;
  }

  .search-icon {
    color: var(--icon-muted);
    flex-shrink: 0;
  }

  .search-input {
    flex: 1;
    background: none;
    border: none;
    outline: none;
    font-size: var(--text-sm);
    color: var(--text-primary);
    min-width: 160px;
    caret-color: var(--color-primary-500);

    /* Remove default browser search input styling */
    appearance: none;
    -webkit-appearance: none;
  }

  .search-input::placeholder {
    color: var(--text-tertiary);
  }

  /* ── Match count ────────────────────────────────────────────────────────── */

  .search-count {
    font-size: var(--text-xs);
    color: var(--text-secondary);
    white-space: nowrap;
    flex-shrink: 0;
  }

  .search-count.no-results {
    color: var(--text-danger);
  }

  .search-status {
    display: flex;
    align-items: center;
    color: var(--icon-muted);
  }

  /* ── Option and navigation buttons ─────────────────────────────────────── */

  .search-option-btn,
  .search-nav-btn,
  .search-close-btn {
    width: 24px;
    height: 24px;
    border-radius: var(--border-radius-sm);
    color: var(--icon-default);
  }

  .search-option-btn.active {
    background-color: var(--surface-active);
    color: var(--text-accent);
  }

  .search-nav {
    display: flex;
    gap: 0;
    border: var(--border-width) solid var(--border-default);
    border-radius: var(--border-radius-sm);
    overflow: hidden;
    flex-shrink: 0;
  }

  .search-nav-btn {
    border-radius: 0;
    border: none;
  }

  .search-nav-btn:first-child {
    border-right: var(--border-width) solid var(--border-default);
  }

  .search-close-btn {
    margin-left: var(--space-2);
  }

  .search-close-btn:hover {
    background-color: var(--btn-ghost-bg-hover);
    color: var(--text-primary);
  }
</style>
