<script lang="ts">
  import { onMount } from 'svelte'
  import { save } from '@tauri-apps/plugin-dialog'
  import { exportOcrSearchablePdf, inspectOcrAvailability } from '$lib/api/pdf/index.js'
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
  let phase = $state<'checking' | 'ready' | 'choosing' | 'saving'>('checking')
  let installed = $state<string[]>([])
  let selected = $state<string[]>([])
  let pages = $state('')
  let error = $state('')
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
      if (!closed && phase !== 'saving' && next !== source.docId) {
        close()
        toastStore.toastError(t('toolbar.ocr.sourceChanged'))
      }
    })
    if (current()) void inspect()
    return () => {
      closed = true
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
      const result = await exportOcrSearchablePdf({
        docId: source.docId,
        pageIndices: range,
        language,
        pageSegmentationMode: null,
        outputPath,
      })
      if (!result.supported || !result.outputPath) {
        error = result.reason || t('toolbar.ocr.errorSearchable')
        return
      }
      close()
      toastStore.toastSuccess(t('toolbar.ocr.savedSearchable'))
    } catch (cause) {
      error = toErrorMessage(cause) || t('toolbar.ocr.errorSearchable')
    } finally {
      phase = 'ready'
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
    if (phase !== 'saving') close()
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
    {/if}
    {#if error}
      <p role="alert">{error}</p>
    {/if}
    {#if phase === 'checking' || phase === 'saving'}
      <div role="status">
        {phase === 'checking'
          ? t('toolbar.ocr.checkingLanguages')
          : t('toolbar.ocr.savingSearchable')}
        <progress aria-hidden="true"></progress>
      </div>
    {/if}
  </div>
  <div class="modal-footer">
    <button class="toolbar-btn" onclick={close} disabled={phase === 'saving'}>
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
