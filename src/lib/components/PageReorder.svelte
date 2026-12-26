<script lang="ts">
  import { onMount, untrack } from 'svelte'
  import { open, save } from '@tauri-apps/plugin-dialog'
  import { toApiError } from '$lib/api/core/errors.js'
  import {
    cropPages,
    duplicatePages,
    extractPages,
    insertBlankPages,
    insertPdfPages,
    renderThumbnail,
    deletePages,
    replacePagesFromPdf,
    rotatePages,
  } from '$lib/api/pdf/index.js'
  import { documentStore } from '$lib/stores/app.js'
  import { toastStore } from '$lib/stores/ui/index.js'
  import { t } from '$lib/i18n/index.js'
  import type { TranslationKey } from '$lib/i18n/index.js'
  import { runModalOperationWorkflow } from './operationWorkflow.js'
  import SignedCopyConfirm from './SignedCopyConfirm.svelte'

  interface Props {
    docId: string
    pageCount: number
    onClose: () => void
  }

  const { docId, pageCount, onClose }: Props = $props()

  let pageOrder = $state<number[]>([])

  let thumbnails = $state<Array<string | null>>([])
  let thumbnailErrors = $state<Array<string | null>>([])
  let selectedPositions = $state<Set<number>>(new Set())
  let lastClickedPosition = $state<number | null>(null)
  let isWorking = $state(false)
  let dragSourcePos = $state<number | null>(null)
  let dragOverPos = $state<number | null>(null)
  let error = $state<string | null>(null)
  let signedReorder = $state(false)
  const initialDocId = untrack(() => docId)
  const initialPath = documentStore.activeDocument?.filePath
  let sourceChanged = false

  onMount(() => {
    const dispose = documentStore.subscribeActiveDocument(next => {
      if (next !== initialDocId) sourceChanged = true
    })
    return () => {
      sourceChanged = true
      dispose()
    }
  })

  function sourceCurrent(): boolean {
    return (
      !sourceChanged &&
      documentStore.activeDocument?.docId === initialDocId &&
      documentStore.activeDocument.filePath === initialPath
    )
  }

  const selectedCount = $derived(selectedPositions.size)
  const hasSelection = $derived(selectedCount > 0)
  const orderDirty = $derived(pageOrder.some((pageIndex, position) => pageIndex !== position))
  const canApply = $derived(!isWorking && pageOrder.length > 0)
  const originalOrderActionDisabled = $derived(isWorking || orderDirty)

  $effect(() => {
    pageOrder = Array.from({ length: pageCount }, (_, i) => i)
    thumbnails = new Array(pageCount).fill(null)
    thumbnailErrors = new Array(pageCount).fill(null)
    selectedPositions = new Set()
    lastClickedPosition = null
  })

  let reorderGridEl: HTMLDivElement | null = null
  let reorderObserver: IntersectionObserver | null = null
  const loadingPositions = new Set<number>()

  onMount(() => {
    if (typeof IntersectionObserver === 'undefined') {
      for (let i = 0; i < pageCount; i += 1) void fetchThumbnail(i)
      return
    }

    reorderObserver = new IntersectionObserver(
      entries => {
        for (const entry of entries) {
          if (!entry.isIntersecting) continue
          const pos = Number((entry.target as HTMLElement).dataset.position)
          if (Number.isInteger(pos)) void fetchThumbnail(pos)
        }
      },
      { rootMargin: '400px 0px' }
    )

    if (reorderGridEl) {
      for (const cell of Array.from(reorderGridEl.querySelectorAll('[data-position]'))) {
        reorderObserver.observe(cell)
      }
    }

    return () => {
      reorderObserver?.disconnect()
      reorderObserver = null
    }
  })

  async function fetchThumbnail(position: number): Promise<void> {
    if (thumbnails[position] || loadingPositions.has(position)) return
    loadingPositions.add(position)
    try {
      const pageIndex = pageOrder[position]
      const base64 = await renderThumbnail(docId, pageIndex, 100)
      const newArr = [...thumbnails]
      newArr[position] = `data:image/png;base64,${base64}`
      thumbnails = newArr
    } catch (error) {
      const apiError = toApiError(error)
      const newArr = [...thumbnails]
      newArr[position] = 'error'
      thumbnails = newArr
      const newErrors = [...thumbnailErrors]
      newErrors[position] = apiError.message
      thumbnailErrors = newErrors
      console.error(
        `[PageReorder] Failed to render thumbnail at position ${position + 1}:`,
        apiError
      )
    } finally {
      loadingPositions.delete(position)
    }
  }

  interface SelectionModifiers {
    shiftKey: boolean
    ctrlKey: boolean
    metaKey: boolean
  }

  function selectThumbnail(pos: number, modifiers: SelectionModifiers): void {
    const newSet = new Set(selectedPositions)

    if (modifiers.shiftKey && lastClickedPosition !== null) {
      const [from, to] = [Math.min(pos, lastClickedPosition), Math.max(pos, lastClickedPosition)]
      for (let i = from; i <= to; i++) newSet.add(i)
    } else if (modifiers.ctrlKey || modifiers.metaKey) {
      if (newSet.has(pos)) {
        newSet.delete(pos)
      } else {
        newSet.add(pos)
      }
    } else {
      newSet.clear()
      newSet.add(pos)
    }

    selectedPositions = newSet
    lastClickedPosition = pos
  }

  function onThumbnailClick(pos: number, event: MouseEvent): void {
    selectThumbnail(pos, event)
  }

  function onThumbnailKeyDown(pos: number, event: KeyboardEvent): void {
    if (event.key !== ' ' && event.key !== 'Enter') return
    event.preventDefault()
    selectThumbnail(pos, event)
  }

  function selectAll(): void {
    selectedPositions = new Set(pageOrder.map((_, i) => i))
  }

  function clearSelection(): void {
    selectedPositions = new Set()
    lastClickedPosition = null
  }

  function onDragStart(e: DragEvent, pos: number): void {
    dragSourcePos = pos
    if (e.dataTransfer) {
      e.dataTransfer.effectAllowed = 'move'
      e.dataTransfer.setData('text/plain', String(pos))
    }
  }

  function onDragOver(e: DragEvent, pos: number): void {
    e.preventDefault()
    dragOverPos = pos
    if (e.dataTransfer) e.dataTransfer.dropEffect = 'move'
  }

  function onDrop(e: DragEvent, targetPos: number): void {
    e.preventDefault()
    const sourcePos = dragSourcePos
    dragOverPos = null
    dragSourcePos = null

    if (sourcePos === null || sourcePos === targetPos) return

    const newOrder = [...pageOrder]
    const [movedPage] = newOrder.splice(sourcePos, 1)
    newOrder.splice(targetPos, 0, movedPage)
    pageOrder = newOrder

    const minPos = Math.min(sourcePos, targetPos)
    const maxPos = Math.max(sourcePos, targetPos)
    const newThumbs = [...thumbnails]
    for (let i = minPos; i <= maxPos; i++) {
      newThumbs[i] = null
    }
    thumbnails = newThumbs
    for (let i = minPos; i <= maxPos; i++) {
      fetchThumbnail(i)
    }

    const newSelected = new Set<number>()
    for (const sel of selectedPositions) {
      if (sel === sourcePos) {
        newSelected.add(targetPos)
      } else if (sourcePos < targetPos && sel > sourcePos && sel <= targetPos) {
        newSelected.add(sel - 1)
      } else if (sourcePos > targetPos && sel >= targetPos && sel < sourcePos) {
        newSelected.add(sel + 1)
      } else {
        newSelected.add(sel)
      }
    }
    selectedPositions = newSelected
  }

  function onDragEnd(): void {
    dragOverPos = null
    dragSourcePos = null
  }

  function setOperationWorking(next: boolean): void {
    isWorking = next
  }

  function resetOperationFeedback(): void {
    error = null
  }

  function outputBaseName(): string {
    return (
      (documentStore.activeDocument?.fileName ?? 'document').replace(/\.pdf$/i, '') || 'document'
    )
  }

  function selectedPageIndices(): number[] {
    return Array.from(selectedPositions)
      .sort((a, b) => a - b)
      .map(pos => pageOrder[pos])
  }

  function selectedOriginalPageAnchor(): number | null {
    const pages = selectedPageIndices()
    return pages.length === 0 ? null : Math.max(...pages)
  }

  function selectedPositionsAreContiguous(): boolean {
    if (selectedPositions.size <= 1) return true
    const positions = Array.from(selectedPositions).sort((a, b) => a - b)
    return positions.every(
      (position, index) => index === 0 || position === positions[index - 1] + 1
    )
  }

  function ensureOriginalOrderAction(): boolean {
    if (!orderDirty) return true
    error = t('reorder.saveReorderBeforePageActions')
    return false
  }

  function parsePositiveInteger(input: string | null, fallback: number): number | null {
    if (input === null) return null
    const value = Number(input.trim() || String(fallback))
    return Number.isInteger(value) && value > 0 ? value : null
  }

  function parsePageRangeInput(input: string | null): number[] | null {
    if (input === null) return null
    const trimmedInput = input.trim()
    if (!trimmedInput) return null

    const pages = new Set<number>()
    for (const token of trimmedInput.split(',')) {
      const trimmed = token.trim()
      if (!trimmed) continue
      const [startRaw, endRaw] = trimmed.split('-')
      const start = Number(startRaw)
      const end = endRaw === undefined ? start : Number(endRaw)
      if (!Number.isInteger(start) || !Number.isInteger(end) || start < 1 || end < 1) {
        return []
      }
      const from = Math.min(start, end)
      const to = Math.max(start, end)
      for (let page = from; page <= to; page += 1) {
        pages.add(page - 1)
      }
    }

    return [...pages].sort((a, b) => a - b)
  }

  async function chooseSourcePdf(): Promise<string | null> {
    const selected = await open({
      multiple: false,
      filters: [{ name: 'PDF Document', extensions: ['pdf'] }],
    })
    return typeof selected === 'string' ? selected : null
  }

  function promptSourcePages(): number[] | null | undefined {
    const input = window.prompt(
      'Pages to import from source PDF, e.g. 1,3-5. Leave blank for all pages.',
      ''
    )
    if (input === null) return undefined
    return parsePageRangeInput(input)
  }

  async function runSavedPageOperation({
    defaultPath,
    errorKey,
    run,
  }: {
    defaultPath: string
    errorKey: TranslationKey
    run: (outputPath: string) => Promise<void>
  }): Promise<void> {
    await runModalOperationWorkflow({
      setWorking: setOperationWorking,
      resetFeedback: resetOperationFeedback,
      run: async () => {
        const outputPath = await save({
          filters: [{ name: 'PDF Document', extensions: ['pdf'] }],
          defaultPath,
        })
        if (!outputPath) return
        if (!sourceCurrent()) {
          error = t('signedCopy.sourceChanged')
          return
        }
        if (documentStore.activeDocument?.hasDigitalSignatures && outputPath === initialPath) {
          error = t('signedCopy.separate')
          return
        }
        await run(outputPath)
      },
      onError: err => {
        error = documentStore.activeDocument?.hasDigitalSignatures
          ? t('signedCopy.failed')
          : toApiError(err).message || t(errorKey)
      },
    })
  }

  async function deleteSelected(): Promise<void> {
    if (!hasSelection || isWorking) return
    if (!ensureOriginalOrderAction()) return

    const posToDelete = Array.from(selectedPositions).sort((a, b) => b - a)
    const newOrder = pageOrder.filter((_, i) => !selectedPositions.has(i))

    if (newOrder.length === 0) {
      error = t('reorder.cannotDeleteAll')
      return
    }

    await runSavedPageOperation({
      defaultPath: `${documentStore.activeDocument?.fileName ?? 'document'}_edited.pdf`,
      errorKey: 'errors.deletePagesFailed',
      run: async outputPath => {
        const indicesToDelete = posToDelete.map(pos => pageOrder[pos])
        await deletePages(docId, indicesToDelete, outputPath)

        toastStore.toastSuccess(t('reorder.deleteSuccess'))
        onClose()
      },
    })
  }

  async function extractSelected(): Promise<void> {
    if (!hasSelection || isWorking) return

    const pageIndices = selectedPageIndices()
    await runSavedPageOperation({
      defaultPath: `${outputBaseName()}_extracted.pdf`,
      errorKey: 'errors.reorderPagesFailed',
      run: async outputPath => {
        await extractPages(docId, pageIndices, outputPath)
        toastStore.toastSuccess(t('reorder.extractSuccess'))
        onClose()
      },
    })
  }

  async function duplicateSelected(): Promise<void> {
    if (!hasSelection || isWorking) return
    if (!ensureOriginalOrderAction()) return

    const pageIndices = selectedPageIndices()
    await runSavedPageOperation({
      defaultPath: `${outputBaseName()}_duplicated.pdf`,
      errorKey: 'errors.reorderPagesFailed',
      run: async outputPath => {
        await duplicatePages(docId, pageIndices, outputPath)
        toastStore.toastSuccess(t('reorder.duplicateSuccess'))
        onClose()
      },
    })
  }

  async function insertBlankAfterSelection(): Promise<void> {
    if (isWorking) return
    if (!ensureOriginalOrderAction()) return

    const count = parsePositiveInteger(window.prompt('Blank pages to insert', '1'), 1)
    if (count === null) {
      error = t('reorder.invalidPageInput')
      return
    }

    await runSavedPageOperation({
      defaultPath: `${outputBaseName()}_blank_inserted.pdf`,
      errorKey: 'errors.reorderPagesFailed',
      run: async outputPath => {
        await insertBlankPages({
          docId,
          afterPageIndex: selectedOriginalPageAnchor(),
          count,
          width: null,
          height: null,
          outputPath,
        })
        toastStore.toastSuccess(t('reorder.insertBlankSuccess'))
        onClose()
      },
    })
  }

  async function insertPdfAfterSelection(): Promise<void> {
    if (isWorking) return
    if (!ensureOriginalOrderAction()) return

    const sourcePath = await chooseSourcePdf()
    if (!sourcePath) return
    const sourcePageIndices = promptSourcePages()
    if (sourcePageIndices === undefined) return
    if (Array.isArray(sourcePageIndices) && sourcePageIndices.length === 0) {
      error = t('reorder.invalidPageInput')
      return
    }

    await runSavedPageOperation({
      defaultPath: `${outputBaseName()}_inserted.pdf`,
      errorKey: 'errors.reorderPagesFailed',
      run: async outputPath => {
        await insertPdfPages({
          docId,
          sourcePath,
          sourcePageIndices,
          afterPageIndex: selectedOriginalPageAnchor(),
          outputPath,
        })
        toastStore.toastSuccess(t('reorder.insertPdfSuccess'))
        onClose()
      },
    })
  }

  async function replaceSelectedFromPdf(): Promise<void> {
    if (!hasSelection || isWorking) return
    if (!ensureOriginalOrderAction()) return
    if (!selectedPositionsAreContiguous()) {
      error = t('reorder.contiguousSelectionRequired')
      return
    }

    const sourcePath = await chooseSourcePdf()
    if (!sourcePath) return
    const sourcePageIndices = promptSourcePages()
    if (sourcePageIndices === undefined) return
    if (Array.isArray(sourcePageIndices) && sourcePageIndices.length === 0) {
      error = t('reorder.invalidPageInput')
      return
    }
    const targetPageIndices = selectedPageIndices()

    await runSavedPageOperation({
      defaultPath: `${outputBaseName()}_replaced.pdf`,
      errorKey: 'errors.reorderPagesFailed',
      run: async outputPath => {
        await replacePagesFromPdf({
          docId,
          targetPageIndices,
          sourcePath,
          sourcePageIndices,
          outputPath,
        })
        toastStore.toastSuccess(t('reorder.replacePdfSuccess'))
        onClose()
      },
    })
  }

  async function cropSelected(): Promise<void> {
    if (!hasSelection || isWorking) return
    if (!ensureOriginalOrderAction()) return

    const input = window.prompt('Crop margins in points: top,right,bottom,left', '18,18,18,18')
    if (input === null) return
    const values = input.split(',').map(value => Number(value.trim()))
    if (values.length !== 4 || values.some(value => !Number.isFinite(value) || value < 0)) {
      error = t('reorder.invalidCropInput')
      return
    }
    const [top, right, bottom, left] = values
    const pageIndices = selectedPageIndices()

    await runSavedPageOperation({
      defaultPath: `${outputBaseName()}_cropped.pdf`,
      errorKey: 'errors.reorderPagesFailed',
      run: async outputPath => {
        await cropPages({
          docId,
          pageIndices,
          margins: { top, right, bottom, left },
          outputPath,
        })
        toastStore.toastSuccess(t('reorder.cropSuccess'))
        onClose()
      },
    })
  }

  async function rotateSelected(degrees: 90 | 270): Promise<void> {
    if (!hasSelection || isWorking) return
    if (!ensureOriginalOrderAction()) return

    await runSavedPageOperation({
      defaultPath: `${documentStore.activeDocument?.fileName ?? 'document'}_rotated.pdf`,
      errorKey: 'errors.rotatePagesFailed',
      run: async outputPath => {
        const pageIndices = Array.from(selectedPositions).map(pos => pageOrder[pos])
        await rotatePages({ docId, pageIndices, degrees, outputPath })

        toastStore.toastSuccess(t('reorder.rotateSuccess', { degrees }))
        onClose()
      },
    })
  }

  async function applyReorder(): Promise<void> {
    if (!canApply || !sourceCurrent()) return
    if (documentStore.activeDocument?.hasDigitalSignatures) {
      signedReorder = true
      return
    }
    await saveReorder(false)
  }

  async function saveReorder(acknowledged: boolean): Promise<void> {
    signedReorder = false
    if (!sourceCurrent()) {
      error = t('signedCopy.sourceChanged')
      return
    }
    const sourceDocId = initialDocId
    const newOrder = [...pageOrder]
    await runSavedPageOperation({
      defaultPath: `${documentStore.activeDocument?.fileName ?? 'document'}_reordered.pdf`,
      errorKey: 'errors.reorderPagesFailed',
      run: async outputPath => {
        if (acknowledged)
          await documentStore.reorderDocument(sourceDocId, newOrder, outputPath, true)
        else await documentStore.reorderDocument(sourceDocId, newOrder, outputPath)
        toastStore.toastSuccess(t('reorder.reorderSuccess'))
        onClose()
      },
    })
  }

  function onKeyDown(e: KeyboardEvent): void {
    if (e.key === 'Escape') {
      e.preventDefault()
      onClose()
      return
    }
    if (e.key === 'a' && (e.ctrlKey || e.metaKey)) {
      e.preventDefault()
      selectAll()
    }
    if (e.key === 'Delete' || e.key === 'Backspace') {
      deleteSelected()
    }
  }
