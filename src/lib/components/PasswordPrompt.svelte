<script lang="ts">
  import { onMount } from 'svelte'
  import { t } from '$lib/i18n/index.js'

  interface Props {
    fileName: string
    errorMessage?: string | null
    isSubmitting?: boolean
    onCancel: () => void
    onSubmit: (password: string) => void | Promise<void>
  }

  const {
    fileName,
    errorMessage = null,
    isSubmitting = false,
    onCancel,
    onSubmit,
  }: Props = $props()

  let password = $state('')
  let inputEl: HTMLInputElement | null = null

  const canSubmit = $derived(password.length > 0 && !isSubmitting)

  onMount(() => {
    inputEl?.focus()
  })

  async function submitPassword(): Promise<void> {
    if (!canSubmit) return
    await onSubmit(password)
  }

  function handleSubmit(event: SubmitEvent): void {
    event.preventDefault()
    void submitPassword()
  }

  function handleKeyDown(event: KeyboardEvent): void {
    if (event.key === 'Escape' && !isSubmitting) {
      event.preventDefault()
      onCancel()
    }
  }
</script>

<!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
<div
  class="modal-backdrop password-backdrop"
  role="dialog"
  aria-modal="true"
  aria-labelledby="password-prompt-title"
  aria-describedby="password-prompt-message password-prompt-file"
  tabindex="-1"
  onclick={event => {
    if (event.target === event.currentTarget && !isSubmitting) onCancel()
  }}
  onkeydown={handleKeyDown}
>
  <form class="modal password-modal" onsubmit={handleSubmit}>
    <div class="modal-header">
      <h2 id="password-prompt-title" class="modal-title">{t('security.enterPassword')}</h2>
      <button
        type="button"
        class="icon-btn"
        onclick={onCancel}
        disabled={isSubmitting}
        aria-label={t('actions.close')}
      >
        <svg width="14" height="14" viewBox="0 0 14 14" fill="none" aria-hidden="true">
          <path
            d="M2 2l10 10M12 2L2 12"
            stroke="currentColor"
            stroke-width="1.5"
            stroke-linecap="round"
          />
        </svg>
      </button>
    </div>

    <div class="modal-body password-body">
      <p id="password-prompt-message" class="password-message">
        {t('errors.passwordRequired')}
      </p>
      <p id="password-prompt-file" class="password-file" title={fileName}>{fileName}</p>

      <label for="password-prompt-input" class="password-label">
        {t('security.enterPassword')}
      </label>
      <input
        id="password-prompt-input"
        bind:this={inputEl}
        bind:value={password}
        class="input selectable"
        type="password"
        autocomplete="current-password"
        disabled={isSubmitting}
        aria-invalid={errorMessage ? 'true' : undefined}
        aria-describedby={errorMessage ? 'password-prompt-error' : undefined}
      />

      {#if errorMessage}
        <p id="password-prompt-error" class="password-error" role="alert">
          {errorMessage}
        </p>
      {/if}
    </div>

    <div class="modal-footer">
      <button type="button" class="toolbar-btn" onclick={onCancel} disabled={isSubmitting}>
        {t('dialog.cancel')}
      </button>
      <button type="submit" class="toolbar-btn primary" disabled={!canSubmit}>
        {t('dialog.confirm')}
      </button>
    </div>
  </form>
</div>

<style>
  .password-modal {
    width: 420px;
    max-width: 92vw;
  }

  .password-body {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .password-message {
    margin: 0;
    color: var(--text-secondary);
    font-size: var(--text-sm);
    line-height: var(--leading-relaxed);
  }

  .password-file {
    min-width: 0;
    margin: 0 0 var(--space-2);
    padding: var(--space-3) var(--space-4);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    border: var(--border-width) solid var(--border-default);
    border-radius: var(--border-radius-sm);
    background-color: var(--surface-hover);
    color: var(--text-primary);
    font-size: var(--text-sm);
    font-weight: var(--weight-medium);
  }

  .password-label {
    color: var(--text-secondary);
    font-size: var(--text-xs);
    font-weight: var(--weight-medium);
  }

  .password-error {
    margin: 0;
    color: var(--text-danger);
    font-size: var(--text-xs);
  }
</style>
