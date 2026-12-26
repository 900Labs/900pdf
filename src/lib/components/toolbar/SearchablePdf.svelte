<script lang="ts">
  import { onMount } from 'svelte'
  import { save } from '@tauri-apps/plugin-dialog'
  import { listen } from '@tauri-apps/api/event'
  import {
    cancelOcrSearchablePdf,
    exportOcrSearchablePdf,
    inspectOcrAvailability,
  } from '$lib/api/pdf/index.js'
  import type { OpenDocument } from '$lib/domain/document/contracts.js'
  import { t } from '$lib/i18n/index.js'
  import { documentStore } from '$lib/stores/app.js'
  import { toErrorMessage } from '$lib/stores/core/operation.js'
  import { settingsStore } from '$lib/stores/settings/index.js'
  import { toastStore } from '$lib/stores/ui/index.js'

  interface Props {
    source: Pick<OpenDocument, 'docId' | 'fileName' | 'filePath' | 'pageCount'>
    opener: HTMLButtonElement | null
    parsePages: (input: string, pageCount: number) => number[] | null
    onclose: () => void
  }

  const { source, opener, parsePages, onclose }: Props = $props()
  let dialog: HTMLDialogElement
  let closed = false
  let phase = $state<'checking' | 'ready' | 'choosing' | 'saving' | 'canceling'>('checking')
  let installed = $state<string[]>([])
  let selected = $state<string[]>([])
  let pages = $state('')
  let mixedPages = $state(false)
  let error = $state('')
  let progress = $state<{ completedPages: number; totalPages: number } | null>(null)
  let activeJob: string | null = null
  let jobStarted = false
  let stopListening: (() => void) | null = null

  function newJobId(): string {
    if (typeof crypto.randomUUID === 'function') return crypto.randomUUID()
    const bytes = crypto.getRandomValues(new Uint8Array(16))
    bytes[6] = (bytes[6] & 0x0f) | 0x40
    bytes[8] = (bytes[8] & 0x3f) | 0x80
    const hex = Array.from(bytes, byte => byte.toString(16).padStart(2, '0')).join('')
    return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`
  }

  function cancelActive(): void {
    if (!activeJob) return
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
          error = t('toolbar.ocr.cancelFailed')
        }
      })
      .catch(() => {
        if (!closed && activeJob === jobId) {
          phase = 'saving'
          error = t('toolbar.ocr.cancelFailed')
        }
      })
  }
  const language = $derived(selected.join('+'))
  const range = $derived(pages.trim() ? parsePages(pages, source.pageCount) : null)
  const invalidPages = $derived(!!pages.trim() && !range)
  const invalidLanguages = $derived(!language || language.length > 96)
  const canSave = $derived(phase === 'ready' && !invalidPages && !invalidLanguages)
  const names = $derived(
    typeof Intl.DisplayNames === 'function'
      ? new Intl.DisplayNames(settingsStore.language, { type: 'language', fallback: 'none' })
      : undefined
  )

  function close(): void {
    if (closed) return
    const trigger = opener
    closed = true
    if (activeJob && phase !== 'canceling') cancelActive()
    dialog.close()
    onclose()
    trigger?.focus({ preventScroll: true })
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
    close()
    toastStore.toastError(t('toolbar.ocr.sourceChanged'))
    return false
  }

  onMount(() => {
    dialog.showModal()
    const dispose = documentStore.subscribeActiveDocument(next => {
      // Even if the user switches back before the save picker resolves, cancel this request.
      if (!closed && next !== source.docId) {
        close()
        toastStore.toastError(t('toolbar.ocr.sourceChanged'))
      }
    })
    if (current()) void inspect()
    return () => {
      if (activeJob && phase !== 'canceling') cancelActive()
      closed = true
      stopListening?.()
      stopListening = null
      dispose()
    }
  })

  async function inspect(): Promise<void> {
    try {
      const availability = await inspectOcrAvailability()
      if (!current()) return
      if (!availability.supported) {
        error = availability.reason || t('toolbar.ocr.engineUnavailable')
        return
      }
      installed = [
        ...new Set(
          availability.languages.filter(
            code => code !== 'osd' && /^[A-Za-z0-9_-]{1,96}$/.test(code)
          )
        ),
      ]
      if (!installed.length) {
        error = t('toolbar.ocr.noLanguages')
        return
      }
      selected = [installed.includes('eng') ? 'eng' : installed[0]]
    } catch {
      error = t('toolbar.ocr.errorInspectAvailability')
    } finally {
      phase = 'ready'
    }
  }

  async function saveCopy(): Promise<void> {
    if (!canSave || !current()) return
    error = ''
    const allowMixedPages = mixedPages
    phase = 'choosing'
    try {
      const outputPath = await save({
        title: t('toolbar.ocr.saveSearchable'),
        filters: [{ name: t('dialog.pdfDocuments'), extensions: ['pdf'] }],
        defaultPath: source.fileName.replace(/\.pdf$/i, '') + '_searchable.pdf',
      })
      if (!outputPath || !current()) return
      if (outputPath === source.filePath) {
        error = t('toolbar.ocr.chooseCopy')
        return
      }
      phase = 'saving'
      progress = null
      const jobId = newJobId()
      activeJob = jobId
      const unlisten = await listen<{ jobId: string; completedPages: number; totalPages: number }>(
        'ocr-searchable-pdf-progress',
        event => {
          const value = event.payload
          if (
            !value ||
            typeof value !== 'object' ||
            closed ||
            activeJob !== value.jobId ||
            !Number.isInteger(value.completedPages) ||
            !Number.isInteger(value.totalPages) ||
            value.totalPages <= 0 ||
            value.completedPages < 0 ||
            value.completedPages > value.totalPages
          )
            return
          progress = { completedPages: value.completedPages, totalPages: value.totalPages }
        }
      )
      if (!current()) {
        unlisten()
        return
      }
      stopListening = unlisten
      jobStarted = true
      const result = await exportOcrSearchablePdf({
        docId: source.docId,
        jobId,
        pageIndices: range,
        language,
        pageSegmentationMode: null,
        outputPath,
        ...(allowMixedPages ? { mixedPages: true } : {}),
      })
      if (closed) return
      activeJob = null
      if (result.canceled) {
        close()
        return
      }
      if (!result.supported || !result.outputPath) {
        error = result.reason || t('toolbar.ocr.errorSearchable')
        return
      }
      close()
      toastStore.toastSuccess(t('toolbar.ocr.savedSearchable'))
    } catch (cause) {
      if (!closed) error = toErrorMessage(cause) || t('toolbar.ocr.errorSearchable')
    } finally {
      activeJob = null
      jobStarted = false
      stopListening?.()
      stopListening = null
      if (!closed) phase = 'ready'
    }
  }
</script>

<dialog
  bind:this={dialog}
  class="modal"
  aria-labelledby="ocr-title"
  aria-describedby="ocr-summary"
  oncancel={event => {
    event.preventDefault()
    if (phase === 'saving') cancelActive()
    else if (phase !== 'canceling') close()
  }}
  onkeydown={event => event.stopPropagation()}
>
  <div class="modal-header">
    <h2 class="modal-title" id="ocr-title">{t('toolbar.ocr.searchablePdf')}</h2>
  </div>
  <div class="modal-body">
    <p id="ocr-summary">{t('toolbar.ocr.searchableSummary')}</p>
    {#if installed.length}
      <fieldset disabled={phase !== 'ready'}>
        <legend>{t('toolbar.ocr.installedLanguages')}</legend>
        <div class="languages">
          {#each installed as code (code)}
            {@const name = /^[a-z]{3}$/.test(code) ? names?.of(code) : undefined}
            <label>
              <input
                type="checkbox"
                value={code}
                aria-label={code}
                aria-describedby={name ? 'ocr-' + code : undefined}
                bind:group={selected}
                onchange={() => (error = '')}
              />
              <bdi>{code}</bdi>
              {#if name}<span id={'ocr-' + code}>{name}</span>{/if}
            </label>
          {/each}
        </div>
      </fieldset>
      {#if invalidLanguages}
        <p role="alert">{t('toolbar.ocr.selectLanguages')}</p>
      {/if}
      <div>
        <label for="ocr-pages">{t('toolbar.printDialog.pages')}</label>
        <input
          id="ocr-pages"
          class="form-input"
          aria-invalid={invalidPages}
          aria-describedby="ocr-pages-help"
          placeholder="1-3, 5"
          dir="ltr"
          bind:value={pages}
          disabled={phase !== 'ready'}
          oninput={() => (error = '')}
        />
        <p id="ocr-pages-help">{t('toolbar.ocr.pagesHelp', { count: source.pageCount })}</p>
      </div>
      {#if invalidPages}
        <p role="alert">{t('toolbar.ocr.errorPagesList')}</p>
      {/if}
      <div class="mixed-pages">
        <label for="ocr-mixed-pages">
          <input
            id="ocr-mixed-pages"
            type="checkbox"
            bind:checked={mixedPages}
            onchange={() => (error = '')}
            aria-describedby="ocr-mixed-pages-help"
            disabled={phase !== 'ready'}
          />
          {t('toolbar.ocr.mixedPages')}
        </label>
        <p id="ocr-mixed-pages-help">{t('toolbar.ocr.mixedPagesHelp')}</p>
      </div>
    {/if}
    {#if error}
      <p role="alert">{error}</p>
    {/if}
    {#if phase === 'checking' || phase === 'saving' || phase === 'canceling'}
      <div role="status">
        {phase === 'checking'
          ? t('toolbar.ocr.checkingLanguages')
          : phase === 'canceling'
            ? t('toolbar.ocr.canceling')
            : t('toolbar.ocr.savingSearchable')}
        {#if progress && phase !== 'checking'}
          <span>{progress.completedPages} / {progress.totalPages}</span>
          <progress
            aria-label={t('toolbar.ocr.savingSearchable')}
            value={progress.completedPages}
            max={progress.totalPages}
          ></progress>
        {:else}
          <progress aria-hidden="true"></progress>
        {/if}
      </div>
    {/if}
  </div>
  <div class="modal-footer">
    <button
      class="toolbar-btn"
      onclick={() => (phase === 'saving' ? cancelActive() : close())}
      disabled={phase === 'canceling'}
    >
      {t('dialog.cancel')}
    </button>
    <button class="toolbar-btn primary" onclick={saveCopy} disabled={!canSave}>
      {t('toolbar.ocr.saveCopy')}
    </button>
  </div>
</dialog>

<style>
  dialog {
    margin: auto;
    padding: 0;
    width: min(460px, 92vw);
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

  fieldset {
    border: none;
    min-width: 0;
  }

  legend,
  label[for] {
    font-weight: var(--weight-semibold);
  }

  .languages {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(150px, 100%), 1fr));
    max-height: 24vh;
    overflow-y: auto;
    margin-top: var(--space-2);
    border: var(--border-width) solid var(--border-default);
    border-radius: var(--border-radius-sm);
  }

  .languages label {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2);
    cursor: pointer;
  }

  .languages label:has(:checked) {
    background: var(--surface-active);
  }

  span,
  #ocr-pages-help {
    color: var(--text-secondary);
  }

  .mixed-pages label {
    display: flex;
    align-items: flex-start;
    gap: var(--space-2);
    cursor: pointer;
  }

  #ocr-mixed-pages-help {
    color: var(--text-secondary);
    margin-top: var(--space-1);
  }

  .form-input,
  progress {
    width: 100%;
    margin-block: var(--space-2);
  }

  [role='alert'] {
    color: var(--text-danger);
  }

  .modal-footer {
    flex-wrap: wrap;
  }
</style>
