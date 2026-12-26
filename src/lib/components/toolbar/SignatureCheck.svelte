<script lang="ts">
  import { onMount } from 'svelte'
  import { inspectPdfSignatures } from '$lib/api/pdf/index.js'
  import { isPdfSignatureInspectionResult } from '$lib/api/core/runtime-contracts/validation/shared/domain-validators.js'
  import type { OpenDocument } from '$lib/domain/document/contracts.js'
  import { t } from '$lib/i18n/index.js'
  import { documentStore } from '$lib/stores/app.js'
  import { toastStore } from '$lib/stores/ui/index.js'

  interface Props {
    source: Pick<OpenDocument, 'docId' | 'filePath' | 'pageCount'>
    opener: HTMLButtonElement | null
    onclose: () => void
    onBusyChange: (busy: boolean) => void
  }
  const { source, opener, onclose, onBusyChange }: Props = $props()
  type Result = Awaited<ReturnType<typeof inspectPdfSignatures>>
  let dialog: HTMLDialogElement
  let closed = false
  let checking = $state(true)
  let result = $state.raw<Result | null>(null)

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
    toastStore.toastError(t('toolbar.signatureCheck.sourceChanged'))
    return false
  }
  async function inspect(): Promise<void> {
    onBusyChange(true)
    try {
      const value = await inspectPdfSignatures({ docId: source.docId })
      if (current())
        result = isPdfSignatureInspectionResult(value)
          ? value
          : { status: 'failed', signatures: [] }
    } catch {
      if (current()) result = { status: 'failed', signatures: [] }
    } finally {
      onBusyChange(false)
      if (!closed) checking = false
    }
  }
  onMount(() => {
    dialog.showModal()
    const dispose = documentStore.subscribeActiveDocument(next => {
      if (!closed && next !== source.docId) {
        close()
        toastStore.toastError(t('toolbar.signatureCheck.sourceChanged'))
      }
    })
    if (current()) void inspect()
    return () => {
      closed = true
      dispose()
    }
  })
</script>

<dialog
  bind:this={dialog}
  class="modal"
  aria-labelledby="signature-check-title"
  aria-describedby="signature-check-summary"
  oncancel={event => {
    event.preventDefault()
    close()
  }}
  onkeydown={event => event.stopPropagation()}
>
  <div class="modal-header">
    <h2 id="signature-check-title" class="modal-title">{t('toolbar.signatureCheck.title')}</h2>
  </div>
  <div class="modal-body" aria-live="polite" aria-busy={checking}>
    <p id="signature-check-summary">{t('toolbar.signatureCheck.summary')}</p>
    {#if checking}
      <p role="status">{t('toolbar.signatureCheck.checking')}</p>
    {:else if result}
      {#if result.status === 'unsigned'}<p role="status">{t('toolbar.signatureCheck.unsigned')}</p>
      {:else if result.status === 'unsupported'}<p role="alert">
          {t('toolbar.signatureCheck.unsupported')}
        </p>
      {:else if result.status === 'unavailable'}<p role="alert">
          {t('toolbar.signatureCheck.unavailable')}
        </p>
      {:else if result.status === 'failed'}<p role="alert">{t('toolbar.signatureCheck.failed')}</p>
      {:else}
        <ol class="results">
          {#each result.signatures as signature, index}
            <li class="result">
              <h3>{t('toolbar.signatureCheck.signature', { count: index + 1 })}</h3>
              {#if signature.coverage === 'earlierRevision'}<p class="warning" role="alert">
                  {t('toolbar.signatureCheck.laterChanges')}
                </p>{/if}
              <dl>
                <dt>{t('toolbar.signatureCheck.integrity')}</dt>
                <dd class:warning={signature.integrity === 'invalid'}>
                  {signature.integrity === 'valid'
                    ? t('toolbar.signatureCheck.valid')
                    : signature.integrity === 'invalid'
                      ? t('toolbar.signatureCheck.invalid')
                      : t('toolbar.signatureCheck.integrityUnsupported')}
                </dd>
                <dt>{t('toolbar.signatureCheck.coverage')}</dt>
                <dd>
                  {signature.coverage === 'entireFile'
                    ? t('toolbar.signatureCheck.entireFile')
                    : signature.coverage === 'earlierRevision'
                      ? t('toolbar.signatureCheck.earlierRevision')
                      : t('toolbar.signatureCheck.unknown')}
                </dd>
                <dt>{t('toolbar.signatureCheck.certificate')}</dt>
                <dd>
                  {signature.certificate === 'current'
                    ? t('toolbar.signatureCheck.current')
                    : signature.certificate === 'expired'
                      ? t('toolbar.signatureCheck.expired')
                      : signature.certificate === 'notYetValid'
                        ? t('toolbar.signatureCheck.notYetValid')
                        : t('toolbar.signatureCheck.unknown')}
                </dd>
                <dt>{t('toolbar.signatureCheck.trust')}</dt>
                <dd>
                  {signature.trust === 'pinned'
                    ? t('toolbar.signatureCheck.pinned')
                    : signature.trust === 'untrusted'
                      ? t('toolbar.signatureCheck.untrusted')
                      : t('toolbar.signatureCheck.notChecked')}
                </dd>
              </dl>
            </li>
          {/each}
        </ol>
      {/if}
    {/if}
  </div>
  <div class="modal-footer">
    <button class="toolbar-btn" onclick={close}>{t('actions.close')}</button>
  </div>
</dialog>

<style>
  dialog {
    margin: auto;
    padding: 0;
    width: min(560px, 92vw);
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
  .results {
    list-style: none;
    display: grid;
    gap: var(--space-3);
    padding: 0;
  }
  .result {
    border: var(--border-width) solid var(--border-default);
    border-radius: var(--border-radius-md);
    padding: var(--space-3);
  }
  h3 {
    font-size: var(--text-sm);
    font-weight: 600;
  }
  dl {
    display: grid;
    grid-template-columns: minmax(7rem, auto) 1fr;
    gap: var(--space-1) var(--space-3);
    margin-top: var(--space-2);
  }
  dt {
    font-weight: 600;
  }
  dd {
    margin: 0;
  }
  .warning {
    color: var(--text-danger);
    font-weight: 700;
  }
  @media (max-width: 430px) {
    dl {
      grid-template-columns: 1fr;
      gap: 0;
    }
    dd {
      margin-bottom: var(--space-2);
    }
  }
</style>
