<script lang="ts">
  import { onMount, tick } from 'svelte'
  import { save } from '@tauri-apps/plugin-dialog'
  import { listen } from '@tauri-apps/api/event'
  import {
    exportPdfToDocx,
    inspectOcrAvailability,
    cancelOcrSearchablePdf,
  } from '$lib/api/pdf/index.js'
  import { toApiError } from '$lib/api/core/errors.js'
  import type { OpenDocument } from '$lib/domain/document/contracts.js'
  import { t } from '$lib/i18n/index.js'
  import { documentStore } from '$lib/stores/app.js'
  import { toastStore } from '$lib/stores/ui/index.js'
  import { isPendingRedactionError } from './actions.js'
  import OcrLanguagePicker from './OcrLanguagePicker.svelte'
  import { installedOcrLanguages, validOcrSelection } from './ocr-languages.js'

  interface Props {
    source: Pick<OpenDocument, 'docId' | 'fileName' | 'filePath' | 'pageCount'>
    opener: HTMLButtonElement | null
    onclose: () => void
    onBusyChange: (busy: boolean) => void
  }
  const { source, opener, onclose, onBusyChange }: Props = $props()
  let dialog: HTMLDialogElement
  let closed = false
  let phase = $state<'ready' | 'choosing' | 'saving' | 'canceling' | 'complete'>('ready')
  let error = $state('')
  let pagesWithoutText = $state(0)
  let pictureCount = $state(0)
  let ocrPageCount = $state(0)
  let includeHiddenText = $state(false)
  let useOcr = $state(false)
  let recognizeMixedPages = $state(false)
  let installed = $state<string[]>([])
  let selected = $state<string[]>([])
  let languageStatus = $state<'idle' | 'loading' | 'ready' | 'unavailable'>('idle')
  let languageEpoch = 0
  let progress = $state<{ completedPages: number; totalPages: number } | null>(null)
  let activeJob = $state<string | null>(null)
  let jobStarted = false
  let stopListening: (() => void) | null = null
  let abortRegistration: (() => void) | null = null
  let errorAlert = $state<HTMLElement | undefined>()
  let progressRegion = $state<HTMLElement | undefined>()
  let resultRegion = $state<HTMLElement | undefined>()
  const validLanguage = $derived(validOcrSelection(selected, installed))
  const canSave = $derived(
    phase === 'ready' && (!useOcr || (languageStatus === 'ready' && validLanguage))
  )

  function newJobId(): string {
    if (typeof crypto.randomUUID === 'function') return crypto.randomUUID()
    const bytes = crypto.getRandomValues(new Uint8Array(16))
    bytes[6] = (bytes[6] & 0x0f) | 0x40
    bytes[8] = (bytes[8] & 0x3f) | 0x80
    const hex = Array.from(bytes, byte => byte.toString(16).padStart(2, '0')).join('')
    return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`
  }
  async function showError(message: string): Promise<void> {
    error = message
    await tick()
    if (closed) return
    errorAlert?.focus({ preventScroll: true })
    errorAlert?.scrollIntoView?.({ block: 'nearest' })
  }
  function close(): void {
    if (closed) return
    const trigger = opener
    closed = true
    languageEpoch += 1
    abortRegistration?.()
    if (activeJob && jobStarted && phase !== 'canceling')
      void cancelOcrSearchablePdf(activeJob).catch(() => {})
    activeJob = null
    dialog.close()
    onclose()
    trigger?.focus({ preventScroll: true })
  }
  function sourceChanged(): void {
    const message =
      phase === 'saving' || phase === 'canceling'
        ? t('toolbar.pdfa.copyUnknown')
        : t('toolbar.export.docxSourceChanged')
    close()
    toastStore.toastError(message)
  }
  function current(): boolean {
    if (closed) return false
    const active = documentStore.activeDocument
    if (
      active?.docId === source.docId &&
      active.filePath === source.filePath &&
      documentStore.pageCount === source.pageCount
    )
      return true
    sourceChanged()
    return false
  }
  onMount(() => {
    dialog.showModal()
    const dispose = documentStore.subscribeActiveDocument(next => {
      if (!closed && next !== source.docId) sourceChanged()
    })
    current()
    return () => {
      if (!closed && activeJob && jobStarted && phase !== 'canceling')
        void cancelOcrSearchablePdf(activeJob).catch(() => {})
      closed = true
      activeJob = null
      languageEpoch += 1
      abortRegistration?.()
      stopListening?.()
      stopListening = null
      dispose()
    }
  })
  async function inspectLanguages(): Promise<void> {
    const epoch = ++languageEpoch
    languageStatus = 'loading'
    try {
      const availability = await inspectOcrAvailability()
      if (epoch !== languageEpoch || !current() || !useOcr) return
      if (!availability.supported) {
        installed = []
        selected = []
        languageStatus = 'unavailable'
        return
      }
      const next = installedOcrLanguages(availability.languages)
      if (selected.some(code => !next.includes(code))) selected = []
      installed = next
      languageStatus = 'ready'
    } catch {
      if (epoch === languageEpoch && current() && useOcr) {
        installed = []
        selected = []
        languageStatus = 'unavailable'
      }
    }
  }
  async function changeOcr(event: Event): Promise<void> {
    const enabled = (event.currentTarget as HTMLInputElement).checked
    recognizeMixedPages = false
    error = ''
    languageEpoch += 1
    selected = []
    installed = []
    languageStatus = 'idle'
    if (enabled) {
      await tick()
      if (!closed && useOcr) void inspectLanguages()
    }
  }
  function cancelActive(): void {
    if (!activeJob || phase === 'canceling') return
    if (!jobStarted) {
      activeJob = null
      close()
      return
    }
    const jobId = activeJob
    phase = 'canceling'
    void cancelOcrSearchablePdf(jobId)
      .then(accepted => {
        if (!accepted && !closed && activeJob === jobId) {
          phase = 'saving'
          void showError(t('toolbar.ocr.cancelFailed'))
        }
      })
      .catch(() => {
        if (!closed && activeJob === jobId) {
          phase = 'saving'
          void showError(t('toolbar.ocr.cancelFailed'))
        }
      })
  }
  async function saveCopy(): Promise<void> {
    if (!canSave || !current()) return
    const useHiddenText = includeHiddenText
    const ocrLanguage = useOcr ? selected.join('+') : null
    const useMixedPages = useOcr && recognizeMixedPages
    error = ''
    phase = 'choosing'
    onBusyChange(true)
    try {
      const outputPath = await save({
        title: t('toolbar.export.docxSave'),
        filters: [{ name: t('toolbar.export.docx'), extensions: ['docx'] }],
        defaultPath: source.fileName.replace(/\.pdf$/i, '') + '.docx',
      })
      if (!current() || !outputPath) return
      if (!/\.docx$/i.test(outputPath) || outputPath === source.filePath) {
        await showError(t('toolbar.export.docxNewFile'))
        return
      }
      phase = 'saving'
      let jobId: string | null = null
      if (ocrLanguage) {
        progress = null
        jobId = newJobId()
        activeJob = jobId
        const listening = listen<{ jobId: string; completedPages: number; totalPages: number }>(
          'ocr-searchable-pdf-progress',
          event => {
            const value = event.payload
            if (
              !value ||
              closed ||
              activeJob !== value.jobId ||
              !Number.isSafeInteger(value.completedPages) ||
              !Number.isSafeInteger(value.totalPages) ||
              value.totalPages !== source.pageCount ||
              value.completedPages < 0 ||
              value.completedPages > value.totalPages ||
              (progress && value.completedPages < progress.completedPages)
            )
              return
            progress = { completedPages: value.completedPages, totalPages: value.totalPages }
          }
        )
        const aborted = new Promise<null>(resolve => {
          abortRegistration = () => resolve(null)
        })
        const unlisten = await Promise.race([listening, aborted])
        abortRegistration = null
        if (!unlisten) {
          void listening.then(stop => stop()).catch(() => {})
          return
        }
        if (!current() || activeJob !== jobId) {
          unlisten()
          return
        }
        stopListening = unlisten
        jobStarted = true
        await tick()
        if (!current() || activeJob !== jobId) return
        progressRegion?.focus({ preventScroll: true })
        progressRegion?.scrollIntoView?.({ block: 'nearest' })
      }
      const request = {
        docId: source.docId,
        outputPath,
        ...(useHiddenText ? { includeHiddenText: true } : {}),
      }
      const result = await exportPdfToDocx(
        ocrLanguage && jobId
          ? {
              ...request,
              ocrLanguage,
              jobId,
              ...(useMixedPages ? { recognizeMixedPages: true } : {}),
            }
          : request
      )
      if (!current()) return
      activeJob = null
      if (
        !result ||
        !Number.isSafeInteger(result.pictureCount) ||
        result.pictureCount < 0 ||
        !Number.isSafeInteger(result.ocrPageCount) ||
        result.ocrPageCount < 0 ||
        result.ocrPageCount > result.pageCount - result.pagesWithoutText ||
        (!ocrLanguage && result.ocrPageCount !== 0)
      ) {
        await showError(t('toolbar.pdfa.copyUnknown'))
        return
      }
      if (
        !result.supported &&
        result.outputPath === null &&
        result.pageCount === source.pageCount &&
        Number.isSafeInteger(result.pageCount) &&
        result.pageCount > 0 &&
        result.pictureCount === 0 &&
        result.ocrPageCount === 0 &&
        result.pagesWithoutText === result.pageCount
      ) {
        await showError(
          t(
            ocrLanguage
              ? 'toolbar.export.docxOcrNoText'
              : useHiddenText
                ? 'toolbar.export.docxWordNoTextIncluded'
                : 'toolbar.export.docxWordNoTextExcluded'
          )
        )
        return
      }
      if (
        !result.supported ||
        result.outputPath !== outputPath ||
        !Number.isInteger(result.pageCount) ||
        result.pageCount < 1 ||
        result.pageCount !== source.pageCount ||
        !Number.isInteger(result.pagesWithoutText) ||
        result.pagesWithoutText < 0 ||
        result.pagesWithoutText >= result.pageCount
      ) {
        await showError(t('toolbar.pdfa.copyUnknown'))
        return
      }
      pagesWithoutText = result.pagesWithoutText
      pictureCount = result.pictureCount
      ocrPageCount = result.ocrPageCount
      error = ''
      phase = 'complete'
      await tick()
      if (!closed) {
        resultRegion?.focus({ preventScroll: true })
        resultRegion?.scrollIntoView?.({ block: 'nearest' })
      }
    } catch (failure) {
      if (current()) {
        const apiError = toApiError(failure)
        if (
          apiError.details?.kind === 'response_payload_invalid' &&
          apiError.details?.command === 'export_pdf_to_docx'
        ) {
          await showError(t('toolbar.pdfa.copyUnknown'))
          return
        }
        if (isPendingRedactionError(apiError)) {
          await showError(t('toolbar.export.pendingRedactions'))
          return
        }
        const canceled =
          apiError.code === 'InvalidInput' && apiError.message === 'Word export canceled.'
        const missing =
          apiError.code === 'InvalidInput' && apiError.message === 'Word OCR language unavailable.'
        if (missing) {
          selected = []
          void inspectLanguages()
        }
        await showError(
          t(
            canceled
              ? 'toolbar.export.docxOcrCanceled'
              : missing
                ? 'toolbar.export.docxOcrUnavailable'
                : 'toolbar.export.docxFailed'
          )
        )
      }
    } finally {
      activeJob = null
      jobStarted = false
      stopListening?.()
      stopListening = null
      onBusyChange(false)
      if (!closed && phase !== 'complete') {
        includeHiddenText = false
        recognizeMixedPages = false
        progress = null
        phase = 'ready'
      }
    }
  }
</script>

<dialog
  bind:this={dialog}
  class="modal"
  aria-labelledby="word-export-title"
  aria-describedby="word-export-summary"
  oncancel={event => {
    event.preventDefault()
    if (phase === 'ready' || phase === 'complete') close()
    else if (phase === 'saving' && activeJob) cancelActive()
  }}
  onkeydown={event => event.stopPropagation()}
>
  <div class="modal-header">
    <h2 class="modal-title" id="word-export-title">{t('toolbar.export.docx')}</h2>
  </div>
  <div class="modal-body">
    {#if phase === 'complete'}
      <div id="word-export-summary" role="status" tabindex="-1" bind:this={resultRegion}>
        <p>{t('toolbar.export.docxSaved')}</p>
        <p>{t('toolbar.export.docxPictures', { count: pictureCount })}</p>
        {#if useOcr}<p>{t('toolbar.export.docxOcrPages', { count: ocrPageCount })}</p>{/if}
        {#if ocrPageCount > 0}<p>{t('toolbar.export.docxOcrAccuracy')}</p>{/if}
      </div>
    {:else}
      <p id="word-export-summary">{t('toolbar.export.docxSummary')}</p>
      <div class="hidden-option">
        <label for="docx-include-hidden">
          <input
            id="docx-include-hidden"
            type="checkbox"
            bind:checked={includeHiddenText}
            aria-describedby="docx-include-hidden-help"
            disabled={phase !== 'ready'}
            onchange={() => (error = '')}
          />
          {t('toolbar.export.docxIncludeHidden')}
        </label>
        <p id="docx-include-hidden-help" class="hint">
          {t('toolbar.export.docxIncludeHiddenHelp')}
        </p>
      </div>
      <div class="hidden-option">
        <label for="docx-ocr"
          ><input
            id="docx-ocr"
            type="checkbox"
            bind:checked={useOcr}
            disabled={phase !== 'ready'}
            aria-describedby="docx-ocr-help"
            onchange={changeOcr}
          />{t('toolbar.export.docxOcr')}</label
        >
        <p id="docx-ocr-help" class="hint">{t('toolbar.export.docxOcrHelp')}</p>
        {#if useOcr}
          <label for="docx-mixed-pages">
            <input
              id="docx-mixed-pages"
              type="checkbox"
              bind:checked={recognizeMixedPages}
              disabled={phase !== 'ready'}
              aria-describedby="docx-mixed-pages-help"
              onchange={() => (error = '')}
            />
            {t('toolbar.ocr.mixedPages')}
          </label>
          <p id="docx-mixed-pages-help" class="hint">{t('toolbar.ocr.mixedPagesHelp')}</p>
          {#if languageStatus === 'loading'}<p role="status">
              {t('toolbar.ocr.checkingLanguages')}
            </p>
          {:else if languageStatus === 'unavailable'}<p role="alert">
              {t('toolbar.export.docxOcrUnavailable')}
            </p>
          {:else if languageStatus === 'ready'}
            {#if installed.length}
              <OcrLanguagePicker
                {installed}
                bind:selected
                disabled={phase !== 'ready'}
                idPrefix="docx-ocr-"
                onchange={() => (error = '')}
              />
              {#if selected.length}<p>
                  {t('toolbar.pdfa.selectedLanguages')}: <bdi dir="ltr">{selected.join(' + ')}</bdi>
                </p>{/if}
              {#if !validLanguage}<p role="alert">{t('toolbar.ocr.selectLanguages')}</p>{/if}
            {:else}<p role="alert">{t('toolbar.ocr.noLanguages')}</p>{/if}
          {/if}
          <button
            class="toolbar-btn"
            onclick={() => void inspectLanguages()}
            disabled={phase !== 'ready' || languageStatus === 'loading'}
            >{t('toolbar.pdfa.refreshLanguages')}</button
          >
        {/if}
      </div>
      <p class="hint">{t('toolbar.export.docxNewFile')}</p>
    {/if}
    {#if error}<p role="alert" class="problem" tabindex="-1" bind:this={errorAlert}>{error}</p>{/if}
    {#if (phase === 'saving' || phase === 'canceling') && activeJob}
      <div role="status" tabindex="-1" bind:this={progressRegion}>
        <p>
          {phase === 'canceling' ? t('toolbar.ocr.canceling') : t('toolbar.export.docxOcrProgress')}
        </p>
        <p>{progress ? `${progress.completedPages} / ${progress.totalPages}` : '\u00a0'}</p>
        {#if progress}<progress
            aria-label={t('toolbar.export.docxOcrProgress')}
            value={progress.completedPages}
            max={progress.totalPages}
          ></progress>{:else}<progress aria-label={t('toolbar.export.docxOcrProgress')}
          ></progress>{/if}
      </div>
    {:else if phase === 'saving'}<p role="status">{t('security.saving')}</p>{/if}
    {#if phase === 'complete' && pagesWithoutText > 0}
      <p role="alert" class="warning">
        {t('toolbar.export.docxMissingText', { count: pagesWithoutText })}
      </p>
    {/if}
  </div>
  <div class="modal-footer">
    <button
      class="toolbar-btn"
      onclick={() => (phase === 'saving' && activeJob ? cancelActive() : close())}
      disabled={phase === 'choosing' || phase === 'canceling' || (phase === 'saving' && !activeJob)}
    >
      {phase === 'complete' ? t('actions.close') : t('dialog.cancel')}
    </button>
    {#if phase !== 'complete'}
      <button class="toolbar-btn primary" onclick={saveCopy} disabled={!canSave}
        >{t('toolbar.export.docxSave')}</button
      >
    {/if}
  </div>
</dialog>

<style>
  dialog {
    margin: auto;
    padding: 0;
    width: min(520px, 92vw);
    color: var(--text-primary);
    font-size: var(--text-sm);
    overflow-wrap: anywhere;
  }
  dialog::backdrop {
    background: var(--surface-overlay);
  }
  .modal-body {
    display: grid;
    gap: var(--space-4);
  }
  .hint {
    color: var(--text-secondary);
  }
  .hidden-option {
    display: grid;
    gap: var(--space-2);
  }
  .hidden-option label {
    display: flex;
    align-items: flex-start;
    gap: var(--space-2);
  }
  .problem {
    color: var(--text-danger);
  }
  .warning {
    border-inline-start: 3px solid var(--text-accent);
    padding-inline-start: var(--space-3);
  }
  .modal-footer {
    flex-wrap: wrap;
  }
</style>
