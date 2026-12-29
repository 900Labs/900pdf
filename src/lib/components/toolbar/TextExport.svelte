<script lang="ts">
  import { onMount, tick } from 'svelte'
  import { save } from '@tauri-apps/plugin-dialog'
  import {
    exportText,
    exportTextAsFormat,
    exportTablesToCsv,
    type PdfTableCsvExportResult,
  } from '$lib/api/pdf/index.js'
  import type { OpenDocument } from '$lib/domain/document/contracts.js'
  import { t } from '$lib/i18n/index.js'
  import { documentStore } from '$lib/stores/app.js'
  import { toastStore } from '$lib/stores/ui/index.js'
  import { toApiError } from '$lib/api/core/errors.js'
  import { getExportBaseName, isPendingRedactionError } from './actions.js'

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
  let resultRegion = $state<HTMLElement | undefined>()
  let closed = false
  let phase = $state<'ready' | 'choosing' | 'saving' | 'complete'>('ready')
  let includeHiddenText = $state(false)
  let error = $state('')
  let csvReport = $state<{ tableCount: number; missingCount: number; pages: number[] } | null>(null)

  function validCsvReport(value: PdfTableCsvExportResult, expectedPath: string): boolean {
    return (
      value.outputPath === expectedPath &&
      Number.isSafeInteger(value.pageCount) &&
      value.pageCount === source.pageCount &&
      value.pageCount > 0 &&
      Number.isSafeInteger(value.tableCount) &&
      value.tableCount >= 0 &&
      Number.isSafeInteger(value.rowCount) &&
      value.rowCount >= 0 &&
      Array.isArray(value.pagesWithoutTables) &&
      value.pagesWithoutTables.length <= value.pageCount &&
      value.pagesWithoutTables.every(
        (page, index, pages) =>
          Number.isSafeInteger(page) &&
          page >= 1 &&
          page <= value.pageCount &&
          (index === 0 || page > pages[index - 1])
      ) &&
      value.rowCount >= value.tableCount &&
      value.tableCount >= value.pageCount - value.pagesWithoutTables.length &&
      (value.rowCount === 0) === (value.tableCount === 0) &&
      (value.tableCount === 0
        ? value.pagesWithoutTables.length === value.pageCount
        : value.pagesWithoutTables.length < value.pageCount)
    )
  }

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
      if (mode === 'csv') {
        const result = await exportTablesToCsv({
          docId: source.docId,
          pageIndices: null,
          outputPath,
          ...(useHidden ? { includeHiddenText: true } : {}),
        })
        if (!current()) return
        if (!validCsvReport(result, outputPath)) {
          await showError(t('toolbar.pdfa.copyUnknown'))
          return
        }
        csvReport = {
          tableCount: result.tableCount,
          missingCount: result.pagesWithoutTables.length,
          pages: result.pagesWithoutTables.slice(0, 20),
        }
        phase = 'complete'
        await tick()
        if (!closed) {
          resultRegion?.focus({ preventScroll: true })
          resultRegion?.scrollIntoView?.({ block: 'nearest' })
        }
        return
      }
      const result =
        mode === 'txt'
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
        if (
          mode === 'csv' &&
          phase === 'saving' &&
          apiError.details?.kind === 'response_payload_invalid' &&
          apiError.details?.command === 'export_tables_to_csv'
        ) {
          await showError(t('toolbar.pdfa.copyUnknown'))
          return
        }
        if (isPendingRedactionError(apiError)) {
          await showError(t('toolbar.export.pendingRedactions'))
          return
        }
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
  aria-labelledby="text-export-title"
  aria-describedby="text-export-warning"
  oncancel={event => {
    event.preventDefault()
    if (phase === 'ready' || phase === 'complete') close()
  }}
  onkeydown={event => event.stopPropagation()}
>
  <div class="modal-header"><h2 id="text-export-title" class="modal-title">{title}</h2></div>
  <div class="modal-body">
    {#if phase === 'complete' && csvReport}
      <div
        id="text-export-warning"
        role="status"
        class="csv-report"
        tabindex="-1"
        bind:this={resultRegion}
      >
        <p>{t('toolbar.export.csvSaved')}</p>
        <p>{t('toolbar.export.csvTablesFound', { count: csvReport.tableCount })}</p>
        {#if csvReport.tableCount === 0}<p>{t('toolbar.export.csvNoTables')}</p>{/if}
        {#if csvReport.missingCount === 0}
          <p>{t('toolbar.export.csvAllPages')}</p>
        {:else}
          <p>
            {t('toolbar.export.csvPagesMissing', { count: csvReport.missingCount })}
            <bdi dir="ltr">{csvReport.pages.join(', ')}</bdi>
            {#if csvReport.missingCount > csvReport.pages.length}{t('toolbar.export.csvPagesMore', {
                count: csvReport.missingCount - csvReport.pages.length,
              })}{/if}
          </p>
        {/if}
      </div>
    {:else}
      {#if mode === 'csv'}<p>{t('toolbar.export.csvSummary')}</p>{/if}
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
    {/if}
    {#if error}<p role="alert" class="problem" tabindex="-1" bind:this={errorAlert}>{error}</p>{/if}
    {#if phase === 'saving'}<p role="status">{t('forms.saving')}</p>{/if}
  </div>
  <div class="modal-footer">
    <button class="toolbar-btn" onclick={close} disabled={phase !== 'ready' && phase !== 'complete'}
      >{phase === 'complete' ? t('actions.close') : t('dialog.cancel')}</button
    >
    {#if phase !== 'complete'}
      <button class="toolbar-btn primary" onclick={saveCopy} disabled={phase !== 'ready'}
        >{t('security.saveCopy')}</button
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
    gap: var(--space-3);
    min-height: 0;
  }
  .csv-report {
    display: grid;
    gap: var(--space-2);
    overflow-wrap: anywhere;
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
