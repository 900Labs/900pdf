<script lang="ts">
  import { onMount, tick } from 'svelte'
  import { save } from '@tauri-apps/plugin-dialog'
  import {
    checkPdfa,
    exportPdfa,
    inspectOcrAvailability,
    type PdfaResult,
  } from '$lib/api/pdf/index.js'
  import OcrLanguagePicker from './OcrLanguagePicker.svelte'
  import { installedOcrLanguages, validOcrSelection } from './ocr-languages.js'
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
  let resultAlert = $state<HTMLElement | undefined>()
  let consentLabel = $state<HTMLElement | undefined>()
  let closed = false
  let phase = $state<'ready' | 'checking' | 'choosing' | 'saving' | 'complete'>('ready')
  let sourceResult = $state.raw<PdfaResult | null>(null)
  let copyResult = $state.raw<PdfaResult | null>(null)
  let copyUnknown = $state(false)
  let acknowledged = $state(false)
  type CopyMode = 'image' | 'searchable' | 'preserve'
  let mode = $state<CopyMode | null>('image')
  let allowImageAlternative = $state(false)
  let error = $state('')
  let installed = $state<string[]>([])
  let selected = $state<string[]>([])
  let languageStatus = $state<'idle' | 'loading' | 'ready' | 'unavailable'>('idle')
  let languageChanged = $state(false)
  let languageEpoch = 0
  let languageSection = $state<HTMLElement | undefined>()
  const language = $derived(selected.join('+'))
  const invalidLanguage = $derived(!validOcrSelection(selected, installed))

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
      case 'noText':
        return t('toolbar.pdfa.noText')
      case 'ocrUnavailable':
        return t('toolbar.pdfa.ocrUnavailable')
      case 'preserveUnavailable':
        return t('toolbar.pdfa.preserveUnavailable')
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

  function validResult(
    result: PdfaResult,
    expectedOutput: string | null,
    exportMode: CopyMode | null = null
  ): boolean {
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
      ![
        'compliant',
        'nonCompliant',
        'unavailable',
        'failed',
        'unsupported',
        ...(exportMode === 'searchable' ? ['noText', 'ocrUnavailable'] : []),
        ...(exportMode === 'preserve' ? ['preserveUnavailable'] : []),
      ].includes(result.status)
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

  function sourceChanged(): void {
    const message =
      phase === 'saving' ? t('toolbar.pdfa.copyUnknown') : t('toolbar.pdfa.sourceChanged')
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
      if (!closed && next !== source.docId) {
        sourceChanged()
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
    allowImageAlternative = false
    copyResult = null
    copyUnknown = false
    error = ''
    acknowledged = false
    languageEpoch += 1
    try {
      const result = await checkPdfa({ docId: source.docId })
      if (!current()) return
      sourceResult = validResult(result, null) ? result : failure()
      if (sourceResult.status === 'compliant' && mode === 'image') mode = null
      if (sourceResult.status === 'nonCompliant' && mode === null) mode = 'image'
      if (
        mode === 'searchable' &&
        (sourceResult.status === 'compliant' || sourceResult.status === 'nonCompliant')
      )
        void inspectLanguages()
    } catch {
      if (current()) sourceResult = failure()
    } finally {
      onBusyChange(false)
      if (!closed) phase = 'ready'
    }
  }

  async function revealCopyFailure(): Promise<void> {
    await tick()
    if (!current()) return
    resultAlert?.focus({ preventScroll: true })
    resultAlert?.scrollIntoView?.({ block: 'nearest' })
  }

  async function changeMode(): Promise<void> {
    acknowledged = false
    copyResult = null
    copyUnknown = false
    error = ''
    languageEpoch += 1
    await tick()
    if (closed) return
    if (mode === 'searchable') {
      void inspectLanguages(true)
      languageSection?.scrollIntoView?.({ block: 'nearest' })
    } else consentLabel?.scrollIntoView?.({ block: 'nearest' })
  }

  function changeLanguages(): void {
    acknowledged = false
    copyResult = null
    copyUnknown = false
    error = ''
    languageChanged = false
  }

  async function inspectLanguages(reveal = false): Promise<void> {
    const epoch = ++languageEpoch
    acknowledged = false
    languageStatus = 'loading'
    try {
      const availability = await inspectOcrAvailability()
      if (!current() || epoch !== languageEpoch || mode !== 'searchable') return
      if (!availability.supported) {
        installed = []
        languageStatus = 'unavailable'
        return
      }
      const next = installedOcrLanguages(availability.languages)
      if (selected.some(code => !next.includes(code))) {
        selected = []
        languageChanged = true
      }
      installed = next
      languageStatus = 'ready'
      if (reveal) {
        await tick()
        if (!closed && epoch === languageEpoch && mode === 'searchable')
          languageSection?.scrollIntoView?.({ block: 'start' })
      }
    } catch {
      if (epoch === languageEpoch && mode === 'searchable' && current()) {
        installed = []
        languageStatus = 'unavailable'
      }
    }
  }

  async function createCopy(): Promise<void> {
    if (
      phase !== 'ready' ||
      !acknowledged ||
      (mode === 'searchable' && (languageStatus !== 'ready' || invalidLanguage)) ||
      !(
        sourceResult?.status === 'nonCompliant' ||
        (sourceResult?.status === 'compliant' &&
          mode !== null &&
          (mode !== 'image' || allowImageAlternative))
      ) ||
      !current()
    )
      return
    const selectedMode = mode
    if (!selectedMode) return
    const selectedLanguage = language
    phase = 'choosing'
    onBusyChange(true)
    copyResult = null
    copyUnknown = false
    error = ''
    try {
      const outputPath = await save({
        title:
          selectedMode === 'searchable'
            ? t('toolbar.pdfa.createSearchable')
            : selectedMode === 'preserve'
              ? t('toolbar.pdfa.createPreserve')
              : t('toolbar.pdfa.create'),
        filters: [{ name: t('dialog.pdfDocuments'), extensions: ['pdf'] }],
        defaultPath: source.fileName.replace(/\.pdf$/i, '') + '_pdfa.pdf',
      })
      if (!current() || !outputPath) return
      if (!/\.pdf$/i.test(outputPath) || outputPath === source.filePath) {
        error = t('toolbar.pdfa.newFile')
        await revealCopyFailure()
        return
      }
      phase = 'saving'
      const result = await exportPdfa({
        docId: source.docId,
        outputPath,
        ...(selectedMode === 'searchable'
          ? { searchable: true as const, language: selectedLanguage }
          : selectedMode === 'preserve'
            ? { preserveText: true as const }
            : {}),
      })
      if (!current()) return
      if (!validResult(result, outputPath, selectedMode)) {
        copyUnknown = true
        await revealCopyFailure()
        return
      }
      copyResult = result
      if (result.status === 'ocrUnavailable') {
        acknowledged = false
        void inspectLanguages()
      }
      if (result.status === 'preserveUnavailable') {
        allowImageAlternative = true
        acknowledged = false
      }
      if (copyResult.status === 'compliant') phase = 'complete'
      else await revealCopyFailure()
    } catch {
      if (current()) {
        copyUnknown = true
        await revealCopyFailure()
      }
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
      {#if sourceResult.status === 'nonCompliant' || sourceResult.status === 'compliant'}
        <fieldset class="ocr-option">
          <legend>{t('toolbar.pdfa.copyType')}</legend>
          {#if sourceResult.status === 'nonCompliant' || allowImageAlternative}
            <label for="pdfa-image">
              <input
                id="pdfa-image"
                type="radio"
                name="pdfa-mode"
                value="image"
                bind:group={mode}
                disabled={phase !== 'ready'}
                onchange={changeMode}
              />
              {t('toolbar.pdfa.imageMode')}
            </label>
          {/if}
          <label for="pdfa-searchable">
            <input
              id="pdfa-searchable"
              type="radio"
              name="pdfa-mode"
              value="searchable"
              bind:group={mode}
              aria-describedby="pdfa-searchable-help"
              disabled={phase !== 'ready'}
              onchange={changeMode}
            />
            {t('toolbar.pdfa.searchable')}
          </label>
          <p id="pdfa-searchable-help" class="hint">{t('toolbar.pdfa.searchableHelp')}</p>
          {#if mode === 'searchable'}
            <div
              class="language-section"
              bind:this={languageSection}
              aria-busy={languageStatus === 'loading'}
            >
              {#if languageStatus === 'loading'}
                <p role="status">{t('toolbar.ocr.checkingLanguages')}</p>
              {:else if languageStatus === 'unavailable'}
                <p role="alert">{t('toolbar.pdfa.ocrUnavailable')}</p>
              {:else if languageStatus === 'ready'}
                {#if languageChanged}<p role="alert">{t('toolbar.pdfa.languagesChanged')}</p>{/if}
                {#if installed.length}
                  <OcrLanguagePicker
                    {installed}
                    bind:selected
                    disabled={phase !== 'ready'}
                    idPrefix="pdfa-ocr-"
                    onchange={changeLanguages}
                  />
                  {#if selected.length}
                    <p role="status">
                      {t('toolbar.pdfa.selectedLanguages')}:
                      <bdi dir="ltr">{selected.join(' + ')}</bdi>
                    </p>
                  {/if}
                  {#if invalidLanguage}<p role="alert">{t('toolbar.ocr.selectLanguages')}</p>{/if}
                {:else}
                  <p role="alert">{t('toolbar.ocr.noLanguages')}</p>
                {/if}
              {/if}
              <button
                type="button"
                class="toolbar-btn"
                onclick={() => void inspectLanguages()}
                disabled={phase !== 'ready' || languageStatus === 'loading'}
                >{t('toolbar.pdfa.refreshLanguages')}</button
              >
            </div>
          {/if}
          <label for="pdfa-preserve">
            <input
              id="pdfa-preserve"
              type="radio"
              name="pdfa-mode"
              value="preserve"
              bind:group={mode}
              aria-describedby="pdfa-preserve-help"
              disabled={phase !== 'ready'}
              onchange={changeMode}
            />
            {t('toolbar.pdfa.preserve')}
          </label>
          {#if mode === 'preserve'}
            <p id="pdfa-preserve-help" class="hint">{t('toolbar.pdfa.preserveHelp')}</p>
          {:else}
            <span id="pdfa-preserve-help" class="hint">{t('toolbar.pdfa.preserveBrief')}</span>
          {/if}
          {#if mode !== null && (sourceResult.status === 'nonCompliant' || mode !== 'image' || allowImageAlternative)}
            <div class="warning">
              {#if mode !== 'preserve'}
                <p>
                  {mode === 'searchable'
                    ? t('toolbar.pdfa.warningSearchable')
                    : t('toolbar.pdfa.warning')}
                </p>
              {/if}
              <label for="pdfa-acknowledge" bind:this={consentLabel}>
                <input
                  id="pdfa-acknowledge"
                  type="checkbox"
                  bind:checked={acknowledged}
                  onfocus={() => consentLabel?.scrollIntoView?.({ block: 'nearest' })}
                  disabled={phase !== 'ready' ||
                    (mode === 'searchable' && (languageStatus !== 'ready' || invalidLanguage))}
                />
                {mode === 'searchable'
                  ? t('toolbar.pdfa.acknowledgeSearchable')
                  : mode === 'preserve'
                    ? t('toolbar.pdfa.acknowledgePreserve')
                    : t('toolbar.pdfa.acknowledge')}
              </label>
            </div>
            <p class="hint">{t('toolbar.pdfa.newFile')}</p>
          {/if}
        </fieldset>
      {/if}
    {/if}
    {#if error}<p role="alert" class="problem" tabindex="-1" bind:this={resultAlert}>
        {error}
      </p>{/if}
    {#if phase === 'saving'}<p role="status">{t('security.saving')}</p>{/if}
    {#if copyUnknown}<p role="alert" class="problem" tabindex="-1" bind:this={resultAlert}>
        {t('toolbar.pdfa.copyUnknown')}
      </p>{/if}
    {#if copyResult}
      {#if copyResult.status === 'compliant'}
        <p role="status" class="success">{t('toolbar.pdfa.saved')}</p>
      {:else}
        <div role="alert" class="problem" tabindex="-1" bind:this={resultAlert}>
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
      {#if sourceResult?.status === 'nonCompliant' || (sourceResult?.status === 'compliant' && mode !== null && (mode !== 'image' || allowImageAlternative))}
        <button
          class="toolbar-btn primary"
          onclick={createCopy}
          disabled={phase !== 'ready' ||
            !acknowledged ||
            (mode === 'searchable' && (languageStatus !== 'ready' || invalidLanguage))}
          >{mode === 'searchable'
            ? t('toolbar.pdfa.createSearchable')
            : mode === 'preserve'
              ? t('toolbar.pdfa.createPreserve')
              : t('toolbar.pdfa.create')}</button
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
  .ocr-option {
    border: 0;
    padding: 0;
    min-width: 0;
    display: grid;
    gap: var(--space-2);
  }
  .language-section {
    display: grid;
    gap: var(--space-2);
    min-width: 0;
  }
  .language-section > button {
    justify-self: start;
  }
  .warning {
    border-inline-start: 3px solid var(--text-accent);
    padding-inline-start: var(--space-3);
  }
  .ocr-option label {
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
