<script lang="ts">
  import { onMount } from 'svelte'
  import { open, save } from '@tauri-apps/plugin-dialog'
  import { getCurrentWebview } from '@tauri-apps/api/webview'
  import { mergePdfs, splitPdf } from '$lib/api/pdf/index.js'
  import type { PageRange } from '$lib/api/pdf/index.js'
  import { documentStore } from '$lib/stores/app.js'
  import { toastStore } from '$lib/stores/ui/index.js'
  import { t } from '$lib/i18n/index.js'
  import { basename } from '$lib/utils/core/paths.js'
  import {
    indicesToContiguousRanges,
    isValidPageRange,
    parsePageRanges,
  } from '$lib/utils/format/pageRanges.js'
  import { runModalOperationWorkflow } from './operationWorkflow.js'

  interface Props {
    mode: 'merge' | 'split'
    onClose: () => void
  }

  const { mode, onClose }: Props = $props()

  let isWorking = $state(false)
  let progress = $state(0) // 0–100
  let error = $state<string | null>(null)
  let success = $state<string | null>(null)

  let mergeFiles = $state<Array<{ path: string; name: string }>>([])
  let mergeOutputPath = $state<string>('')
  let mergeDragOverIndex = $state<number | null>(null)
  let mergeDragSourceIndex = $state<number | null>(null)
  let isMergeFileDropActive = $state(false)

  const splitDocId = $derived(documentStore.activeDocument?.docId ?? null)
  const splitSource = $derived(documentStore.activeDocument?.filePath ?? '')
  const splitPageCount = $derived(documentStore.pageCount)
  let splitRangeInput = $state<string>('')
  let splitOutputDir = $state<string>('')

  const splitRangeValid = $derived(
    !splitRangeInput.trim() || isValidPageRange(splitRangeInput, splitPageCount)
  )

  const splitPreview = $derived(() => {
    if (!splitRangeInput.trim() || !splitRangeValid) return []
    return indicesToContiguousRanges(parsePageRanges(splitRangeInput, splitPageCount)).map(
      ({ start, end }) => ({
        label: `Pages ${start + 1}–${end + 1}`,
        count: end - start + 1,
      })
    )
  })

  type TauriDroppedFile = File & { path?: string }

  function addMergeFilePaths(paths: readonly string[]): void {
    const pdfPaths = paths.filter(path => path.toLowerCase().endsWith('.pdf'))
    const nonPdfCount = paths.length - pdfPaths.length

    if (nonPdfCount > 0) {
      toastStore.toastError(t('errors.notAPdf'))
    }

    if (pdfPaths.length === 0) return

    const existingPaths = new Set(mergeFiles.map(file => file.path))
    const nextFiles = [...mergeFiles]
    for (const path of pdfPaths) {
      if (existingPaths.has(path)) continue

      existingPaths.add(path)
      nextFiles.push({ path, name: basename(path) })
    }

    mergeFiles = nextFiles
  }

  async function addMergeFiles(): Promise<void> {
    const selected = await open({
      multiple: true,
      filters: [{ name: 'PDF Documents', extensions: ['pdf'] }],
    })
    if (!selected) return
    const paths = Array.isArray(selected) ? selected : [selected]
    addMergeFilePaths(paths)
  }

  function removeMergeFile(index: number): void {
    mergeFiles = mergeFiles.filter((_, i) => i !== index)
  }

  function moveMergeFile(index: number, direction: -1 | 1): void {
    const targetIndex = index + direction
    if (targetIndex < 0 || targetIndex >= mergeFiles.length) return

    const nextFiles = [...mergeFiles]
    const [moved] = nextFiles.splice(index, 1)
    nextFiles.splice(targetIndex, 0, moved)
    mergeFiles = nextFiles
  }

  async function chooseMergeOutput(): Promise<string | null> {
    const path = await save({
      filters: [{ name: 'PDF Document', extensions: ['pdf'] }],
      defaultPath: 'merged.pdf',
    })
    if (path) {
      mergeOutputPath = path
    }
    return path
  }

  async function selectMergeOutput(): Promise<void> {
    await chooseMergeOutput()
  }

  function onMergeDragStart(e: DragEvent, index: number): void {
    mergeDragSourceIndex = index
    if (e.dataTransfer) {
      e.dataTransfer.effectAllowed = 'move'
      e.dataTransfer.setData('text/plain', String(index))
    }
  }

  function onMergeDragOver(e: DragEvent, index: number): void {
    e.preventDefault()
    e.stopPropagation()
    mergeDragOverIndex = index
    if (e.dataTransfer) e.dataTransfer.dropEffect = 'move'
  }

  function onMergeDrop(e: DragEvent, targetIndex: number): void {
    e.preventDefault()
    e.stopPropagation()

    const externalPaths = getDroppedPdfPaths(e)
    if (externalPaths.length > 0) {
      addMergeFilePaths(externalPaths)
      mergeDragOverIndex = null
      mergeDragSourceIndex = null
      return
    }

    const sourceIndex = mergeDragSourceIndex
    if (sourceIndex === null || sourceIndex === targetIndex) {
      mergeDragOverIndex = null
      mergeDragSourceIndex = null
      return
    }

    const newList = [...mergeFiles]
    const [moved] = newList.splice(sourceIndex, 1)
    newList.splice(targetIndex, 0, moved)
    mergeFiles = newList
    mergeDragOverIndex = null
    mergeDragSourceIndex = null
  }

  function onMergeDragEnd(): void {
    mergeDragOverIndex = null
    mergeDragSourceIndex = null
    isMergeFileDropActive = false
  }

  function getDroppedPdfPaths(e: DragEvent): string[] {
    const files = Array.from(e.dataTransfer?.files ?? [])
    return files.map(file => (file as TauriDroppedFile).path ?? '').filter(path => path.length > 0)
  }

  function onMergeFileDragOver(e: DragEvent): void {
    e.preventDefault()
    e.stopPropagation()
    isMergeFileDropActive = true
    if (e.dataTransfer) e.dataTransfer.dropEffect = 'copy'
  }

  function onMergeFileDragLeave(e: DragEvent): void {
    e.stopPropagation()
    if (e.currentTarget === e.target) {
      isMergeFileDropActive = false
    }
  }

  function onMergeFileDrop(e: DragEvent): void {
    e.preventDefault()
    e.stopPropagation()
    isMergeFileDropActive = false

    const paths = getDroppedPdfPaths(e)
    if (paths.length === 0) {
      toastStore.toastError(t('errors.openFailed'))
      return
    }

    addMergeFilePaths(paths)
  }

  function resetOperationFeedback(): void {
    error = null
    success = null
    progress = 0
  }

  function setOperationWorking(next: boolean): void {
    isWorking = next
  }

  function startProgressSimulation(step: number): () => void {
    const interval = setInterval(() => {
      progress = Math.min(progress + step, 90)
    }, 200)

    return () => clearInterval(interval)
  }

  async function runMerge(): Promise<void> {
    if (mergeFiles.length < 2) {
      error = t('mergeSplit.addFiles')
      return
    }
    const outputPath = mergeOutputPath || (await chooseMergeOutput())
    if (!outputPath) {
      error = t('mergeSplit.outputPath')
      return
    }

    let stopProgress: (() => void) | null = null

    await runModalOperationWorkflow({
      setWorking: setOperationWorking,
      resetFeedback: resetOperationFeedback,
      run: async () => {
        stopProgress = startProgressSimulation(10)
        await mergePdfs(
          mergeFiles.map(f => f.path),
          outputPath
        )
        progress = 100
        success = t('mergeSplit.successMerge')
        toastStore.toastSuccess(t('mergeSplit.successMerge'))
        setTimeout(onClose, 1500)
      },
      onError: err => {
        error = err instanceof Error ? err.message : t('errors.mergeFailed')
        toastStore.toastError(t('errors.mergeFailed'))
      },
      finish: () => {
        stopProgress?.()
        stopProgress = null
      },
    })
  }

  async function chooseSplitOutput(): Promise<string | null> {
    const selected = await open({
      directory: true,
      title: 'Choose output directory',
    })
    if (selected && typeof selected === 'string') {
      splitOutputDir = selected
      return selected
    }
    return null
  }

  async function selectSplitOutput(): Promise<void> {
    await chooseSplitOutput()
  }

  async function runSplit(): Promise<void> {
    if (!splitDocId || !splitSource) {
      error = t('errors.openFailed')
      return
    }
    if (!splitRangeInput.trim() || !splitRangeValid) {
      error = t('mergeSplit.invalidPageRange')
      return
    }
    const outputDir = splitOutputDir || (await chooseSplitOutput())
    if (!outputDir) {
      error = t('mergeSplit.outputDirectory')
      return
    }

    const indices = parsePageRanges(splitRangeInput, splitPageCount)
    if (indices.length === 0) return

    const ranges: PageRange[] = indicesToContiguousRanges(indices)
    let stopProgress: (() => void) | null = null

    await runModalOperationWorkflow({
      setWorking: setOperationWorking,
      resetFeedback: resetOperationFeedback,
      run: async () => {
        stopProgress = startProgressSimulation(15)
        await splitPdf(splitSource, ranges, outputDir)
        progress = 100
        success = t('mergeSplit.successSplit')
        toastStore.toastSuccess(t('mergeSplit.successSplit'))
        setTimeout(onClose, 1500)
      },
      onError: err => {
        error = err instanceof Error ? err.message : t('errors.splitFailed')
        toastStore.toastError(t('errors.splitFailed'))
      },
      finish: () => {
        stopProgress?.()
        stopProgress = null
      },
    })
  }

  const canMerge = $derived(mergeFiles.length >= 2 && !isWorking)
  const canSplit = $derived(
    !!splitDocId && splitRangeInput.trim().length > 0 && splitRangeValid && !isWorking
  )

  function onKeyDown(e: KeyboardEvent): void {
    if (e.key === 'Escape') {
      e.preventDefault()
      onClose()
    }
  }

  onMount(() => {
    if (mode !== 'merge') return undefined

    let disposed = false
    let unlisten: (() => void) | null = null

    try {
      void getCurrentWebview()
        .onDragDropEvent(event => {
          if (event.payload.type === 'enter' || event.payload.type === 'over') {
            isMergeFileDropActive = true
            return
          }

          if (event.payload.type === 'leave') {
            isMergeFileDropActive = false
            return
          }

          isMergeFileDropActive = false
          addMergeFilePaths(event.payload.paths)
        })
        .then(nextUnlisten => {
          if (disposed) {
            nextUnlisten()
            return
          }

          unlisten = nextUnlisten
        })
        .catch(err => {
          console.error('[MergeSplit] Failed to listen for dropped PDFs:', err)
        })
    } catch (err) {
      console.debug('[MergeSplit] Native file drops unavailable outside Tauri:', err)
    }

    return () => {
      disposed = true
      unlisten?.()
      unlisten = null
    }
  })
