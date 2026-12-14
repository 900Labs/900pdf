<script module lang="ts">
  export type PasswordMode = 'protect' | 'change' | 'remove'
</script>

<script lang="ts">
  import { onMount } from 'svelte'
  import { save } from '@tauri-apps/plugin-dialog'
  import { toApiError } from '$lib/api/core/errors.js'
  import { passwordProtectPdf, changePdfPassword, removePdfPassword } from '$lib/api/pdf/index.js'
  import type { OpenDocument } from '$lib/domain/document/contracts.js'
  import { t } from '$lib/i18n/index.js'
  import { documentStore } from '$lib/stores/app.js'
  import { toastStore } from '$lib/stores/ui/index.js'

  interface Props {
    mode: PasswordMode
    source: Pick<OpenDocument, 'docId' | 'fileName' | 'filePath' | 'pageCount'>
    opener: HTMLButtonElement | null
    onclose: () => void
  }

  const { mode, source, opener, onclose }: Props = $props()
  const title = $derived(
    mode === 'protect'
      ? t('security.passwordProtect')
      : mode === 'change'
        ? t('security.changePassword')
        : t('security.removePassword')
  )

  let dialog: HTMLDialogElement
  let current = $state<HTMLInputElement>()
  let open = $state<HTMLInputElement>()
  let owner = $state<HTMLInputElement>()
  let allowPrinting = $state(false)
  let allowCopying = $state(false)
  let allowModification = $state(false)
  let phase = $state<'ready' | 'choosing' | 'saving'>('ready')
  let valid = $state(false)
  let error = $state('')
  let closed = false

  // Keep credentials in the masked controls only until the request is dispatched.
  function clearPasswords(): void {
    for (const field of [current, open, owner]) {
      if (field) field.value = ''
    }
    valid = false
  }

  function validate(): boolean {
    valid = false
    error = ''
    if (mode !== 'protect' && !current) return false
    if (mode !== 'remove' && (!open || !owner)) return false
    for (const field of [current, open, owner]) {
      if (!field) continue
      const value = field.value
      if (!value) return false
      if (
        !value.trim() ||
        /\p{Cc}/u.test(value) ||
        value !== value.normalize('NFKC') ||
        new TextEncoder().encode(value).length > 127
      ) {
        error = t('security.invalidPassword')
        return false
      }
    }
    if (mode !== 'remove' && open!.value === owner!.value) {
      error = t('security.samePassword')
      return false
    }
    valid = true
    return true
  }

  function close(): void {
    if (closed) return
    const trigger = opener
    closed = true
    clearPasswords()
    dialog.close()
    onclose()
    trigger?.focus({ preventScroll: true })
  }

  function sourceIsCurrent(
    next: string | null = documentStore.activeDocument?.docId ?? null
  ): boolean {
    if (closed) return false
    const active = documentStore.activeDocument
    if (
      next === source.docId &&
      active?.docId === source.docId &&
      active.filePath === source.filePath &&
      documentStore.pageCount === source.pageCount &&
      !!active.isEncrypted === (mode !== 'protect')
    )
      return true
    close()
    toastStore.toastError(t('security.sourceChanged'))
    return false
  }

  onMount(() => {
    dialog.showModal()
    const dispose = documentStore.subscribeActiveDocument(next => {
      if (phase !== 'saving') sourceIsCurrent(next)
    })
    return () => {
      clearPasswords()
      closed = true
      dispose()
    }
  })

  function writeCopy(outputPath: string) {
    const docId = source.docId
    if (mode === 'remove') {
      return removePdfPassword({ docId, ownerPassword: current!.value, outputPath })
    }
    const options = {
      userPassword: open!.value,
      ownerPassword: owner!.value,
      allowPrinting,
      allowCopying,
      allowModification,
    }
    return mode === 'change'
      ? changePdfPassword({ docId, currentOwnerPassword: current!.value, options, outputPath })
      : passwordProtectPdf({ docId, options, outputPath })
  }

  async function saveCopy(event: SubmitEvent): Promise<void> {
    event.preventDefault()
    if (phase !== 'ready' || !sourceIsCurrent() || !validate()) return
    phase = 'choosing'
    const removing = mode === 'remove'
    try {
      const outputPath = await save({
        title,
        filters: [{ name: t('dialog.pdfDocuments'), extensions: ['pdf'] }],
        defaultPath:
          source.fileName.replace(/\.pdf$/i, '') +
          (removing ? '_unprotected.pdf' : '_protected.pdf'),
      })
      if (!outputPath || !sourceIsCurrent() || !validate()) return
      if (outputPath === source.filePath) {
        error = t('security.chooseCopy')
        return
      }
      phase = 'saving'
      const request = writeCopy(outputPath)
      clearPasswords()
      const result = await request
      if (!result.supported || !result.outputPath) {
        error = t('security.saveFailed')
        return
      }
      close()
      toastStore.toastSuccess(
        removing ? t('security.unprotectedSaved') : t('security.protectedSaved')
      )
    } catch (cause) {
      if (closed) return
      clearPasswords()
      // Raw native errors can contain details that do not belong in the dialog or console.
      const code = toApiError(cause).code
      error =
        code === 'Unauthorized' && mode !== 'protect'
          ? t('security.ownerRejected')
          : code === 'InvalidInput'
            ? t('security.invalidCopy')
            : t('security.saveFailed')
    } finally {
      phase = 'ready'
    }
  }
