<script lang="ts">
  interface Props {
    onClose: () => void
    onSearch: (query: string, caseSensitive: boolean) => Promise<void>
    onNextMatch: () => void
    onPrevMatch: () => void
  }

  const { onClose, onSearch, onNextMatch, onPrevMatch }: Props = $props()
</script>

<div data-testid="search-panel-fixture">
  <button type="button" data-testid="search-submit" onclick={() => void onSearch('needle', false)}>
    Search
  </button>
  <button type="button" data-testid="search-next" onclick={onNextMatch}> Next </button>
  <button type="button" data-testid="search-prev" onclick={onPrevMatch}> Prev </button>
  <button type="button" data-testid="search-close" onclick={onClose}> Close </button>
</div>