</script>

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
  aria-label={mode === 'merge' ? t('mergeSplit.mergeTitle') : t('mergeSplit.splitTitle')}
>
  <div class="modal merge-split-modal">
    <div class="modal-header">
      <h2 class="modal-title">
        {mode === 'merge' ? t('mergeSplit.mergeTitle') : t('mergeSplit.splitTitle')}
      </h2>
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

    <div class="modal-body">
      {#if mode === 'merge'}
        <div class="section-header">
          <span class="section-label"
            >{t('mergeSplit.sourceFiles', { count: mergeFiles.length })}</span
          >
          <button class="toolbar-btn" onclick={addMergeFiles}>
            <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
              <path
                d="M6 1v10M1 6h10"
                stroke="currentColor"
                stroke-width="1.5"
                stroke-linecap="round"
              />
            </svg>
            {t('mergeSplit.addFiles')}
          </button>
        </div>

        {#if mergeFiles.length === 0}
          <div
            class="merge-drop-zone"
            class:drag-active={isMergeFileDropActive}
            role="button"
            tabindex="0"
            aria-label={t('mergeSplit.dropZoneLabel')}
            onclick={addMergeFiles}
            ondragover={onMergeFileDragOver}
            ondragleave={onMergeFileDragLeave}
            ondrop={onMergeFileDrop}
            onkeydown={e => {
              if (e.key === 'Enter') addMergeFiles()
            }}
          >
            <svg width="32" height="32" viewBox="0 0 32 32" fill="none" aria-hidden="true">
              <path
                d="M16 4v16M8 12l8-8 8 8M6 24h20"
                stroke="currentColor"
                stroke-width="1.5"
                stroke-linecap="round"
                stroke-linejoin="round"
              />
            </svg>
            <p>{t('mergeSplit.dropZoneLabel')}</p>
          </div>
        {:else}
          <ul
            class="merge-file-list"
            class:drag-active={isMergeFileDropActive}
            role="list"
            ondragover={onMergeFileDragOver}
            ondragleave={onMergeFileDragLeave}
            ondrop={onMergeFileDrop}
          >
            {#each mergeFiles as file, i (file.path)}
              <!-- svelte-ignore a11y_no_static_element_interactions -->
              <li
                class="merge-file-item"
                class:drag-over={mergeDragOverIndex === i}
                draggable="true"
                ondragstart={e => onMergeDragStart(e, i)}
                ondragover={e => onMergeDragOver(e, i)}
                ondrop={e => onMergeDrop(e, i)}
                ondragend={onMergeDragEnd}
                role="listitem"
                aria-label={t('mergeSplit.fileItemLabel', { index: i + 1, name: file.name })}
              >
                <svg
                  width="12"
                  height="16"
                  viewBox="0 0 12 16"
                  fill="none"
                  aria-hidden="true"
                  class="drag-handle"
                >
                  <circle cx="4" cy="4" r="1.5" fill="currentColor" opacity="0.4" />
                  <circle cx="8" cy="4" r="1.5" fill="currentColor" opacity="0.4" />
                  <circle cx="4" cy="8" r="1.5" fill="currentColor" opacity="0.4" />
                  <circle cx="8" cy="8" r="1.5" fill="currentColor" opacity="0.4" />
                  <circle cx="4" cy="12" r="1.5" fill="currentColor" opacity="0.4" />
                  <circle cx="8" cy="12" r="1.5" fill="currentColor" opacity="0.4" />
                </svg>

                <span class="merge-file-order">{i + 1}</span>

                <span class="merge-file-name">{file.name}</span>

                <div class="merge-order-controls" aria-label={`Move ${file.name}`}>
                  <button
                    class="icon-btn merge-order-btn"
                    onclick={() => moveMergeFile(i, -1)}
                    disabled={i === 0}
                    aria-label={`Move ${file.name} up`}
                    title="Move up"
                  >
                    <svg width="10" height="10" viewBox="0 0 10 10" fill="none" aria-hidden="true">
                      <path d="M5 2L2 5h6L5 2z" fill="currentColor" />
                    </svg>
                  </button>
                  <button
                    class="icon-btn merge-order-btn"
                    onclick={() => moveMergeFile(i, 1)}
                    disabled={i === mergeFiles.length - 1}
                    aria-label={`Move ${file.name} down`}
                    title="Move down"
                  >
                    <svg width="10" height="10" viewBox="0 0 10 10" fill="none" aria-hidden="true">
                      <path d="M5 8l3-3H2l3 3z" fill="currentColor" />
                    </svg>
                  </button>
                </div>

                <button
                  class="icon-btn merge-remove-btn"
                  onclick={() => removeMergeFile(i)}
                  aria-label={`${t('mergeSplit.removeFile')}: ${file.name}`}
                >
                  <svg width="10" height="10" viewBox="0 0 10 10" fill="none" aria-hidden="true">
                    <path
                      d="M2 2l6 6M8 2L2 8"
                      stroke="currentColor"
                      stroke-width="1.5"
                      stroke-linecap="round"
                    />
                  </svg>
                </button>
              </li>
            {/each}
          </ul>
        {/if}

        <div class="field-row">
          <label for="merge-output" class="field-label">{t('mergeSplit.outputPath')}</label>
          <div class="field-input-group">
            <input
              id="merge-output"
              class="input selectable"
              type="text"
              readonly
              placeholder="/path/to/output.pdf"
              value={mergeOutputPath}
              aria-label={t('mergeSplit.outputPath')}
            />
            <button class="toolbar-btn" onclick={selectMergeOutput}>
              {t('mergeSplit.browse')}
            </button>
          </div>
        </div>
      {:else}
        <div class="split-source-info">
          <svg width="20" height="24" viewBox="0 0 20 24" fill="none" aria-hidden="true">
            <path
              d="M2 2h10l6 6v14H2V2z"
              stroke="currentColor"
              stroke-width="1.25"
              stroke-linejoin="round"
            />
            <path d="M12 2v6h6" stroke="currentColor" stroke-width="1.25" stroke-linecap="round" />
          </svg>
          <div class="split-source-details">
            <span class="split-source-name">{documentStore.activeDocument?.fileName ?? '—'}</span>
            <span class="split-source-meta"
              >{t('mergeSplit.pageCount', { count: splitPageCount })}</span
            >
          </div>
        </div>

        <div class="field-row">
          <label for="split-ranges" class="field-label">{t('mergeSplit.pageRangesLabel')}</label>
          <input
            id="split-ranges"
            class="input selectable"
            class:input-error={splitRangeInput.trim() && !splitRangeValid}
            type="text"
            bind:value={splitRangeInput}
            placeholder={t('mergeSplit.pageRangesPlaceholder')}
            aria-label={t('mergeSplit.pageRangesLabel')}
            aria-invalid={splitRangeInput.trim() ? !splitRangeValid : undefined}
            aria-describedby="split-ranges-hint split-ranges-error"
          />
          <p id="split-ranges-hint" class="field-hint">{t('mergeSplit.pageRangesHint')}</p>
          {#if splitRangeInput.trim() && !splitRangeValid}
            <p id="split-ranges-error" class="field-error" role="alert">
              {t('mergeSplit.invalidPageRange')}
            </p>
          {/if}
        </div>

        {#if splitPreview().length > 0}
          <div class="split-preview">
            <span class="section-label"
              >{t('mergeSplit.outputFiles', { count: splitPreview().length })}</span
            >
            <ul class="split-preview-list">
              {#each splitPreview() as part, i (i)}
                <li class="split-preview-item">
                  <span class="split-part-num">{t('mergeSplit.partLabel', { index: i + 1 })}</span>
                  <span class="split-part-pages">
                    {part.label} ({t('mergeSplit.pageCount', { count: part.count })})
                  </span>
                </li>
              {/each}
            </ul>
          </div>
        {/if}

        <div class="field-row">
          <label for="split-output" class="field-label">{t('mergeSplit.outputDirectory')}</label>
          <div class="field-input-group">
            <input
              id="split-output"
              class="input selectable"
              type="text"
              readonly
              placeholder="/path/to/output/"
              value={splitOutputDir}
            />
            <button class="toolbar-btn" onclick={selectSplitOutput}>
              {t('actions.browse')}
            </button>
          </div>
        </div>
      {/if}

      {#if isWorking}
        <div class="operation-progress">
          <p class="progress-label">
            {mode === 'merge' ? t('mergeSplit.merging') : t('mergeSplit.splitting')}
          </p>
          <div class="progress-bar">
            <div class="progress-bar-fill" style="width: {progress}%;"></div>
          </div>
        </div>
      {/if}

      {#if error}
        <div class="operation-error" role="alert">{error}</div>
      {/if}

      {#if success}
        <div class="operation-success" role="status">{success}</div>
      {/if}
    </div>

    <div class="modal-footer">
      <button class="toolbar-btn" onclick={onClose} disabled={isWorking}>
        {t('actions.cancel')}
      </button>
      {#if mode === 'merge'}
        <button
          class="toolbar-btn primary"
          onclick={runMerge}
          disabled={!canMerge}
          aria-label={t('mergeSplit.mergeBtn')}
        >
          {t('mergeSplit.mergeBtn')}
        </button>
      {:else}
        <button
          class="toolbar-btn primary"
          onclick={runSplit}
          disabled={!canSplit}
          aria-label={t('mergeSplit.splitBtn')}
        >
          {t('mergeSplit.splitBtn')}
        </button>
      {/if}
    </div>
  </div>
</div>

<style>
  .merge-split-modal {
    width: 540px;
    max-width: 95vw;
  }

  .section-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    margin-bottom: var(--space-4);
  }

  .section-label {
    font-size: var(--text-xs);
    font-weight: var(--weight-semibold);
    color: var(--text-tertiary);
    text-transform: uppercase;
    letter-spacing: var(--tracking-wide);
  }

  .merge-drop-zone {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-16);
    border: 2px dashed var(--border-strong);
    border-radius: var(--border-radius-md);
    cursor: pointer;
    color: var(--text-tertiary);
    margin-bottom: var(--space-8);
    transition:
      border-color var(--duration-fast) var(--ease-out),
      background-color var(--duration-fast) var(--ease-out);
  }

  .merge-drop-zone:hover {
    border-color: var(--color-primary-400);
    background-color: var(--surface-active);
    color: var(--text-accent);
  }

  .merge-drop-zone.drag-active,
  .merge-file-list.drag-active {
    border-color: var(--color-primary-500);
    background-color: var(--surface-active);
    color: var(--text-accent);
  }

  .merge-drop-zone p {
    font-size: var(--text-sm);
  }

  .merge-file-list {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin-bottom: var(--space-8);
    max-height: 220px;
    overflow-y: auto;
    border: var(--border-width) solid transparent;
    border-radius: var(--border-radius-sm);
    transition:
      border-color var(--duration-fast) var(--ease-out),
      background-color var(--duration-fast) var(--ease-out);
  }

  .merge-file-item {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
    background-color: var(--surface-hover);
    border-radius: var(--border-radius-sm);
    border: var(--border-width) solid transparent;
    cursor: grab;
    transition: background-color var(--duration-fast) var(--ease-out);
  }

  .merge-file-item.drag-over {
    border-color: var(--color-primary-400);
    background-color: var(--surface-active);
  }

  .drag-handle {
    color: var(--icon-muted);
    flex-shrink: 0;
    cursor: grab;
  }

  .merge-file-order {
    font-size: var(--text-xs);
    font-weight: var(--weight-semibold);
    color: var(--text-tertiary);
    width: 18px;
    text-align: right;
    flex-shrink: 0;
  }

  .merge-file-name {
    flex: 1;
    font-size: var(--text-sm);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    min-width: 0;
  }

  .merge-order-controls {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    flex-shrink: 0;
  }

  .merge-order-btn {
    width: 22px;
    height: 22px;
    color: var(--icon-muted);
    opacity: 0.85;
  }

  .merge-order-btn:disabled {
    opacity: 0.25;
    cursor: not-allowed;
  }

  .merge-order-btn:not(:disabled):hover {
    color: var(--text-accent);
    opacity: 1;
  }

  .merge-remove-btn {
    width: 20px;
    height: 20px;
    color: var(--icon-muted);
    opacity: 0;
    flex-shrink: 0;
    transition: opacity var(--duration-fast) var(--ease-out);
  }

  .merge-file-item:hover .merge-remove-btn {
    opacity: 1;
  }

  .field-row {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin-bottom: var(--space-6);
  }

  .field-label {
    font-size: var(--text-xs);
    font-weight: var(--weight-medium);
    color: var(--text-secondary);
  }

  .field-input-group {
    display: flex;
    gap: var(--space-3);
  }

  .field-input-group .input {
    flex: 1;
  }

  .field-hint {
    font-size: var(--text-xs);
    color: var(--text-tertiary);
    line-height: var(--leading-relaxed);
  }

  .field-error {
    font-size: var(--text-xs);
    color: var(--text-danger);
  }

  .input-error {
    border-color: var(--color-danger-500);
  }

  .input-error:focus {
    border-color: var(--color-danger-500);
    box-shadow: 0 0 0 2px rgba(198, 40, 40, 0.2);
  }

  .split-source-info {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-4) var(--space-4);
    background-color: var(--surface-hover);
    border-radius: var(--border-radius-sm);
    margin-bottom: var(--space-8);
    color: var(--text-secondary);
  }

  .split-source-details {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    min-width: 0;
  }

  .split-source-name {
    font-size: var(--text-sm);
    font-weight: var(--weight-medium);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .split-source-meta {
    font-size: var(--text-xs);
    color: var(--text-tertiary);
  }

  .split-preview {
    margin-bottom: var(--space-6);
  }

  .split-preview-list {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    margin-top: var(--space-3);
    max-height: 150px;
    overflow-y: auto;
  }

  .split-preview-item {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-2) var(--space-3);
    background-color: var(--surface-hover);
    border-radius: var(--border-radius-sm);
  }

  .split-part-num {
    font-size: var(--text-xs);
    font-weight: var(--weight-semibold);
    color: var(--text-accent);
    min-width: 40px;
  }

  .split-part-pages {
    font-size: var(--text-xs);
    color: var(--text-secondary);
  }

  .operation-progress {
    margin-top: var(--space-6);
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .progress-label {
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }

  .operation-error {
    margin-top: var(--space-4);
    padding: var(--space-4);
    background-color: var(--color-danger-50);
    border: var(--border-width) solid var(--color-danger-500);
    border-radius: var(--border-radius-sm);
    font-size: var(--text-sm);
    color: var(--text-danger);
  }

  .operation-success {
    margin-top: var(--space-4);
    padding: var(--space-4);
    background-color: var(--color-success-50);
    border: var(--border-width) solid var(--color-success-500);
    border-radius: var(--border-radius-sm);
    font-size: var(--text-sm);
    color: var(--text-success);
  }
</style>
