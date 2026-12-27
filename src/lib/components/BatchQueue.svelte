<script lang="ts">
  import { onMount } from 'svelte'
  import { open, save } from '@tauri-apps/plugin-dialog'
  import { runBatchJob } from '$lib/api/pdf/index.js'
  import type {
    PdfBatchJob,
    PdfBatchJobResult,
    PdfBatchJobStatus,
    PdfBatchOperation,
    PdfRedactionMark,
  } from '$lib/api/pdf/index.js'
  import { annotationStore, documentStore } from '$lib/stores/app.js'
  import { toastStore } from '$lib/stores/ui/index.js'
  import { t } from '$lib/i18n/index.js'
  import { basename } from '$lib/utils/core/paths.js'
  import {
    indicesToContiguousRanges,
    isValidPageRange,
    parsePageRanges,
  } from '$lib/utils/format/pageRanges.js'

  interface Props {
    onClose: () => void
  }

  type QueueItem = PdfBatchJob & {
    status: PdfBatchJobStatus
    result: PdfBatchJobResult | null
  }

  type BatchPreset = {
    id: string
    name: string
    createdAt: string
    jobs: PdfBatchJob[]
  }

  const { onClose }: Props = $props()
  const PRESET_STORAGE_KEY = '900pdf.batch.presets.v1'

  let jobs = $state<QueueItem[]>([])
  let presets = $state<BatchPreset[]>([])
  let presetName = $state('')
  let selectedPresetId = $state('')
  let isRunning = $state(false)
  let cancelRequested = $state(false)
  let pageRangeInput = $state('')
  let splitRangeInput = $state('')
  let imageFormat = $state<'png' | 'jpeg' | 'tiff'>('png')
  let imageDpi = $state(144)
  let textFormat = $state<'txt' | 'rtf' | 'html' | 'xml'>('txt')
  let ocrLanguage = $state('eng')
  let ocrDpi = $state(200)

  const activeDoc = $derived(documentStore.activeDocument)
  const pageCount = $derived(documentStore.pageCount)
  const pendingCount = $derived(jobs.filter(job => job.status === 'pending').length)
  const failedCount = $derived(jobs.filter(job => job.status === 'failed').length)
  const succeededCount = $derived(jobs.filter(job => job.status === 'succeeded').length)
  const redactionMarks = $derived<PdfRedactionMark[]>(
    annotationStore.items
      .filter(annotation => annotation.annotationType === 'Redaction')
      .map(annotation => ({
        pageIndex: annotation.pageIndex,
        bounds: annotation.bounds,
      }))
  )

  onMount(() => {
    presets = readPresets()
    const preventCloseWhileRunning = (event: KeyboardEvent) => {
      if (isRunning && event.key === 'Escape') {
        event.preventDefault()
        event.stopImmediatePropagation()
      }
    }
    document.addEventListener('keydown', preventCloseWhileRunning, { capture: true })
    return () => {
      // A host-level modal replacement cannot cancel the current IPC, but it
      // must not allow the remaining queue to start without a visible UI.
      cancelRequested = true
      document.removeEventListener('keydown', preventCloseWhileRunning, { capture: true })
    }
  })

  function nextJobId(): string {
    return `job-${Date.now()}-${Math.random().toString(36).slice(2, 8)}`
  }

  function cloneJob(job: PdfBatchJob): PdfBatchJob {
    return JSON.parse(JSON.stringify(job)) as PdfBatchJob
  }

  function clearInvisibleTextPermission(operation: PdfBatchOperation): PdfBatchOperation {
    if (operation.kind !== 'exportText' && operation.kind !== 'exportTables') return operation
    const copy = { ...operation }
    delete copy.includeHiddenText
    return copy
  }

  // Presets create new jobs, so each loaded job needs fresh permission.
  function withoutInvisibleTextPermission(job: PdfBatchJob): PdfBatchJob {
    const copy = cloneJob(job)
    return { ...copy, operation: clearInvisibleTextPermission(copy.operation) }
  }

  function setInvisibleTextPermission(id: string, allowed: boolean): void {
    if (isRunning) return
    jobs = jobs.map(job => {
      if (job.id !== id || job.status === 'running' || job.status === 'succeeded') return job
      if (job.operation.kind !== 'exportText' && job.operation.kind !== 'exportTables') return job
      const operation = { ...job.operation }
      if (allowed) operation.includeHiddenText = true
      else delete operation.includeHiddenText
      return { ...job, operation }
    })
  }

  function queueJob(label: string, operation: PdfBatchOperation): void {
    jobs = [
      ...jobs,
      {
        id: nextJobId(),
        label,
        operation,
        status: 'pending',
        result: null,
      },
    ]
  }

  function activePdfPath(): string | null {
    const path = activeDoc?.filePath
    if (!path) {
      toastStore.toastError(t('batch.errorOpenPdf'))
      return null
    }
    return path
  }

  function outputBaseName(path: string): string {
    return basename(path).replace(/\.pdf$/i, '') || 'document'
  }

  function parseOptionalPageIndices(input: string): number[] | null {
    const trimmed = input.trim()
    if (!trimmed) return null
    if (!isValidPageRange(trimmed, pageCount)) {
      toastStore.toastError(t('batch.errorPageRange'))
      return null
    }
    return parsePageRanges(trimmed, pageCount)
  }

  function parseRequiredRanges(input: string) {
    const trimmed = input.trim()
    if (!trimmed) {
      toastStore.toastError(t('batch.errorSplitRangeEmpty'))
      return null
    }
    if (!isValidPageRange(trimmed, pageCount)) {
      toastStore.toastError(t('batch.errorSplitRange'))
      return null
    }
    return indicesToContiguousRanges(parsePageRanges(trimmed, pageCount))
  }

  async function chooseSavePath(defaultPath: string, extensions: string[]): Promise<string | null> {
    return await save({
      defaultPath,
      filters: [{ name: extensions.join('/').toUpperCase(), extensions }],
    })
  }

  async function chooseOutputDir(): Promise<string | null> {
    const selected = await open({ directory: true, multiple: false })
    return typeof selected === 'string' ? selected : null
  }

  async function addMergeJob(): Promise<void> {
    const selected = await open({
      multiple: true,
      filters: [{ name: 'PDF Documents', extensions: ['pdf'] }],
    })
    const paths = Array.isArray(selected) ? selected : selected ? [selected] : []
    if (paths.length < 2) {
      toastStore.toastError(t('batch.errorMergeMinFiles'))
      return
    }
    const outputPath = await chooseSavePath('merged.pdf', ['pdf'])
    if (!outputPath) return
    queueJob(t('batch.labelMerge', { count: paths.length }), {
      kind: 'merge',
      paths,
      outputPath,
    })
  }

  async function addSplitJob(): Promise<void> {
    const inputPath = activePdfPath()
    if (!inputPath) return
    const ranges = parseRequiredRanges(splitRangeInput)
    if (!ranges) return
    const outputDir = await chooseOutputDir()
    if (!outputDir) return
    queueJob(t('batch.labelSplit', { name: basename(inputPath) }), {
      kind: 'split',
      path: inputPath,
      ranges,
      outputDir,
    })
  }

  async function addOptimizeJob(): Promise<void> {
    const inputPath = activePdfPath()
    if (!inputPath) return
    const outputPath = await chooseSavePath(`${outputBaseName(inputPath)}_optimized.pdf`, ['pdf'])
    if (!outputPath) return
    queueJob(t('batch.labelOptimize', { name: basename(inputPath) }), {
      kind: 'optimize',
      inputPath,
      outputPath,
    })
  }

  async function addImageExportJob(): Promise<void> {
    const inputPath = activePdfPath()
    if (!inputPath) return
    const pageIndices = parseOptionalPageIndices(pageRangeInput)
    if (pageRangeInput.trim() && !pageIndices) return
    const outputDir = await chooseOutputDir()
    if (!outputDir) return
    queueJob(t('batch.labelExportImages', { name: basename(inputPath) }), {
      kind: 'exportImages',
      inputPath,
      pageIndices,
      format: imageFormat,
      dpi: imageDpi,
      outputDir,
      filePrefix: outputBaseName(inputPath),
    })
  }

  async function addTextExportJob(): Promise<void> {
    const inputPath = activePdfPath()
    if (!inputPath) return
    const outputPath = await chooseSavePath(`${outputBaseName(inputPath)}.${textFormat}`, [
      textFormat,
    ])
    if (!outputPath) return
    queueJob(t('batch.labelExportText', { format: textFormat.toUpperCase() }), {
      kind: 'exportText',
      inputPath,
      format: textFormat,
      outputPath,
    })
  }

  async function addTableExportJob(): Promise<void> {
    const inputPath = activePdfPath()
    if (!inputPath) return
    const pageIndices = parseOptionalPageIndices(pageRangeInput)
    if (pageRangeInput.trim() && !pageIndices) return
    const outputPath = await chooseSavePath(`${outputBaseName(inputPath)}_tables.csv`, ['csv'])
    if (!outputPath) return
    queueJob(t('batch.labelExportTables'), {
      kind: 'exportTables',
      inputPath,
      pageIndices,
      outputPath,
    })
  }

  async function addOcrJob(): Promise<void> {
    const inputPath = activePdfPath()
    if (!inputPath) return
    const pageIndices = parseOptionalPageIndices(pageRangeInput)
    if (pageRangeInput.trim() && !pageIndices) return
    const outputPath = await chooseSavePath(`${outputBaseName(inputPath)}_ocr.txt`, ['txt'])
    if (!outputPath) return
    queueJob(t('batch.labelExportOcr'), {
      kind: 'ocrText',
      inputPath,
      pageIndices,
      language: ocrLanguage.trim() || null,
      pageSegmentationMode: null,
      dpi: ocrDpi,
      outputPath,
    })
  }

  async function addRedactionJob(): Promise<void> {
    const inputPath = activePdfPath()
    if (!inputPath) return
    if (redactionMarks.length === 0) {
      toastStore.toastError(t('batch.errorNoRedactionMarks'))
      return
    }
    const outputPath = await chooseSavePath(`${outputBaseName(inputPath)}_redacted.pdf`, ['pdf'])
    if (!outputPath) return
    queueJob(t('batch.labelRedact', { count: redactionMarks.length }), {
      kind: 'redact',
      inputPath,
      marks: redactionMarks,
      outputPath,
    })
  }

  function removeJob(id: string): void {
    if (isRunning) return
    jobs = jobs.filter(job => job.id !== id)
  }

  function clearQueue(): void {
    if (isRunning) return
    jobs = []
  }

  function retryFailed(): void {
    jobs = jobs.map(job =>
      job.status === 'failed' || job.status === 'cancelled'
        ? { ...job, status: 'pending', result: null }
        : job
    )
  }

  function cancelQueue(): void {
    cancelRequested = true
  }

  function operationInputs(operation: PdfBatchOperation): string[] {
    if (operation.kind === 'merge') return operation.paths
    if (operation.kind === 'split') return [operation.path]
    return [operation.inputPath]
  }

  async function runQueue(): Promise<void> {
    if (isRunning || jobs.length === 0) return
    isRunning = true
    cancelRequested = false
    const protectedPaths = new Set(
      jobs.flatMap(job => [
        ...operationInputs(job.operation),
        ...(job.status === 'succeeded' ? (job.result?.outputPaths ?? []) : []),
      ])
    )

    try {
      for (const job of jobs) {
        if (cancelRequested) {
          jobs = jobs.map(item =>
            item.status === 'pending'
              ? {
                  ...item,
                  operation: clearInvisibleTextPermission(item.operation),
                  status: 'cancelled' as const,
                }
              : item
          )
          break
        }
        if (job.status === 'succeeded') continue
        jobs = jobs.map(item => (item.id === job.id ? { ...item, status: 'running' } : item))

        const batchJob: PdfBatchJob = {
          id: job.id,
          label: job.label,
          operation: job.operation,
        }
        const result = await runSingleBatchJob(
          batchJob,
          'outputPath' in batchJob.operation ? [...protectedPaths] : undefined
        )
        if (result.status === 'succeeded') {
          for (const path of result.outputPaths) protectedPaths.add(path)
        }
        jobs = jobs.map(item =>
          item.id === job.id
            ? {
                ...item,
                operation:
                  result.status === 'succeeded'
                    ? item.operation
                    : clearInvisibleTextPermission(item.operation),
                status: result.status,
                result,
              }
            : item
        )
      }
    } finally {
      jobs = jobs.map(item =>
        item.status === 'succeeded'
          ? item
          : { ...item, operation: clearInvisibleTextPermission(item.operation) }
      )
      isRunning = false
    }

    const failed = jobs.filter(job => job.status === 'failed').length
    const succeeded = jobs.filter(job => job.status === 'succeeded').length
    if (failed > 0) {
      toastStore.toastError(t('batch.batchFailedJobs', { count: failed }))
    } else {
      toastStore.toastSuccess(t('batch.batchSucceeded', { count: succeeded }))
    }
  }

  async function runSingleBatchJob(
    batchJob: PdfBatchJob,
    protectedPaths?: string[]
  ): Promise<PdfBatchJobResult> {
    try {
      return await runBatchJob(batchJob, protectedPaths)
    } catch (error) {
      const completedAt = new Date().toISOString()
      return {
        id: batchJob.id,
        label: batchJob.label,
        kind: batchJob.operation.kind,
        status: 'failed',
        outputPaths: [],
        message: error instanceof Error ? error.message : String(error),
        warnings: [],
        startedAt: completedAt,
        completedAt,
        durationMs: 0,
      }
    }
  }

  function readPresets(): BatchPreset[] {
    try {
      return JSON.parse(localStorage.getItem(PRESET_STORAGE_KEY) ?? '[]') as BatchPreset[]
    } catch {
      return []
    }
  }

  function writePresets(nextPresets: BatchPreset[]): void {
    presets = nextPresets
    localStorage.setItem(PRESET_STORAGE_KEY, JSON.stringify(nextPresets))
  }

  function savePreset(): void {
    const name = presetName.trim()
    if (!name) {
      toastStore.toastError(t('batch.errorNamePreset'))
      return
    }
    if (jobs.length === 0) {
      toastStore.toastError(t('batch.errorAddJobBeforePreset'))
      return
    }
    const nextPreset: BatchPreset = {
      id: nextJobId(),
      name,
      createdAt: new Date().toISOString(),
      jobs: jobs.map(job =>
        withoutInvisibleTextPermission({ id: job.id, label: job.label, operation: job.operation })
      ),
    }
    writePresets([nextPreset, ...presets.filter(preset => preset.name !== name)].slice(0, 20))
    selectedPresetId = nextPreset.id
    toastStore.toastSuccess(t('batch.presetSaved'))
  }

  function loadPreset(): void {
    const preset = presets.find(item => item.id === selectedPresetId)
    if (!preset || isRunning) return
    jobs = preset.jobs.map(job => ({
      ...withoutInvisibleTextPermission(job),
      id: nextJobId(),
      status: 'pending' as const,
      result: null,
    }))
    presetName = preset.name
  }

  function deletePreset(): void {
    if (!selectedPresetId) return
    writePresets(presets.filter(preset => preset.id !== selectedPresetId))
    selectedPresetId = ''
  }

  function statusLabel(status: PdfBatchJobStatus): string {
    switch (status) {
      case 'pending':
        return t('batch.statusPending')
      case 'running':
        return t('batch.statusRunning')
      case 'succeeded':
        return t('batch.statusSucceeded')
      case 'failed':
        return t('batch.statusFailed')
      case 'skipped':
        return t('batch.statusSkipped')
      case 'cancelled':
        return t('batch.statusCancelled')
    }
  }

  function operationSummary(operation: PdfBatchOperation): string {
    switch (operation.kind) {
      case 'merge':
        return t('batch.summaryMerge', {
          count: operation.paths.length,
          output: basename(operation.outputPath),
        })
      case 'split':
        return t('batch.summarySplit', {
          input: basename(operation.path),
          output: basename(operation.outputDir),
        })
      case 'optimize':
      case 'exportText':
      case 'exportTables':
      case 'ocrText':
      case 'redact':
        return t('batch.summarySingle', {
          input: basename(operation.inputPath),
          output: basename(operation.outputPath),
        })
      case 'exportImages':
        return t('batch.summaryImages', {
          input: basename(operation.inputPath),
          output: basename(operation.outputDir),
        })
    }
  }
