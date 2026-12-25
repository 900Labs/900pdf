<script lang="ts">
  import { onMount } from 'svelte'
  import { save } from '@tauri-apps/plugin-dialog'
  import { checkPdfa, exportPdfa, type PdfaResult } from '$lib/api/pdf/index.js'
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
  let phase = $state<'ready' | 'checking' | 'choosing' | 'saving' | 'complete'>('ready')
  let sourceResult = $state.raw<PdfaResult | null>(null)
  let copyResult = $state.raw<PdfaResult | null>(null)
  let copyUnknown = $state(false)
  let acknowledged = $state(false)
  let error = $state('')

  function statusText(status: PdfaResult['status']): string {
    switch (status) {
      case 'compliant':
        return t('toolbar.pdfa.compliant')
      case 'nonCompliant':
        return t('toolbar.pdfa.nonCompliant')
      case 'unavailable':
        return t('toolbar.pdfa.unavailable')
      case 'unsupported':
        return t('toolbar.pdfa.unsupported')
      default:
        return t('toolbar.pdfa.failed')
    }
  }

  function ruleCategory(id: string): string {
    if (id.startsWith('6.1.')) return t('toolbar.pdfa.ruleStructure')
    if (id.startsWith('6.2.')) return t('toolbar.pdfa.ruleGraphics')
    if (id.startsWith('6.6.')) return t('toolbar.pdfa.ruleMetadata')
    return ''
  }

  function validResult(result: PdfaResult, expectedOutput: string | null): boolean {
    if (
      !Number.isSafeInteger(result.pageCount) ||
      result.pageCount < 0 ||
      !Array.isArray(result.findings) ||
      result.findings.length > 12 ||
      result.findings.some(
        id => typeof id !== 'string' || id.length > 32 || !/^\d+(?:\.\d+)+-[1-9]\d*$/.test(id)
      ) ||
      (result.status !== 'nonCompliant' && result.findings.length !== 0)
    )
      return false
    if (
      !['compliant', 'nonCompliant', 'unavailable', 'failed', 'unsupported'].includes(result.status)
    )
      return false
    if (result.status === 'compliant' || result.status === 'nonCompliant') {
      if (result.pageCount !== source.pageCount || result.pageCount < 1 || result.pageCount > 256)
        return false
    }
    return result.outputPath === (result.status === 'compliant' ? expectedOutput : null)
  }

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
    toastStore.toastError(t('toolbar.pdfa.sourceChanged'))
    return false
  }

  onMount(() => {
    dialog.showModal()
    const dispose = documentStore.subscribeActiveDocument(next => {
      if (!closed && next !== source.docId) {
        close()
        toastStore.toastError(t('toolbar.pdfa.sourceChanged'))
      }
    })
    if (current()) void checkSource()
    return () => {
      closed = true
      dispose()
    }
  })

  function failure(): PdfaResult {
    return { status: 'failed', findings: [], outputPath: null, pageCount: 0 }
  }

  async function checkSource(): Promise<void> {
    if (phase !== 'ready' || !current()) return
    phase = 'checking'
    onBusyChange(true)
    sourceResult = null
    copyResult = null
    copyUnknown = false
    error = ''
    acknowledged = false
    try {
      const result = await checkPdfa({ docId: source.docId })
      if (!current()) return
      sourceResult = validResult(result, null) ? result : failure()
    } catch {
      if (current()) sourceResult = failure()
    } finally {
      onBusyChange(false)
      if (!closed) phase = 'ready'
    }
  }

  async function createCopy(): Promise<void> {
    if (phase !== 'ready' || sourceResult?.status !== 'nonCompliant' || !acknowledged || !current())
      return
    phase = 'choosing'
    onBusyChange(true)
    copyResult = null
    copyUnknown = false
    error = ''
    try {
      const outputPath = await save({
        title: t('toolbar.pdfa.create'),
        filters: [{ name: t('dialog.pdfDocuments'), extensions: ['pdf'] }],
        defaultPath: source.fileName.replace(/\.pdf$/i, '') + '_pdfa.pdf',
      })
      if (!current() || !outputPath) return
      if (!/\.pdf$/i.test(outputPath) || outputPath === source.filePath) {
        error = t('toolbar.pdfa.newFile')
        return
      }
      phase = 'saving'
      const result = await exportPdfa({ docId: source.docId, outputPath })
      if (!current()) return
      if (!validResult(result, outputPath)) {
        copyUnknown = true
        return
      }
      copyResult = result
      if (copyResult.status === 'compliant') phase = 'complete'
    } catch {
      if (current()) copyUnknown = true
    } finally {
      onBusyChange(false)
      if (!closed && phase !== 'complete') phase = 'ready'
    }
  }
