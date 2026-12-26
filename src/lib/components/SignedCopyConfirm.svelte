<script lang="ts">
  import { onMount } from 'svelte'
  import { t } from '$lib/i18n/index.js'

  interface Props {
    onConfirm: () => void
    onCancel: () => void
  }
  const { onConfirm, onCancel }: Props = $props()
  let dialog: HTMLDialogElement
  let cancelButton: HTMLButtonElement
  onMount(() => {
    const opener = document.activeElement instanceof HTMLElement ? document.activeElement : null
    dialog.showModal()
    cancelButton.focus()
    return () => {
      if (opener?.isConnected) opener.focus({ preventScroll: true })
    }
  })
</script>

<dialog
  bind:this={dialog}
  class="modal"
  aria-labelledby="signed-copy-title"
  aria-describedby="signed-copy-description"
  oncancel={event => {
    event.preventDefault()
    onCancel()
  }}
  onkeydown={event => event.stopPropagation()}
>
  <div class="modal-header">
    <h2 id="signed-copy-title" class="modal-title">{t('signedCopy.title')}</h2>
  </div>
  <div class="modal-body"><p id="signed-copy-description">{t('signedCopy.confirm')}</p></div>
  <div class="modal-footer">
    <button class="toolbar-btn" bind:this={cancelButton} onclick={onCancel}
      >{t('dialog.cancel')}</button
    >
    <button class="toolbar-btn primary" onclick={onConfirm}>{t('signedCopy.continue')}</button>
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
  .modal-footer {
    flex-wrap: wrap;
  }
</style>
