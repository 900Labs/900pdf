<script lang="ts">
  import { onMount } from 'svelte'
  import { t } from '$lib/i18n/index.js'

  interface Props {
    fileName: string
    protectedSource: boolean
    error: string | null
    saving: boolean
    onCancel: () => void
    onDiscard: () => void
    onSave: () => void
  }

  const { fileName, protectedSource, error, saving, onCancel, onDiscard, onSave }: Props = $props()
  let dialog: HTMLElement
  let cancelButton: HTMLButtonElement

  onMount(() => {
    cancelButton.focus()
  })

  $effect(() => {
    if (saving) dialog.focus()
  })

  function handleKeyDown(event: KeyboardEvent): void {
    if (event.key === 'Escape') {
      event.preventDefault()
      if (!saving) onCancel()
    } else if (event.key === 'Tab') {
      event.preventDefault()
      const buttons = Array.from(
        dialog.querySelectorAll<HTMLButtonElement>('button:not(:disabled)')
      )
      const activeIndex = buttons.indexOf(document.activeElement as HTMLButtonElement)
      const offset = event.shiftKey ? -1 : 1
      const next = activeIndex + offset
      const wrap = event.shiftKey ? buttons.length - 1 : 0
      const button = buttons[next] ?? buttons[wrap]
      ;(button ?? dialog).focus()
    }
  }
</script>

<div class="modal-backdrop">
  <div
    bind:this={dialog}
    class="modal"
    role="dialog"
    aria-modal="true"
    aria-labelledby="form-close-title"
    aria-describedby={protectedSource
      ? 'form-close-description form-close-signed-warning'
      : 'form-close-description'}
    tabindex="-1"
    onkeydown={handleKeyDown}
  >
    <div class="modal-header">
      <h2 id="form-close-title" class="modal-title">{t('dialog.unsavedChanges')}</h2>
    </div>
    <div class="modal-body">
      <p id="form-close-description">{t('forms.closeUnsaved', { fileName })}</p>
      {#if protectedSource}<p id="form-close-signed-warning" class="signed-warning">
          {t('signedCopy.warning')}
        </p>{/if}
      {#if error}
        <p class="error" role="alert">{error}</p>
      {/if}
    </div>
    <div class="modal-footer">
      <button
        bind:this={cancelButton}
        type="button"
        class="toolbar-btn"
        onclick={onCancel}
        disabled={saving}
      >
        {t('dialog.cancel')}
      </button>
      <button type="button" class="toolbar-btn" onclick={onDiscard} disabled={saving}>
        {t('dialog.discard')}
      </button>
      <button type="button" class="toolbar-btn primary" onclick={onSave} disabled={saving}>
        {saving ? t('forms.saving') : t('forms.saveFilledCopy')}
      </button>
    </div>
  </div>
</div>

<style>
  .modal {
    width: 460px;
    max-width: 92vw;
  }

  .modal-body p {
    overflow-wrap: anywhere;
    margin: 0;
  }

  .modal-body .error {
    margin-block-start: var(--space-3);
    color: var(--text-danger);
  }
  .modal-body .signed-warning {
    margin-block-start: var(--space-3);
    border-inline-start: 3px solid var(--text-accent);
    padding-inline-start: var(--space-3);
  }
  .modal-footer {
    flex-wrap: wrap;
  }
</style>
