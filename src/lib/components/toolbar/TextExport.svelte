<script lang="ts">
  import { onMount, tick } from 'svelte'
  import { save } from '@tauri-apps/plugin-dialog'
  import { exportText, exportTextAsFormat, exportTablesToCsv } from '$lib/api/pdf/index.js'
  import type { OpenDocument } from '$lib/domain/document/contracts.js'
  import { t } from '$lib/i18n/index.js'
  import { documentStore } from '$lib/stores/app.js'
  import { toastStore } from '$lib/stores/ui/index.js'
  import { toApiError } from '$lib/api/core/errors.js'
  import { getExportBaseName } from './actions.js'

  export type TextExportMode = 'txt' | 'rtf' | 'html' | 'xml' | 'csv'
  interface Props {
    mode: TextExportMode
    source: Pick<OpenDocument, 'docId' | 'fileName' | 'filePath' | 'pageCount'>
    opener: HTMLButtonElement | null
    onclose: () => void
    onBusyChange: (busy: boolean) => void
  }
  const { mode, source, opener, onclose, onBusyChange }: Props = $props()
  const title = $derived(
    mode === 'txt'
      ? t('toolbar.export.txt')
      : mode === 'rtf'
        ? t('toolbar.export.rtf')
        : mode === 'html'
          ? t('toolbar.export.htmlText')
          : mode === 'xml'
            ? t('toolbar.export.xml')
            : t('toolbar.export.csvTables')
  )
  let dialog: HTMLDialogElement
  let errorAlert = $state<HTMLElement | undefined>()
  let closed = false
  let phase = $state<'ready' | 'choosing' | 'saving'>('ready')
  let includeHiddenText = $state(false)
  let error = $state('')

  async function showError(message: string): Promise<void> {
    error = message
    await tick()
    if (!closed) {
      errorAlert?.focus({ preventScroll: true })
      errorAlert?.scrollIntoView?.({ block: 'nearest' })
    }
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
      phase === 'saving' ? t('toolbar.pdfa.copyUnknown') : t('toolbar.export.textSourceChanged')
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
      closed = true
      dispose()
    }
  })
  async function saveCopy(): Promise<void> {
    if (phase !== 'ready' || !current()) return
    const useHidden = includeHiddenText
    error = ''
    phase = 'choosing'
    onBusyChange(true)
    try {
      const extension = mode
      const name =
        mode === 'txt'
          ? 'Text File'
          : mode === 'rtf'
            ? 'Rich Text File'
            : mode === 'html'
              ? 'HTML File'
              : mode === 'xml'
                ? 'XML File'
                : 'CSV File'
      const base = getExportBaseName(source.fileName)
      const outputPath = await save({
        filters: [{ name, extensions: [extension] }],
        defaultPath: `${base}${mode === 'csv' ? '_tables' : ''}.${extension}`,
      })
      if (!current() || !outputPath) return
      if (outputPath === source.filePath) {
        await showError(t('toolbar.export.textExportFailed'))
        return
      }
      phase = 'saving'
      const result =
        mode === 'csv'
          ? (
              await exportTablesToCsv({
                docId: source.docId,
                pageIndices: null,
                outputPath,
                ...(useHidden ? { includeHiddenText: true } : {}),
              })
            ).outputPath
          : mode === 'txt'
            ? await exportText(source.docId, outputPath, ...(useHidden ? ([true] as const) : []))
            : await exportTextAsFormat(
                source.docId,
                mode,
                outputPath,
                ...(useHidden ? ([true] as const) : [])
              )
      if (!current()) return
      if (result !== outputPath) {
        await showError(t('toolbar.pdfa.copyUnknown'))
        return
      }
      close()
      toastStore.toastSuccess(t('export.exportSuccess'))
    } catch (failure) {
      if (current()) {
        const apiError = toApiError(failure)
        const noText =
          apiError.code === 'InvalidInput' &&
          [
            'No selectable text was found with invisible layers excluded. To include an existing layer, select Include existing invisible text layers and try again.',
            'No selectable text was found inside the visible pages.',
          ].includes(apiError.message)
        await showError(
          t(
            noText
              ? useHidden
                ? 'toolbar.export.docxNoText'
                : 'toolbar.export.docxNoTextExcluded'
              : 'toolbar.export.textExportFailed'
          )
        )
      }
    } finally {
      onBusyChange(false)
      if (!closed) {
        includeHiddenText = false
        phase = 'ready'
      }
    }
  }
</script>

<dialog
  bind:this={dialog}
  class="modal"
  aria-labelledby="text-export-title"
  aria-describedby="text-export-warning"
  oncancel={event => {
    event.preventDefault()
    if (phase === 'ready') close()
  }}
  onkeydown={event => event.stopPropagation()}
>
  <div class="modal-header"><h2 id="text-export-title" class="modal-title">{title}</h2></div>
  <div class="modal-body">
    <p id="text-export-warning">{t('toolbar.export.invisibleTextWarning')}</p>
    <label for="text-export-hidden"
      ><input
        id="text-export-hidden"
        type="checkbox"
        bind:checked={includeHiddenText}
        aria-describedby="text-export-hidden-help"
        disabled={phase !== 'ready'}
        onchange={() => (error = '')}
      />
      {t('toolbar.export.docxIncludeHidden')}
    </label>
    <p id="text-export-hidden-help" class="hint">{t('toolbar.export.invisibleTextHelp')}</p>
    {#if error}<p role="alert" class="problem" tabindex="-1" bind:this={errorAlert}>{error}</p>{/if}
    {#if phase === 'saving'}<p role="status">{t('forms.saving')}</p>{/if}
  </div>
  <div class="modal-footer">
    <button class="toolbar-btn" onclick={close} disabled={phase !== 'ready'}
      >{t('dialog.cancel')}</button
    >
    <button class="toolbar-btn primary" onclick={saveCopy} disabled={phase !== 'ready'}
      >{t('security.saveCopy')}</button
    >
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
    gap: var(--space-3);
    min-height: 0;
  }
  label {
    display: flex;
    align-items: flex-start;
    gap: var(--space-2);
  }
  .hint {
    color: var(--text-secondary);
  }
  .problem {
    color: var(--text-danger);
  }
  .modal-footer {
    flex-wrap: wrap;
  }
</style>
