<script module lang="ts">
  export type PageEditorMode = 'add' | 'objects' | 'replace'
</script>

<script lang="ts">
  import { onMount } from 'svelte'
  import { open, save } from '@tauri-apps/plugin-dialog'
  import {
    applyDirectContentEdits,
    editDirectPageObject,
    getPageDimensions,
    inspectDirectPageObjects,
    replaceDirectText,
    type PdfDirectEditBounds,
    type PdfDirectPageObject,
  } from '$lib/api/pdf/index.js'
  import type { OpenDocument } from '$lib/domain/document/contracts.js'
  import { t } from '$lib/i18n/index.js'
  import { documentStore } from '$lib/stores/app.js'
  import { toastStore } from '$lib/stores/ui/index.js'

  interface Props {
    mode: PageEditorMode
    source: Pick<OpenDocument, 'docId' | 'fileName' | 'filePath' | 'pageCount' | 'currentPage'>
    opener: HTMLButtonElement | null
    onclose: () => void
  }

  const { mode, source, opener, onclose }: Props = $props()
  const title = $derived(
    mode === 'add'
      ? t('toolbar.insert.textBox')
      : mode === 'replace'
        ? t('toolbar.insert.replaceText')
        : t('toolbar.insert.inspectObjects')
  )
  const pageIndex = $derived(source.currentPage - 1)
  let dialog: HTMLDialogElement
  let closed = false
  let phase = $state<'loading' | 'ready' | 'choosing' | 'saving'>('loading')
  let error = $state('')
  let page = $state({ width: 0, height: 0 })
  let objects = $state.raw<PdfDirectPageObject[]>([])
  let index = $state(0)
  let action = $state<'transform' | 'delete' | 'replace'>('transform')
  let bounds = $state<PdfDirectEditBounds>({ x: 72, y: 72, width: 240, height: 48 })
  let text = $state('')
  let fontPath = $state<string | null>(null)
  let fontSize = $state(14)
  const object = $derived(objects[index])
  const editable = $derived(
    !!object?.objectId &&
      !!object.bounds &&
      object.pageIndex === pageIndex &&
      object.kind !== 'link'
  )
  const replaceable = $derived(editable && object.kind === 'text' && !!object.label)
  const ascii = $derived(/^[ -~]+$/.test(text))
  // Match the native byte limit without silently truncating pasted input.
  const textBytes = $derived(new TextEncoder().encode(text).byteLength)
  const tooLong = $derived((mode === 'add' || action === 'replace') && textBytes > 8192)
  const maxFontSize = $derived(Math.min(240, bounds.height || 0))
  const validFontSize = $derived(fontSize >= 6 && fontSize <= maxFontSize)
  const fits = $derived(
    bounds.x >= 0 &&
      bounds.y >= 0 &&
      bounds.width > 0 &&
      bounds.height > 0 &&
      bounds.x + bounds.width <= page.width &&
      bounds.y + bounds.height <= page.height
  )
  const canSave = $derived.by(() => {
    if (phase !== 'ready' || !page.width || tooLong) return false
    if (mode === 'add') return !!text.trim() && (ascii || !!fontPath) && fits && validFontSize
    if (!editable) return false
    if (action === 'delete') return true
    if (action === 'replace') return replaceable && !!text.trim() && ascii && text !== object.label
    return (
      fits &&
      (bounds.x !== object.bounds?.x ||
        bounds.y !== object.bounds?.y ||
        bounds.width !== object.bounds?.width ||
        bounds.height !== object.bounds?.height)
    )
  })

  function close(): void {
    if (closed) return
    const trigger = opener
    closed = true
    dialog.close()
    onclose()
    trigger?.focus({ preventScroll: true })
  }

  function current(next: string | null = documentStore.activeDocument?.docId ?? null): boolean {
    if (closed) return false
    const active = documentStore.activeDocument
    if (
      next === source.docId &&
      active?.docId === source.docId &&
      active.filePath === source.filePath &&
      documentStore.currentPage === source.currentPage &&
      documentStore.pageCount === source.pageCount
    )
      return true
    close()
    toastStore.toastError(t('toolbar.insert.changed'))
    return false
  }

  onMount(() => {
    dialog.showModal()
    const dispose = documentStore.subscribeActiveDocument(next => {
      if (phase !== 'saving') current(next)
    })
    if (current()) void loadPage()
    return () => {
      closed = true
      dispose()
    }
  })

  function selectObject(next: number): void {
    error = ''
    index = next
    const item = objects[index]
    action = mode === 'replace' && item?.kind === 'text' ? 'replace' : 'transform'
    text = item?.kind === 'text' ? (item.label ?? '') : ''
    if (item?.bounds) bounds = { ...item.bounds }
  }

  async function loadPage(): Promise<void> {
    try {
      if (mode === 'add') {
        const { width, height } = await getPageDimensions(source.docId, pageIndex)
        if (!current()) return
        page = { width, height }
        bounds.width = Math.min(bounds.width, width)
        bounds.height = Math.min(bounds.height, height)
        bounds.x = Math.min(bounds.x, width - bounds.width)
        bounds.y = Math.min(bounds.y, height - bounds.height)
        return
      }
      const result = await inspectDirectPageObjects({ docId: source.docId, pageIndex })
      if (!current()) return
      if (result.pageIndex !== pageIndex) {
        error = t('toolbar.insert.loadFailed')
        return
      }
      page = { width: result.pageWidth, height: result.pageHeight }
      objects =
        mode === 'replace' ? result.objects.filter(item => item.kind === 'text') : result.objects
      const first = objects.findIndex(
        item => !!item.objectId && !!item.bounds && (mode !== 'replace' || item.kind === 'text')
      )
      selectObject(Math.max(0, first))
    } catch {
      error = t('toolbar.insert.loadFailed')
    } finally {
      phase = 'ready'
    }
  }

  async function chooseFont(): Promise<void> {
    if (phase !== 'ready' || !current()) return
    phase = 'choosing'
    error = ''
    try {
      const file = await open({
        multiple: false,
        directory: false,
        filters: [{ name: 'TrueType', extensions: ['ttf'] }],
      })
      if (!file || !current()) return
      if (!/\.ttf$/i.test(file)) {
        error = t('toolbar.insert.fontHelp')
        return
      }
      fontPath = file
    } catch {
      error = t('toolbar.insert.fontHelp')
    } finally {
      phase = 'ready'
    }
  }

  async function writeCopy(outputPath: string): Promise<boolean> {
    const docId = source.docId
    if (mode === 'add') {
      const result = await applyDirectContentEdits({
        docId,
        outputPath,
        linkDeletions: [],
        additions: [
          {
            kind: 'textBox',
            pageIndex,
            bounds: { ...bounds },
            text,
            style: { fontSize, color: '#111111', ...(fontPath ? { fontPath } : {}) },
          },
        ],
      })
      return !!result.outputPath && result.addedContentObjectCount === 1
    }
    if (!object?.objectId || !object.bounds || (action === 'replace' && !object.label)) return false
    const target = { docId, pageIndex, outputPath }
    const result =
      action === 'replace' && object.label
        ? await replaceDirectText({
            ...target,
            bounds: object.bounds,
            searchText: object.label,
            replacementText: text,
          })
        : await editDirectPageObject({
            ...target,
            objectId: object.objectId,
            ...(action === 'delete'
              ? { action: 'delete', bounds: null }
              : { action: 'transform', bounds: { ...bounds } }),
          })
    if (result.supported && result.outputPath) return true
    error = result.reason || t('toolbar.insert.failed')
    return false
  }

  async function saveCopy(): Promise<void> {
    if (!canSave || !current()) return
    error = ''
    phase = 'choosing'
    try {
      const outputPath = await save({
        title,
        filters: [{ name: t('dialog.pdfDocuments'), extensions: ['pdf'] }],
        defaultPath: source.fileName.replace(/\.pdf$/i, '') + '_edited.pdf',
      })
      if (!outputPath || !current()) return
      if (outputPath === source.filePath || outputPath === fontPath) {
        error = t('security.chooseCopy')
        return
      }
      phase = 'saving'
      if (!(await writeCopy(outputPath))) {
        if (!error) error = t('toolbar.insert.failed')
        return
      }
      close()
      toastStore.toastSuccess(t('toolbar.insert.saved'))
    } catch {
      error = t('toolbar.insert.failed')
    } finally {
      phase = 'ready'
    }
  }