</script>

{#snippet findings(ids: string[])}
  {#if ids.length}
    <p class="findings-title">{t('toolbar.pdfa.findings')}</p>
    <ul>
      {#each ids as id}
        <li>
          <bdi>{id}</bdi>
          {#if ruleCategory(id)}<span>{ruleCategory(id)}</span>{/if}
        </li>
      {/each}
    </ul>
    <p class="hint">{t('toolbar.pdfa.findingHelp')}</p>
  {/if}
{/snippet}

<dialog
  bind:this={dialog}
  class="modal"
  aria-labelledby="pdfa-title"
  aria-describedby="pdfa-summary"
  oncancel={event => {
    event.preventDefault()
    if (phase === 'ready' || phase === 'checking' || phase === 'complete') close()
  }}
  onkeydown={event => event.stopPropagation()}
>
  <div class="modal-header">
    <h2 id="pdfa-title" class="modal-title">{t('toolbar.pdfa.title')}</h2>
  </div>
  <div class="modal-body">
    <p id="pdfa-summary">{t('toolbar.pdfa.summary')}</p>
    {#if phase === 'checking'}<p role="status">{t('toolbar.pdfa.checking')}</p>{/if}
    {#if sourceResult && phase !== 'complete'}
      <section aria-label={t('toolbar.pdfa.title')}>
        <strong>{t('toolbar.pdfa.sourceLabel')}</strong>
        <p role="status">{statusText(sourceResult.status)}</p>
        {@render findings(sourceResult.findings)}
      </section>
      {#if sourceResult.status === 'nonCompliant'}
        <div class="warning">
          <p>{t('toolbar.pdfa.warning')}</p>
          <label
            ><input type="checkbox" bind:checked={acknowledged} disabled={phase !== 'ready'} />
            {t('toolbar.pdfa.acknowledge')}</label
          >
        </div>
        <p class="hint">{t('toolbar.pdfa.newFile')}</p>
      {/if}
    {/if}
    {#if error}<p role="alert" class="problem">{error}</p>{/if}
    {#if phase === 'saving'}<p role="status">{t('security.saving')}</p>{/if}
    {#if copyUnknown}<p role="alert" class="problem">{t('toolbar.pdfa.copyUnknown')}</p>{/if}
    {#if copyResult}
      {#if copyResult.status === 'compliant'}
        <p role="status" class="success">{t('toolbar.pdfa.saved')}</p>
      {:else}
        <div role="alert" class="problem">
          <strong>{t('toolbar.pdfa.copyLabel')}</strong>
          <p>{statusText(copyResult.status)}</p>
          <p>{t('toolbar.pdfa.noCopy')}</p>
          {@render findings(copyResult.findings)}
        </div>
      {/if}
    {/if}
  </div>
  <div class="modal-footer">
    <button
      class="toolbar-btn"
      onclick={close}
      disabled={phase === 'choosing' || phase === 'saving'}
      >{phase === 'complete' ? t('actions.close') : t('dialog.cancel')}</button
    >
    {#if phase !== 'complete'}
      <button class="toolbar-btn" onclick={checkSource} disabled={phase !== 'ready'}
        >{t('toolbar.pdfa.checkAgain')}</button
      >
      {#if sourceResult?.status === 'nonCompliant'}
        <button
          class="toolbar-btn primary"
          onclick={createCopy}
          disabled={phase !== 'ready' || !acknowledged}>{t('toolbar.pdfa.create')}</button
        >
      {/if}
    {/if}
  </div>
</dialog>

<style>
  dialog {
    margin: auto;
    padding: 0;
    width: min(540px, 92vw);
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
    min-height: 0;
  }
  .warning {
    display: grid;
    gap: var(--space-2);
    border-inline-start: 3px solid var(--text-accent);
    padding-inline-start: var(--space-3);
  }
  .warning label {
    display: flex;
    align-items: flex-start;
    gap: var(--space-2);
  }
  .hint {
    color: var(--text-secondary);
  }
  .success {
    color: var(--text-success);
    border: var(--border-width) solid var(--color-success-500);
    border-radius: var(--border-radius-md);
    padding: var(--space-3);
  }
  .problem {
    color: var(--text-danger);
  }
  .findings-title {
    margin-top: var(--space-3);
    font-weight: 600;
  }
  ul {
    display: grid;
    gap: var(--space-1);
    padding: var(--space-2) 0;
  }
  li {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
  }
  bdi {
    min-width: 13ch;
    font-family: monospace;
  }
  .modal-footer {
    flex-wrap: wrap;
  }
</style>