</script>

{#if signedReorder}
  <SignedCopyConfirm
    onConfirm={() => void saveReorder(true)}
    onCancel={() => (signedReorder = false)}
  />
{/if}

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div
  class="modal-backdrop"
  onclick={e => {
    if (e.target === e.currentTarget) onClose()
  }}
  onkeydown={onKeyDown}
  role="dialog"
  aria-modal="true"
  tabindex="-1"
  aria-label={t('reorder.title')}
>
  <div class="modal reorder-modal">
    <div class="modal-header">
      <h2 class="modal-title">{t('reorder.title')}</h2>
      {#if hasSelection}
        <span class="selection-badge badge" aria-live="polite">
          {t('reorder.selectedCount', { count: selectedCount })}
        </span>
      {/if}
      <button class="icon-btn" onclick={onClose} aria-label={t('actions.close')}>
        <svg width="14" height="14" viewBox="0 0 14 14" fill="none" aria-hidden="true">
          <path
            d="M2 2l10 10M12 2L2 12"
            stroke="currentColor"
            stroke-width="1.5"
            stroke-linecap="round"
          />
        </svg>
      </button>
    </div>

    <div class="reorder-toolbar">
      <button
        class="toolbar-btn"
        onclick={extractSelected}
        disabled={!hasSelection || isWorking}
        aria-label={t('reorder.extractSelected')}
      >
        {t('reorder.extractSelected')}
      </button>

      <button
        class="toolbar-btn"
        onclick={duplicateSelected}
        disabled={!hasSelection || originalOrderActionDisabled}
        aria-label={t('reorder.duplicateSelected')}
        title={orderDirty ? t('reorder.saveReorderBeforePageActions') : undefined}
      >
        {t('reorder.duplicateSelected')}
      </button>

      <button
        class="toolbar-btn"
        onclick={insertBlankAfterSelection}
        disabled={originalOrderActionDisabled}
        aria-label={t('reorder.insertBlank')}
        title={orderDirty ? t('reorder.saveReorderBeforePageActions') : undefined}
      >
        {t('reorder.insertBlank')}
      </button>

      <button
        class="toolbar-btn"
        onclick={insertPdfAfterSelection}
        disabled={originalOrderActionDisabled}
        aria-label={t('reorder.insertPdf')}
        title={orderDirty ? t('reorder.saveReorderBeforePageActions') : undefined}
      >
        {t('reorder.insertPdf')}
      </button>

      <button
        class="toolbar-btn"
        onclick={replaceSelectedFromPdf}
        disabled={!hasSelection || originalOrderActionDisabled}
        aria-label={t('reorder.replaceFromPdf')}
        title={orderDirty ? t('reorder.saveReorderBeforePageActions') : undefined}
      >
        {t('reorder.replaceFromPdf')}
      </button>

      <button
        class="toolbar-btn"
        onclick={cropSelected}
        disabled={!hasSelection || originalOrderActionDisabled}
        aria-label={t('reorder.cropSelected')}
        title={orderDirty ? t('reorder.saveReorderBeforePageActions') : undefined}
      >
        {t('reorder.cropSelected')}
      </button>

      <span class="toolbar-sep"></span>

      <button
        class="toolbar-btn"
        onclick={deleteSelected}
        disabled={!hasSelection || originalOrderActionDisabled}
        aria-label={t('reorder.deleteSelected')}
        title={orderDirty ? t('reorder.saveReorderBeforePageActions') : undefined}
      >
        <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
          <path
            d="M2 4h8M5 2h2M3 4l1 7h4l1-7"
            stroke="currentColor"
            stroke-width="1.25"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
        </svg>
        {t('reorder.deleteSelected')}
      </button>

      <button
        class="toolbar-btn"
        onclick={() => rotateSelected(90)}
        disabled={!hasSelection || originalOrderActionDisabled}
        aria-label={t('reorder.rotateCw')}
        title={orderDirty ? t('reorder.saveReorderBeforePageActions') : undefined}
      >
        <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
          <path
            d="M9 2.5A4.5 4.5 0 106 10.5H8"
            stroke="currentColor"
            stroke-width="1.25"
            stroke-linecap="round"
          />
          <path
            d="M8 0.5l2 2-2 2"
            stroke="currentColor"
            stroke-width="1.25"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
        </svg>
        {t('reorder.rotateCw')}
      </button>

      <button
        class="toolbar-btn"
        onclick={() => rotateSelected(270)}
        disabled={!hasSelection || originalOrderActionDisabled}
        aria-label={t('reorder.rotateCcw')}
        title={orderDirty ? t('reorder.saveReorderBeforePageActions') : undefined}
      >
        <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
          <path
            d="M3 2.5A4.5 4.5 0 116 10.5H4"
            stroke="currentColor"
            stroke-width="1.25"
            stroke-linecap="round"
          />
          <path
            d="M4 0.5L2 2.5l2 2"
            stroke="currentColor"
            stroke-width="1.25"
            stroke-linecap="round"
            stroke-linejoin="round"
          />
        </svg>
        {t('reorder.rotateCcw')}
      </button>

      <span class="toolbar-sep"></span>

      <button class="toolbar-btn" onclick={clearSelection} disabled={!hasSelection}>
        {t('reorder.clearSelection')}
      </button>
    </div>

    <div class="modal-body reorder-body">
      <div
        class="reorder-grid"
        bind:this={reorderGridEl}
        role="listbox"
        aria-label={t('reorder.gridLabel')}
        aria-multiselectable="true"
      >
        {#each pageOrder as originalPageIndex, pos (pos)}
          {@const thumb = thumbnails[pos]}
          {@const thumbError = thumbnailErrors[pos]}
          {@const isSelected = selectedPositions.has(pos)}
          {@const isDraggedOver = dragOverPos === pos}

          <!-- svelte-ignore a11y_click_events_have_key_events -->
          <div
            class="reorder-page-cell"
            class:selected={isSelected}
            class:drag-over={isDraggedOver}
            class:dragging={dragSourcePos === pos}
            data-position={pos}
            draggable="true"
            role="option"
            aria-selected={isSelected}
            aria-label={t('reorder.pageOption', {
              page: originalPageIndex + 1,
              state: isSelected ? ` (${t('reorder.selectedState')})` : '',
            })}
            tabindex="0"
            onclick={e => onThumbnailClick(pos, e)}
            onkeydown={e => onThumbnailKeyDown(pos, e)}
            ondragstart={e => onDragStart(e, pos)}
            ondragover={e => onDragOver(e, pos)}
            ondrop={e => onDrop(e, pos)}
            ondragend={onDragEnd}
          >
            <div class="reorder-thumb-wrap">
              {#if !thumb}
                <div class="reorder-thumb-skeleton skeleton" aria-hidden="true"></div>
              {:else if thumb === 'error'}
                <div
                  class="reorder-thumb-error"
                  role="img"
                  aria-label={thumbError ?? t('errors.renderFailed')}
                  title={thumbError ?? undefined}
                >
                  ?
                </div>
              {:else}
                <img
                  src={thumb}
                  alt={t('sidebar.pageNumber', { page: originalPageIndex + 1 })}
                  class="reorder-thumb-img"
                  draggable="false"
                />
              {/if}

              {#if isSelected}
                <div class="reorder-check" aria-hidden="true">
                  <svg width="12" height="12" viewBox="0 0 12 12" fill="none">
                    <circle cx="6" cy="6" r="6" fill="var(--color-primary-500)" />
                    <path
                      d="M3 6l2 2 4-4"
                      stroke="white"
                      stroke-width="1.5"
                      stroke-linecap="round"
                      stroke-linejoin="round"
                    />
                  </svg>
                </div>
              {/if}
            </div>

            <span class="reorder-page-num" aria-hidden="true">
              {originalPageIndex + 1}
            </span>
          </div>
        {/each}
      </div>

      {#if error}
        <div class="operation-error" role="alert">{error}</div>
      {/if}
    </div>

    <div class="modal-footer">
      <button class="toolbar-btn" onclick={onClose} disabled={isWorking}>
        {t('reorder.cancel')}
      </button>
      <button
        class="toolbar-btn primary"
        onclick={applyReorder}
        disabled={!canApply}
        aria-label={t('reorder.applyWithSave')}
      >
        {isWorking ? t('reorder.saving') : t('reorder.apply')}
      </button>
    </div>
  </div>
</div>

<style>
  .reorder-modal {
    width: 720px;
    max-width: 95vw;
    max-height: 85vh;
  }

  .reorder-toolbar {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-8);
    border-bottom: var(--border-width) solid var(--border-subtle);
    background-color: var(--surface-hover);
  }

  .selection-badge {
    font-size: var(--text-xs);
    margin-right: auto;
  }

  .reorder-body {
    overflow-y: auto;
    max-height: 480px;
    padding: var(--space-8);
  }

  .reorder-grid {
    display: grid;
    grid-template-columns: repeat(auto-fill, minmax(100px, 1fr));
    gap: var(--space-4);
  }

  .reorder-page-cell {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2);
    border-radius: var(--border-radius-sm);
    cursor: pointer;
    user-select: none;
    -webkit-user-select: none;
    transition: background-color var(--duration-fast) var(--ease-out);
    border: 2px solid transparent;
  }

  .reorder-page-cell:hover {
    background-color: var(--surface-hover);
  }

  .reorder-page-cell.selected {
    background-color: var(--surface-selected);
    border-color: var(--color-primary-400);
  }

  .reorder-page-cell.drag-over {
    border-color: var(--color-primary-500);
    background-color: var(--surface-active);
  }

  .reorder-page-cell.dragging {
    opacity: 0.4;
  }

  .reorder-page-cell:focus-visible {
    outline: 2px solid var(--border-focus);
    outline-offset: 1px;
  }

  .reorder-thumb-wrap {
    position: relative;
    width: 90px;
    height: 127px; /* Approximate A4 aspect ratio */
    background-color: var(--surface-page);
    border-radius: 2px;
    box-shadow: var(--shadow-sm);
    overflow: hidden;
  }

  .reorder-thumb-img {
    width: 100%;
    height: 100%;
    object-fit: cover;
  }

  .reorder-thumb-skeleton {
    width: 100%;
    height: 100%;
  }

  .reorder-thumb-error {
    width: 100%;
    height: 100%;
    display: flex;
    align-items: center;
    justify-content: center;
    font-size: var(--text-lg);
    color: var(--text-tertiary);
  }

  .reorder-check {
    position: absolute;
    top: 4px;
    right: 4px;
  }

  .reorder-page-num {
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .reorder-page-cell.selected .reorder-page-num {
    color: var(--text-accent);
    font-weight: var(--weight-semibold);
  }

  .operation-error {
    margin-top: var(--space-6);
    padding: var(--space-4);
    background-color: var(--color-danger-50);
    border: var(--border-width) solid var(--color-danger-500);
    border-radius: var(--border-radius-sm);
    font-size: var(--text-sm);
    color: var(--text-danger);
  }
</style>