</script>

<div class="modal-backdrop">
  <div class="batch-modal" role="dialog" aria-modal="true" aria-label={t('batch.ariaLabel')}>
    <header class="batch-header">
      <div>
        <h2>{t('batch.title')}</h2>
        <p>
          {t('batch.summary', {
            succeeded: succeededCount,
            failed: failedCount,
            pending: pendingCount,
          })}
        </p>
      </div>
      <button
        class="icon-close"
        type="button"
        onclick={onClose}
        disabled={isRunning}
        aria-label={t('actions.close')}>×</button
      >
    </header>

    <div class="batch-grid">
      <section class="builder">
        <h3>{t('batch.addJobs')}</h3>
        <div class="field-row">
          <label>
            {t('batch.pages')}
            <input
              bind:value={pageRangeInput}
              placeholder={t('batch.pagesPlaceholder')}
              disabled={!activeDoc || isRunning}
            />
          </label>
          <label>
            {t('batch.splitRanges')}
            <input
              bind:value={splitRangeInput}
              placeholder={t('batch.splitRangesPlaceholder')}
              disabled={!activeDoc || isRunning}
            />
          </label>
        </div>

        <div class="field-row">
          <label>
            {t('batch.image')}
            <select bind:value={imageFormat} disabled={isRunning}>
              <option value="png">PNG</option>
              <option value="jpeg">JPEG</option>
              <option value="tiff">TIFF</option>
            </select>
          </label>
          <label>
            {t('batch.dpi')}
            <input
              type="number"
              min="72"
              max="600"
              step="12"
              bind:value={imageDpi}
              disabled={isRunning}
            />
          </label>
          <label>
            {t('batch.ocr')}
            <input bind:value={ocrLanguage} placeholder="eng" disabled={isRunning} />
          </label>
        </div>

        <div class="field-row">
          <label>
            {t('batch.text')}
            <select bind:value={textFormat} disabled={isRunning}>
              <option value="txt">TXT</option>
              <option value="rtf">RTF</option>
              <option value="html">HTML</option>
              <option value="xml">XML</option>
            </select>
          </label>
          <label>
            {t('batch.ocrDpi')}
            <input
              type="number"
              min="100"
              max="300"
              step="25"
              bind:value={ocrDpi}
              disabled={isRunning}
            />
          </label>
        </div>

        <div class="job-buttons">
          <button type="button" onclick={addMergeJob} disabled={isRunning}
            >{t('batch.mergePdfs')}</button
          >
          <button type="button" onclick={addSplitJob} disabled={!activeDoc || isRunning}
            >{t('batch.split')}</button
          >
          <button type="button" onclick={addOptimizeJob} disabled={!activeDoc || isRunning}
            >{t('batch.compress')}</button
          >
          <button type="button" onclick={addImageExportJob} disabled={!activeDoc || isRunning}
            >{t('batch.images')}</button
          >
          <button type="button" onclick={addTextExportJob} disabled={!activeDoc || isRunning}
            >{t('batch.text')}</button
          >
          <button type="button" onclick={addTableExportJob} disabled={!activeDoc || isRunning}
            >{t('batch.tables')}</button
          >
          <button type="button" onclick={addOcrJob} disabled={!activeDoc || isRunning}
            >{t('batch.ocr')}</button
          >
          <button
            type="button"
            onclick={addRedactionJob}
            disabled={!activeDoc || redactionMarks.length === 0 || isRunning}
          >
            {t('batch.redact')}
          </button>
        </div>

        <div class="preset-row">
          <input
            bind:value={presetName}
            placeholder={t('batch.presetNamePlaceholder')}
            disabled={isRunning}
          />
          <button type="button" onclick={savePreset} disabled={isRunning || jobs.length === 0}
            >{t('batch.save')}</button
          >
        </div>
        <p class="preset-warning">{t('batch.invisiblePresetReset')}</p>
        <div class="preset-row">
          <select
            value={selectedPresetId}
            onchange={event => (selectedPresetId = event.currentTarget.value)}
            disabled={isRunning || presets.length === 0}
          >
            <option value="">{t('batch.savedPresets')}</option>
            {#each presets as preset (preset.id)}
              <option value={preset.id}>{preset.name}</option>
            {/each}
          </select>
          <button type="button" onclick={loadPreset} disabled={!selectedPresetId || isRunning}
            >{t('batch.load')}</button
          >
          <button type="button" onclick={deletePreset} disabled={!selectedPresetId || isRunning}
            >{t('batch.delete')}</button
          >
        </div>
      </section>

      <section class="queue">
        <div class="queue-title">
          <h3>{t('batch.queue')}</h3>
          <span>{t('batch.jobCount', { count: jobs.length })}</span>
        </div>

        {#if jobs.length === 0}
          <div class="empty-queue">{t('batch.emptyQueue')}</div>
        {:else}
          <ol class="job-list">
            {#each jobs as job (job.id)}
              <li class:failed={job.status === 'failed'} class:running={job.status === 'running'}>
                <div>
                  <strong>{job.label}</strong>
                  <span>{operationSummary(job.operation)}</span>
                  {#if job.operation.kind === 'exportText' || job.operation.kind === 'exportTables'}
                    <label class="hidden-choice">
                      <input
                        type="checkbox"
                        checked={job.operation.includeHiddenText === true}
                        disabled={isRunning ||
                          job.status === 'running' ||
                          job.status === 'succeeded'}
                        aria-label={`${t('toolbar.export.docxIncludeHidden')}: ${job.label} · ${basename(job.operation.outputPath)}`}
                        aria-describedby={`batch-hidden-help-${job.id}`}
                        onchange={event =>
                          setInvisibleTextPermission(job.id, event.currentTarget.checked)}
                      />
                      {t('toolbar.export.docxIncludeHidden')}
                    </label>
                    <p class="hidden-help" id={`batch-hidden-help-${job.id}`}>
                      {t('toolbar.export.invisibleTextHelp')}
                      {t('toolbar.export.invisibleTextWarning')}
                    </p>
                  {/if}
                  {#if job.result}
                    <small class:csv-result={job.operation.kind === 'exportTables'}
                      >{job.result.message}</small
                    >
                  {/if}
                </div>
                <div class="job-status">
                  <span>{statusLabel(job.status)}</span>
                  <button
                    type="button"
                    onclick={() => removeJob(job.id)}
                    disabled={isRunning}
                    aria-label={t('batch.ariaRemoveJob')}
                  >
                    ×
                  </button>
                </div>
              </li>
            {/each}
          </ol>
        {/if}

        <footer class="run-row">
          <button type="button" onclick={clearQueue} disabled={isRunning || jobs.length === 0}
            >{t('batch.clear')}</button
          >
          <button type="button" onclick={retryFailed} disabled={isRunning || failedCount === 0}
            >{t('batch.retryFailed')}</button
          >
          {#if isRunning}
            <button type="button" class="danger" onclick={cancelQueue}
              >{t('batch.stopAfterCurrent')}</button
            >
          {:else}
            <button type="button" class="primary" onclick={runQueue} disabled={jobs.length === 0}
              >{t('batch.runQueue')}</button
            >
          {/if}
        </footer>
      </section>
    </div>
  </div>
</div>

<style>
  .modal-backdrop {
    position: fixed;
    inset: 0;
    z-index: 1000;
    display: grid;
    place-items: center;
    padding: 24px;
    background: rgba(15, 23, 42, 0.38);
  }

  .batch-modal {
    display: flex;
    flex-direction: column;
    width: min(1040px, calc(100vw - 32px));
    max-height: min(760px, calc(100vh - 32px));
    overflow: hidden;
    border: 1px solid var(--border-default, rgba(0, 0, 0, 0.16));
    border-radius: 8px;
    background: var(--surface-0);
    color: var(--text-primary);
    box-shadow: 0 20px 48px rgba(15, 23, 42, 0.24);
  }

  .batch-header,
  .run-row,
  .queue-title,
  .preset-row,
  .field-row,
  .job-status {
    display: flex;
    align-items: center;
  }

  .batch-header {
    justify-content: space-between;
    gap: 16px;
    padding: 18px 20px;
    border-bottom: 1px solid var(--border-subtle, rgba(0, 0, 0, 0.08));
  }

  h2,
  h3,
  p {
    margin: 0;
  }

  h2 {
    font-size: 20px;
  }

  h3 {
    font-size: 14px;
    text-transform: uppercase;
    letter-spacing: 0;
    color: var(--text-secondary);
  }

  p,
  small,
  .queue-title span,
  .job-list span {
    color: var(--text-secondary);
    font-size: 12px;
  }

  .icon-close,
  .job-status button {
    display: inline-grid;
    width: 30px;
    height: 30px;
    place-items: center;
    border: 1px solid transparent;
    border-radius: 6px;
    background: transparent;
    color: inherit;
    cursor: pointer;
    font-size: 18px;
  }

  .batch-grid {
    display: grid;
    grid-template-columns: minmax(340px, 0.9fr) minmax(420px, 1.1fr);
    gap: 0;
    min-height: 0;
  }

  .builder,
  .queue {
    min-height: 0;
    padding: 18px 20px;
    overflow: auto;
  }

  .builder {
    border-right: 1px solid var(--border-subtle, rgba(0, 0, 0, 0.08));
  }

  .field-row,
  .preset-row {
    gap: 10px;
    margin-top: 12px;
  }

  label {
    display: grid;
    flex: 1;
    gap: 4px;
    min-width: 0;
    color: var(--text-secondary);
    font-size: 12px;
  }

  input,
  select {
    min-width: 0;
    height: 34px;
    border: 1px solid var(--border-default, rgba(0, 0, 0, 0.16));
    border-radius: 6px;
    background: var(--surface-0);
    color: var(--text-primary);
    padding: 0 10px;
    font: inherit;
  }

  .preset-warning {
    margin-top: 12px;
  }

  .hidden-choice {
    display: flex;
    align-items: flex-start;
    gap: 8px;
    margin-top: 8px;
    color: var(--text-primary);
    cursor: pointer;
  }

  .hidden-choice input {
    flex: none;
    width: 16px;
    height: 16px;
    margin: 0;
    padding: 0;
  }

  .hidden-help {
    margin-top: 4px;
    white-space: normal;
  }

  .job-buttons {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 8px;
    margin-top: 16px;
  }

  button {
    min-height: 34px;
    border: 1px solid var(--border-default, rgba(0, 0, 0, 0.16));
    border-radius: 6px;
    background: var(--surface-1);
    color: var(--text-primary);
    cursor: pointer;
    font: inherit;
  }

  button:hover:not(:disabled) {
    background: var(--surface-hover, rgba(0, 0, 0, 0.05));
  }

  button:disabled {
    cursor: not-allowed;
    opacity: 0.55;
  }

  button.primary {
    border-color: var(--color-primary, #20808d);
    background: var(--color-primary, #20808d);
    color: white;
  }

  button.danger {
    border-color: #b42318;
    color: #b42318;
  }

  .queue-title {
    justify-content: space-between;
    gap: 12px;
    margin-bottom: 12px;
  }

  .empty-queue {
    display: grid;
    min-height: 220px;
    place-items: center;
    border: 1px dashed var(--border-default, rgba(0, 0, 0, 0.16));
    border-radius: 8px;
    color: var(--text-secondary);
  }

  .job-list {
    display: grid;
    gap: 8px;
    margin: 0;
    padding: 0;
    list-style: none;
  }

  .job-list li {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto;
    gap: 12px;
    align-items: center;
    padding: 10px 12px;
    border: 1px solid var(--border-subtle, rgba(0, 0, 0, 0.08));
    border-radius: 8px;
    background: var(--surface-1);
  }

  .job-list li.running {
    border-color: var(--color-primary, #20808d);
  }

  .job-list li.failed {
    border-color: #d92d20;
  }

  .job-list strong,
  .job-list span,
  .job-list small {
    display: block;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .job-list small.csv-result {
    overflow: visible;
    white-space: normal;
    overflow-wrap: anywhere;
  }

  .job-status {
    gap: 8px;
  }

  .run-row {
    justify-content: flex-end;
    gap: 8px;
    margin-top: 16px;
  }

  @media (max-width: 860px) {
    .batch-grid {
      grid-template-columns: 1fr;
    }

    .builder {
      border-right: 0;
      border-bottom: 1px solid var(--border-subtle, rgba(0, 0, 0, 0.08));
    }
  }
</style>
