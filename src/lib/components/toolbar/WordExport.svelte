<script lang="ts">
  import { onMount } from 'svelte'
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
    toastStore.toastError(t('toolbar.export.docxSourceChanged'))
    return false
  }

  onMount(() => {
    dialog.showModal()
    const dispose = documentStore.subscribeActiveDocument(next => {
      if (!closed && next !== source.docId) {
        close()
        toastStore.toastError(t('toolbar.export.docxSourceChanged'))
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
        error = t('toolbar.export.docxNewFile')
        return
      }
      phase = 'saving'
      const result = await exportPdfToDocx({ docId: source.docId, outputPath })
      if (!current()) return
      if (
        !result.supported &&
        result.outputPath === null &&
        result.pageCount > 0 &&
        result.pagesWithoutText === result.pageCount
      ) {
        error = t('toolbar.export.docxNoText')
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
        error = t('toolbar.export.docxFailed')
        return
      }
      pagesWithoutText = result.pagesWithoutText
      if (pagesWithoutText) phase = 'complete'
      else {
        close()
        toastStore.toastSuccess(t('toolbar.export.docxSaved'))
      }
    } catch {
      if (!closed) error = t('toolbar.export.docxFailed')
    } finally {
      onBusyChange(false)
      if (!closed && phase !== 'complete') phase = 'ready'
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
    <p id="word-export-summary">{t('toolbar.export.docxSummary')}</p>
    {#if phase !== 'complete'}<p class="hint">{t('toolbar.export.docxNewFile')}</p>{/if}
    {#if error}<p role="alert" class="problem">{error}</p>{/if}
    {#if phase === 'saving'}<p role="status">{t('security.saving')}</p>{/if}
    {#if phase === 'complete'}
      <p role="status">{t('toolbar.export.docxSaved')}</p>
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