</script>

<dialog
  bind:this={dialog}
  class="modal"
  aria-labelledby="password-copy-title"
  aria-describedby="password-copy-help"
  oncancel={event => {
    event.preventDefault()
    if (phase !== 'saving') close()
  }}
  onkeydown={event => event.stopPropagation()}
>
  <form autocomplete="off" oninput={validate} onsubmit={saveCopy}>
    <div class="modal-header">
      <h2 class="modal-title" id="password-copy-title">{title}</h2>
    </div>
    <div class="modal-body">
      <p id="password-copy-help">
        {mode === 'remove' ? t('security.removeHelp') : t('security.protectHelp')}
      </p>
      <p class="hint">{t('security.savedContent')}</p>
      {#if mode !== 'protect'}
        <label for="copy-current">{t('security.currentOwner')}</label>
        <input
          bind:this={current}
          id="copy-current"
          type="password"
          class="form-input"
          required
          autocomplete="off"
          spellcheck="false"
          disabled={phase !== 'ready'}
        />
      {/if}
      {#if mode !== 'remove'}
        <label for="copy-open">{t('security.newOpen')}</label>
        <input
          bind:this={open}
          id="copy-open"
          type="password"
          class="form-input"
          required
          autocomplete="new-password"
          spellcheck="false"
          disabled={phase !== 'ready'}
        />
        <label for="copy-owner">{t('security.newOwner')}</label>
        <input
          bind:this={owner}
          id="copy-owner"
          type="password"
          class="form-input"
          required
          autocomplete="new-password"
          spellcheck="false"
          disabled={phase !== 'ready'}
        />
        <fieldset disabled={phase !== 'ready'}>
          <legend>{t('security.permissions')}</legend>
          <label
            ><input type="checkbox" bind:checked={allowPrinting} />{t(
              'security.allowPrinting'
            )}</label
          >
          <label
            ><input type="checkbox" bind:checked={allowCopying} />{t(
              'security.allowCopying'
            )}</label
          >
          <label
            ><input type="checkbox" bind:checked={allowModification} />{t(
              'security.allowModification'
            )}</label
          >
        </fieldset>
        <p class="hint">{t('security.viewerLimits')}</p>
      {/if}
      {#if error}
        <p role="alert">{error}</p>
      {/if}
      {#if phase === 'saving'}
        <p role="status">{t('security.saving')}</p>
      {/if}
    </div>
    <div class="modal-footer">
      <button class="toolbar-btn" type="button" onclick={close} disabled={phase === 'saving'}>
        {t('dialog.cancel')}
      </button>
      <button class="toolbar-btn primary" type="submit" disabled={!valid || phase !== 'ready'}>
        {t('security.saveCopy')}
      </button>
    </div>
  </form>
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

  form {
    display: flex;
    flex-direction: column;
    min-height: 0;
  }

  .modal-body {
    display: grid;
    gap: var(--space-2);
  }

  label[for],
  legend {
    margin-top: var(--space-2);
    font-weight: var(--weight-semibold);
  }

  fieldset {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-3);
    margin-top: var(--space-2);
    border: 0;
    min-width: 0;
  }

  fieldset label {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    cursor: pointer;
  }

  .hint {
    color: var(--text-secondary);
  }

  [role='alert'] {
    color: var(--text-danger);
  }
</style>
