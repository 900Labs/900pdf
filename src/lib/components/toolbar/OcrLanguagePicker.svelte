<script lang="ts">
  import { settingsStore } from '$lib/stores/settings/index.js'
  import { t } from '$lib/i18n/index.js'
  interface Props {
    installed: string[]
    selected?: string[]
    disabled: boolean
    idPrefix: string
    onchange: () => void
  }
  let { installed, selected = $bindable([]), disabled, idPrefix, onchange }: Props = $props()
  const names = $derived(
    typeof Intl.DisplayNames === 'function'
      ? new Intl.DisplayNames(settingsStore.language, { type: 'language', fallback: 'none' })
      : undefined
  )

  function changeSelection(event: Event, code: string): void {
    const checked = (event.currentTarget as HTMLInputElement).checked
    selected = checked ? [...selected, code] : selected.filter(value => value !== code)
    onchange()
  }
</script>

<fieldset {disabled} aria-describedby={idPrefix + 'order-help'}>
  <legend>{t('toolbar.ocr.installedLanguages')}</legend>
  <p id={idPrefix + 'order-help'}>{t('toolbar.ocr.primaryFirst')}</p>
  <div class="languages">
    {#each installed as code (code)}
      {@const name = /^[a-z]{3}$/.test(code) ? names?.of(code) : undefined}
      <label>
        <input
          type="checkbox"
          value={code}
          disabled={selected.some(
            value => value !== code && value.toLowerCase() === code.toLowerCase()
          )}
          aria-label={code}
          aria-describedby={name ? idPrefix + code : undefined}
          checked={selected.includes(code)}
          onchange={event => changeSelection(event, code)}
        />
        <bdi>{code}</bdi>
        {#if name}<span id={idPrefix + code}>{name}</span>{/if}
      </label>
    {/each}
  </div>
</fieldset>

<style>
  fieldset {
    border: none;
    min-width: 0;
    padding: 0;
  }
  legend {
    font-weight: var(--weight-semibold);
  }
  .languages {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(150px, 100%), 1fr));
    max-height: 24vh;
    overflow-y: auto;
    margin-top: var(--space-2);
    border: var(--border-width) solid var(--border-default);
    border-radius: var(--border-radius-sm);
  }
  .languages label {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2);
    cursor: pointer;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .languages label:has(:checked) {
    background: var(--surface-active);
  }
  span,
  p {
    color: var(--text-secondary);
  }
</style>
