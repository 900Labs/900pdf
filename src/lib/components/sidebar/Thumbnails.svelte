<script lang="ts">
  import { onMount, onDestroy, untrack } from 'svelte'
  import { toApiError } from '$lib/api/core/errors.js'
  import { renderThumbnail } from '$lib/api/pdf/index.js'
  import { t } from '$lib/i18n/index.js'

  interface Props {
    docId: string
    pageCount: number
    currentPage: number
    onPageClick: (page: number) => void
  }

  const { docId, pageCount, currentPage, onPageClick }: Props = $props()

  let thumbnails = $state<Array<string | null>>([])
  let loadFailed = $state<Set<number>>(new Set())
  let thumbnailErrors = $state<Array<string | null>>([])

  const BUFFER_MARGIN = '600px 0px'
  let containerEl: HTMLDivElement | null = null
  let observer: IntersectionObserver | null = null
  const inWindow = new Set<number>()
  const loading = new Set<number>()

  $effect(() => {
    const id = docId
    const count = pageCount
    untrack(() => {
      thumbnails = new Array(count).fill(null)
      loadFailed = new Set()
      thumbnailErrors = new Array(count).fill(null)
      loading.clear()
      for (const pageIndex of inWindow) {
        void loadThumbnail(id, pageIndex)
      }
    })
  })

  onMount(() => {
    if (typeof IntersectionObserver === 'undefined') {
      const count = pageCount
      for (let i = 0; i < count; i += 1) void loadThumbnail(docId, i)
      return
    }

    observer = new IntersectionObserver(handleIntersect, { rootMargin: BUFFER_MARGIN })
    if (containerEl) {
      for (const item of Array.from(containerEl.querySelectorAll('[data-page-index]'))) {
        observer.observe(item)
      }
    }

    return () => {
      observer?.disconnect()
      observer = null
    }
  })

  onDestroy(() => {
    observer?.disconnect()
    observer = null
  })

  function handleIntersect(entries: IntersectionObserverEntry[]): void {
    for (const entry of entries) {
      const pageIndex = Number((entry.target as HTMLElement).dataset.pageIndex)
      if (!Number.isInteger(pageIndex)) continue

      if (entry.isIntersecting) {
        inWindow.add(pageIndex)
        void loadThumbnail(docId, pageIndex)
      } else if (inWindow.delete(pageIndex)) {
        evictThumbnail(pageIndex)
      }
    }
  }

  function evictThumbnail(pageIndex: number): void {
    if (thumbnails[pageIndex] == null) return
    const next = [...thumbnails]
    next[pageIndex] = null
    thumbnails = next
  }

  async function loadThumbnail(targetDocId: string, pageIndex: number): Promise<void> {
    if (targetDocId !== docId) return
    if (thumbnails[pageIndex] || loadFailed.has(pageIndex) || loading.has(pageIndex)) return
    if (pageIndex < 0 || pageIndex >= pageCount) return

    loading.add(pageIndex)
    try {
      const base64 = await renderThumbnail(targetDocId, pageIndex, 120)
      if (targetDocId !== docId || !inWindow.has(pageIndex)) return
      const next = [...thumbnails]
      next[pageIndex] = `data:image/png;base64,${base64}`
      thumbnails = next
    } catch (error) {
      if (targetDocId !== docId) return
      const apiError = toApiError(error)
      const nextFailed = new Set(loadFailed)
      nextFailed.add(pageIndex)
      loadFailed = nextFailed
      const nextErrors = [...thumbnailErrors]
      nextErrors[pageIndex] = apiError.message
      thumbnailErrors = nextErrors
      console.error(`[Thumbnails] Failed to render page ${pageIndex + 1} thumbnail:`, apiError)
    } finally {
      loading.delete(pageIndex)
    }
  }
</script>

<div
  class="thumbnails"
  bind:this={containerEl}
  role="list"
  aria-label={t('sidebar.thumbnailsAriaLabel')}
>
  {#each Array.from({ length: pageCount }, (_, index) => index) as pageIndex (pageIndex)}
    <div class="thumbnail-item" role="listitem" data-page-index={pageIndex}>
      <button
        class="thumbnail"
        class:is-current={currentPage === pageIndex + 1}
        type="button"
        onclick={() => onPageClick(pageIndex + 1)}
        aria-current={currentPage === pageIndex + 1 ? 'page' : undefined}
        aria-label={t('sidebar.pageNumber', { page: pageIndex + 1 })}
      >
        <div class="thumbnail__preview">
          {#if thumbnails[pageIndex]}
            <img
              src={thumbnails[pageIndex] ?? undefined}
              alt={t('sidebar.pageNumber', { page: pageIndex + 1 })}
              loading="lazy"
            />
          {:else if loadFailed.has(pageIndex)}
            <span
              class="thumbnail__status"
              aria-label={thumbnailErrors[pageIndex] ?? t('errors.renderFailed')}
              title={thumbnailErrors[pageIndex] ?? undefined}
            >
              {t('errors.renderFailed')}
            </span>
          {:else}
            <span class="thumbnail__status">{t('viewer.loadingPage')}</span>
          {/if}
        </div>
        <span class="thumbnail__label">{t('sidebar.pageNumber', { page: pageIndex + 1 })}</span>
      </button>
    </div>
  {/each}
</div>

<style>
  .thumbnails {
    display: grid;
    gap: 0.75rem;
    padding: 0.75rem;
  }

  .thumbnail {
    display: grid;
    gap: 0.5rem;
    width: 100%;
    padding: 0.5rem;
    border: 1px solid rgba(15, 23, 42, 0.12);
    border-radius: 0.75rem;
    background: rgba(255, 255, 255, 0.96);
    color: inherit;
    text-align: left;
    cursor: pointer;
    transition:
      border-color 120ms ease,
      box-shadow 120ms ease,
      transform 120ms ease;
  }

  .thumbnail:hover {
    border-color: rgba(37, 99, 235, 0.35);
    box-shadow: 0 8px 24px rgba(15, 23, 42, 0.08);
    transform: translateY(-1px);
  }

  .thumbnail.is-current {
    border-color: rgba(37, 99, 235, 0.75);
    box-shadow: 0 0 0 1px rgba(37, 99, 235, 0.2);
  }

  .thumbnail__preview {
    display: grid;
    place-items: center;
    min-height: 9rem;
    overflow: hidden;
    border-radius: 0.5rem;
    background: linear-gradient(180deg, rgba(241, 245, 249, 0.95), rgba(226, 232, 240, 0.85));
  }

  .thumbnail__preview img {
    display: block;
    max-width: 100%;
    height: auto;
  }

  .thumbnail__status {
    padding: 1rem;
    font-size: 0.875rem;
    color: rgba(71, 85, 105, 0.9);
  }

  .thumbnail__label {
    font-size: 0.875rem;
    font-weight: 600;
  }
</style>