</script>

<dialog
  bind:this={dialog}
  class="modal"
  aria-labelledby="edit-title"
  oncancel={event => {
    event.preventDefault()
    if (phase !== 'saving') close()
  }}
  onkeydown={event => event.stopPropagation()}
>
  <div class="modal-header">
    <h2 class="modal-title" id="edit-title">{title}</h2>
  </div>
  <div class="modal-body">
    {#if page.width}
      <p class="hint">
        {t('toolbar.insert.position', {
          page: source.currentPage,
          width: +page.width.toFixed(2),
          height: +page.height.toFixed(2),
        })}
      </p>
      <fieldset disabled={phase !== 'ready'} oninput={() => (error = '')}>
        {#if mode === 'add'}
          <label for="edit-text">{t('toolbar.signing.text')}</label>
          <input
            id="edit-text"
            class="form-input"
            dir="auto"
            bind:value={text}
            autocomplete="off"
            aria-invalid={tooLong}
          />
          <div class="font-row">
            <label for="font-size">{t('toolbar.insert.fontSize')}</label>
            <input
              id="font-size"
              type="number"
              class="form-input"
              min="6"
              max={maxFontSize}
              step="any"
              aria-invalid={!validFontSize}
              bind:value={fontSize}
            />
            <button class="toolbar-btn" onclick={chooseFont}
              >{t('toolbar.insert.chooseFont')}</button
            >
          </div>
          {#if !validFontSize}
            <p role="alert">
              {t('toolbar.insert.fontSize')} · 6–240 pt ≤ {t('toolbar.insert.height')}
            </p>
          {/if}
          {#if fontPath}
            <div class="font-row">
              <bdi>{fontPath.split(/[\\/]/).pop()}</bdi>
              <button class="toolbar-btn" onclick={() => (fontPath = null)}
                >{t('toolbar.insert.defaultFont')}</button
              >
            </div>
          {/if}
          <p class="hint" class:problem={!!text && !ascii && !fontPath}>
            {t('toolbar.insert.fontHelp')}
          </p>
        {:else}
          <p class="hint">{t('toolbar.insert.editHelp')}</p>
          {#if objects.length}
            <label for="edit-object">{t('toolbar.insert.object')}</label>
            <select
              id="edit-object"
              class="form-select"
              value={String(index)}
              onchange={e => selectObject(Number(e.currentTarget.value))}
            >
              {#each objects as item, i}
                {@const kind =
                  item.kind === 'text'
                    ? t('toolbar.signing.text')
                    : item.kind === 'image'
                      ? t('toolbar.insert.image')
                      : item.kind === 'shape'
                        ? t('toolbar.insert.shape')
                        : t('toolbar.insert.link')}
                <option value={String(i)}>{i + 1} · {kind} {item.label?.slice(0, 80) ?? ''}</option>
              {/each}
            </select>
            {#if object}
              <p class="details" dir="auto">
                {[
                  object.label,
                  object.target,
                  object.fontName,
                  object.fontSize ? object.fontSize + ' pt' : null,
                  object.color,
                ]
                  .filter(Boolean)
                  .join(' · ')}
              </p>
            {/if}
            {#if editable}
              <label for="edit-action">{t('toolbar.insert.action')}</label>
              <select
                id="edit-action"
                class="form-select"
                value={action}
                onchange={event => {
                  const value = event.currentTarget.value
                  if (value === 'transform' || value === 'delete' || value === 'replace') {
                    action = value
                    error = ''
                  }
                }}
              >
                <option value="transform">{t('toolbar.insert.transform')}</option>
                {#if replaceable}<option value="replace">{t('toolbar.insert.replaceText')}</option
                  >{/if}
                <option value="delete">{t('toolbar.signing.delete')}</option>
              </select>
              {#if action === 'replace'}
                <label for="replacement">{t('toolbar.insert.replacement')}</label>
                <input
                  id="replacement"
                  class="form-input"
                  bind:value={text}
                  autocomplete="off"
                  aria-invalid={tooLong}
                />
              {:else if action === 'delete'}
                <p class="problem">{t('toolbar.insert.deleteHelp')}</p>
              {/if}
            {:else}
              <p role="status">{t('toolbar.insert.readOnly')}</p>
            {/if}
          {:else}
            <p role="status">{t('toolbar.insert.noObjects')}</p>
          {/if}
        {/if}

        {#if tooLong}
          <p role="alert">{t('toolbar.signing.text')} · <bdi>{textBytes} / 8192 B (UTF-8)</bdi></p>
        {/if}
        {#if mode === 'add' || (object?.bounds && action === 'transform')}
          <div class="bounds">
            <label
              >X<input
                type="number"
                class="form-input"
                min="0"
                step="any"
                disabled={mode !== 'add' && !editable}
                bind:value={bounds.x}
              /></label
            >
            <label
              >Y<input
                type="number"
                class="form-input"
                min="0"
                step="any"
                disabled={mode !== 'add' && !editable}
                bind:value={bounds.y}
              /></label
            >
            <label
              >{t('toolbar.insert.width')}<input
                type="number"
                class="form-input"
                min="0"
                step="any"
                disabled={mode !== 'add' && !editable}
                bind:value={bounds.width}
              /></label
            >
            <label
              >{t('toolbar.insert.height')}<input
                type="number"
                class="form-input"
                min="0"
                step="any"
                disabled={mode !== 'add' && !editable}
                bind:value={bounds.height}
              /></label
            >
          </div>
          {#if !fits && (mode === 'add' || editable)}
            <p role="alert">{t('toolbar.insert.boundsError')}</p>
          {/if}
        {/if}
      </fieldset>
    {/if}
    {#if error}<p role="alert">{error}</p>{/if}
    {#if phase === 'loading' || phase === 'saving'}
      <p role="status">{phase === 'loading' ? t('app.loading') : t('security.saving')}</p>
    {/if}
  </div>
  <div class="modal-footer">
    <button class="toolbar-btn" onclick={close} disabled={phase === 'saving'}
      >{t('dialog.cancel')}</button
    >
    <button class="toolbar-btn primary" onclick={saveCopy} disabled={!canSave}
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
  fieldset {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    gap: var(--space-2);
    border: 0;
    min-width: 0;
    margin-top: var(--space-3);
  }
  label {
    font-weight: var(--weight-semibold);
  }
  .bounds {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(86px, 1fr));
    gap: var(--space-3);
    margin-top: var(--space-2);
  }
  .bounds input {
    width: 100%;
    margin-top: var(--space-1);
  }
  .font-row {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    align-items: center;
  }
  #font-size {
    width: 76px;
  }
  .details {
    max-height: 5rem;
    overflow: auto;
  }
  .hint,
  .details {
    color: var(--text-secondary);
  }
  .problem,
  [role='alert'] {
    color: var(--text-danger);
  }
</style>
