<script lang="ts">
  import { onMount, tick } from 'svelte'
  import { save } from '@tauri-apps/plugin-dialog'
  import { exportPdfToDocx } from '$lib/api/pdf/index.js'
  import type { OpenDocument } from '$lib/domain/document/contracts.js'
  import { t } from '$lib/i18n/index.js'
  import { documentStore } from '$lib/stores/app.js'
  import { toastStore } from '$lib/stores/ui/index.js'

  interface Props {
    source: Pick<OpenDocument, 'docId' | 'fileName' | 'filePath' | 'pageCount'>
    opener: HTMLButtonElement | null
    onclose: () => void
    onBusyChange: (busy: boolean) => void
  }

  const { source, opener, onclose, onBusyChange }: Props = $props()
  let dialog: HTMLDialogElement
  let closed = false
  let phase = $state<'ready' | 'choosing' | 'saving' | 'complete'>('ready')
  let error = $state('')
  let pagesWithoutText = $state(0)
  let pictureCount = $state(0)
  let includeHiddenText = $state(false)
  let errorAlert = $state<HTMLElement | undefined>()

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
    dialog.close()
    onclose()
    trigger?.focus({ preventScroll: true })
  }

  function sourceChanged(): void {
    const message =
      phase === 'saving' ? t('toolbar.pdfa.copyUnknown') : t('toolbar.export.docxSourceChanged')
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
      if (!closed && next !== source.docId) {
        sourceChanged()
      }
    })
    current()
    return () => {
      closed = true
      dispose()
    }
  })

  async function saveCopy(): Promise<void> {
    if (phase !== 'ready' || !current()) return
    const useHiddenText = includeHiddenText
    error = ''
    phase = 'choosing'
    onBusyChange(true)
    try {
      const outputPath = await save({
        title: t('toolbar.export.docxSave'),
        filters: [{ name: t('toolbar.export.docx'), extensions: ['docx'] }],
        defaultPath: source.fileName.replace(/\.pdf$/i, '') + '.docx',
      })
      if (!outputPath || !current()) return
      if (!/\.docx$/i.test(outputPath) || outputPath === source.filePath) {
        await showError(t('toolbar.export.docxNewFile'))
        return
      }
      phase = 'saving'
      const result = await exportPdfToDocx({
        docId: source.docId,
        outputPath,
        ...(useHiddenText ? { includeHiddenText: true } : {}),
      })
      if (!current()) return
      if (!Number.isSafeInteger(result.pictureCount) || result.pictureCount < 0) {
        await showError(t('toolbar.export.docxFailed'))
        return
      }
      if (
        !result.supported &&
        result.outputPath === null &&
        result.pageCount === source.pageCount &&
        Number.isSafeInteger(result.pageCount) &&
        result.pageCount > 0 &&
        result.pictureCount === 0 &&
        result.pagesWithoutText === result.pageCount
      ) {
        await showError(
          t(useHiddenText ? 'toolbar.export.docxNoText' : 'toolbar.export.docxNoTextExcluded')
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
        await showError(t('toolbar.export.docxFailed'))
        return
      }
      pagesWithoutText = result.pagesWithoutText
      pictureCount = result.pictureCount
      phase = 'complete'
    } catch {
      if (!closed) await showError(t('toolbar.export.docxFailed'))
    } finally {
      onBusyChange(false)
      if (!closed && phase !== 'complete') {
        includeHiddenText = false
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
  }}
  onkeydown={event => event.stopPropagation()}
>
  <div class="modal-header">
    <h2 class="modal-title" id="word-export-title">{t('toolbar.export.docx')}</h2>
  </div>
  <div class="modal-body">
    {#if phase === 'complete'}
      <div id="word-export-summary" role="status">
        <p>{t('toolbar.export.docxSaved')}</p>
        <p>{t('toolbar.export.docxPictures', { count: pictureCount })}</p>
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
      <p class="hint">{t('toolbar.export.docxNewFile')}</p>
    {/if}
    {#if error}<p role="alert" class="problem" tabindex="-1" bind:this={errorAlert}>{error}</p>{/if}
    {#if phase === 'saving'}<p role="status">{t('security.saving')}</p>{/if}
    {#if phase === 'complete' && pagesWithoutText > 0}
      <p role="alert" class="warning">
        {t('toolbar.export.docxMissingText', { count: pagesWithoutText })}
      </p>
    {/if}
  </div>
  <div class="modal-footer">
    <button
      class="toolbar-btn"
      onclick={close}
      disabled={phase === 'choosing' || phase === 'saving'}
    >
      {phase === 'complete' ? t('actions.close') : t('dialog.cancel')}
    </button>
    {#if phase !== 'complete'}
      <button class="toolbar-btn primary" onclick={saveCopy} disabled={phase !== 'ready'}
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
