<script module lang="ts">
  export type PageEditorMode =
    | 'add'
    | 'addImage'
    | 'addLink'
    | 'addRectangle'
    | 'addOval'
    | 'addLine'
    | 'objects'
    | 'replace'
</script>

<script lang="ts">
  import { onMount, tick, untrack } from 'svelte'
  import { open, save } from '@tauri-apps/plugin-dialog'
  import {
    applyDirectContentEdits,
    applyDirectObjectEdits,
    getPageDimensions,
    inspectDirectPageObjects,
    type PdfDirectEditBounds,
    type PdfDirectPageObject,
    type PdfDirectObjectEdit,
    type PdfDirectEditAddition,
  } from '$lib/api/pdf/index.js'
  import type { OpenDocument } from '$lib/domain/document/contracts.js'
  import { t } from '$lib/i18n/index.js'
  import { documentStore } from '$lib/stores/app.js'
  import { toastStore } from '$lib/stores/ui/index.js'
  import {
    editKey,
    emptyEditHistory,
    MAX_QUEUED_EDITS,
    moveHistory,
    queueEdit,
    removeEdit,
  } from './edit-history.js'

  interface Props {
    mode: PageEditorMode
    source: Pick<OpenDocument, 'docId' | 'fileName' | 'filePath' | 'pageCount' | 'currentPage'>
    opener: HTMLButtonElement | null
    onclose: () => void
  }

  const { mode, source, opener, onclose }: Props = $props()
  const isAdding = $derived(mode.startsWith('add'))
  const isShapeAddition = $derived(
    mode === 'addRectangle' || mode === 'addOval' || mode === 'addLine'
  )
  const title = $derived(
    mode === 'add'
      ? t('toolbar.insert.textBox')
      : mode === 'addImage'
        ? t('toolbar.insert.image')
        : mode === 'addLink'
          ? t('toolbar.insert.link')
          : mode === 'addRectangle'
            ? t('toolbar.tools.rectangle')
            : mode === 'addOval'
              ? t('toolbar.annotate.oval')
              : mode === 'addLine'
                ? t('toolbar.insert.line')
                : mode === 'replace'
                  ? t('toolbar.insert.replaceText')
                  : t('toolbar.insert.inspectObjects')
  )
  let pageIndex = $state(untrack(() => source.currentPage - 1))
  let history = $state.raw(emptyEditHistory())
  let objectDetails = $state.raw(
    new Map<
      string,
      {
        kind: PdfDirectPageObject['kind']
        ordinal: number
        label: string | null
        bounds: PdfDirectEditBounds | null
      }
    >()
  )
  let baseline = $state('')
  let confirmDiscard = $state(false)
  let pendingAction: (() => void) | null = null
  let confirmOpener: HTMLElement | null = null
  let discardWholeSession = $state(false)
  let dialog: HTMLDialogElement
  let errorAlert = $state<HTMLElement | undefined>()
  let closed = false
  let phase = $state<'loading' | 'ready' | 'choosing' | 'saving'>('loading')
  let error = $state('')
  let inspectionFailed = $state(false)
  let page = $state({ width: 0, height: 0 })
  let objects = $state.raw<PdfDirectPageObject[]>([])
  let index = $state(0)
  let action = $state<'transform' | 'delete' | 'replace'>('transform')
  let bounds = $state<PdfDirectEditBounds>(
    untrack(() =>
      mode === 'addImage'
        ? { x: 72, y: 72, width: 180, height: 120 }
        : mode === 'addLink'
          ? { x: 72, y: 72, width: 240, height: 36 }
          : mode === 'addLine'
            ? { x: 72, y: 144, width: 180, height: 72 }
            : mode === 'addRectangle' || mode === 'addOval'
              ? { x: 72, y: 144, width: 180, height: 96 }
              : { x: 72, y: 72, width: 240, height: 48 }
    )
  )
  let imagePath = $state<string | null>(null)
  let linkUrl = $state('')
  let addBaseline = ''
  let text = $state('')
  let fontPath = $state<string | null>(null)
  let replacementFontPath = $state<string | null>(null)
  let fontSize = $state(14)
  const object = $derived(objects[index])
  function eligibleSourceText(value: string | null | undefined): value is string {
    return (
      typeof value === 'string' && !!value.trim() && value.length <= 8192 && /^[ -~]+$/.test(value)
    )
  }
  const editable = $derived(
    !!object?.objectId &&
      !!object.bounds &&
      object.pageIndex === pageIndex &&
      object.kind !== 'link'
  )
  const replaceable = $derived(
    editable && object.kind === 'text' && eligibleSourceText(object.label)
  )
  const replacementSizeUnsupported = $derived(
    typeof object?.fontSize === 'number' &&
      (!Number.isFinite(object.fontSize) || object.fontSize < 6 || object.fontSize > 240)
  )
  const ascii = $derived(/^[ -~]+$/.test(text))
  const singleLine = $derived(
    !/\p{Cc}/u.test(text) &&
      !/[\u061c\u200e\u200f\u2028-\u202e\u2066-\u2069]/u.test(text) &&
      !/[\ud800-\udfff]/u.test(text)
  )

  function supportedReplacementRun(value: string): boolean {
    let script: 'latin' | 'greek' | 'cyrillic' | null = null
    let afterLetter = false
    for (const character of value) {
      const current = /^\p{Script=Latin}$/u.test(character)
        ? 'latin'
        : /^\p{Script=Greek}$/u.test(character)
          ? 'greek'
          : /^\p{Script=Cyrillic}$/u.test(character)
            ? 'cyrillic'
            : null
      if (current) {
        if (script && script !== current) return false
        script = current
        afterLetter = true
      } else if (
        afterLetter &&
        /^\p{Script=Inherited}$/u.test(character) &&
        /^[\u0300-\u036f]$/u.test(character)
      ) {
        continue
      } else if (
        /^\p{Script=Common}$/u.test(character) &&
        /^[\u0020-\u007e\u00a0-\u00ac\u00ae-\u00bf\u00d7\u00f7\u2009\u202f\u2010-\u2015\u2018-\u201f\u2020\u2021\u2022\u2026\u2030\u2039\u203a\u20ac\u2212]$/u.test(
          character
        )
      ) {
        afterLetter = false
      } else return false
    }
    return true
  }
  // Match the native byte limit without silently truncating pasted input.
  const textBytes = $derived(new TextEncoder().encode(text).byteLength)
  const supportedWithFont = $derived(
    !!replacementFontPath && textBytes <= 8192 && supportedReplacementRun(text)
  )
  const tooLong = $derived(
    (mode === 'add' || (!isAdding && action === 'replace')) && textBytes > 8192
  )
  const normalizedUrl = $derived(linkUrl.trim())
  const validLink = $derived.by(() => {
    if (
      !/^(?:https?:\/\/|mailto:)\S+$/.test(normalizedUrl) ||
      new TextEncoder().encode(normalizedUrl).byteLength > 2048 ||
      /\p{Cc}/u.test(normalizedUrl) ||
      /[\u061c\u200e\u200f\u2028-\u202e\u2066-\u2069]/u.test(normalizedUrl) ||
      /[\ud800-\udfff]/u.test(normalizedUrl)
    )
      return false
    try {
      const address = new URL(normalizedUrl)
      return address.protocol === 'mailto:'
        ? /^[^@,]+@[^@,]+(?:,[^@,]+@[^@,]+)*$/.test(address.pathname)
        : !!address.hostname
    } catch {
      return false
    }
  })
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
  const canSaveForm = $derived.by(() => {
    if (phase !== 'ready' || !page.width || tooLong) return false
    if (isAdding) {
      if (!fits) return false
      if (mode === 'add') return !!text.trim() && (ascii || !!fontPath) && validFontSize
      if (mode === 'addImage') return !!imagePath
      if (mode === 'addLink') return validLink
      return true
    }
    if (!editable || (mode === 'replace' && !replaceable)) return false
    if (action === 'delete') return true
    if (action === 'replace')
      return (
        replaceable &&
        !!text.trim() &&
        singleLine &&
        (replacementFontPath ? supportedWithFont && !replacementSizeUnsupported : ascii) &&
        text !== object.label
      )
    return (
      fits &&
      (bounds.x !== object.bounds?.x ||
        bounds.y !== object.bounds?.y ||
        bounds.width !== object.bounds?.width ||
        bounds.height !== object.bounds?.height)
    )
  })

  function formSnapshot(): string {
    return JSON.stringify({
      action,
      text,
      bounds,
      fontPath: action === 'replace' ? replacementFontPath : null,
    })
  }
  const formDirty = $derived(!isAdding && baseline !== '' && formSnapshot() !== baseline)
  const candidate = $derived.by((): PdfDirectObjectEdit | null => {
    if (isAdding || !formDirty || !canSaveForm || !object?.objectId) return null
    const target = { pageIndex, objectId: object.objectId }
    if (action === 'delete') return { ...target, action: 'delete' }
    if (action === 'replace' && object.label)
      return {
        ...target,
        action: 'replace',
        searchText: object.label,
        replacementText: text,
        ...(replacementFontPath ? { fontPath: replacementFontPath } : {}),
      }
    if (action === 'transform') return { ...target, action: 'transform', bounds: { ...bounds } }
    return null
  })
  const atLimit = $derived(
    !!candidate && history.edits.size >= MAX_QUEUED_EDITS && !history.edits.has(editKey(candidate))
  )
  const canSave = $derived(
    isAdding
      ? canSaveForm
      : phase === 'ready' &&
          !inspectionFailed &&
          !atLimit &&
          (!formDirty || !!candidate) &&
          (history.edits.size > 0 || !!candidate)
  )

  $effect(() => {
    const message = error
    if (!message) return
    void tick().then(() => {
      if (closed || error !== message) return
      errorAlert?.focus({ preventScroll: true })
      errorAlert?.scrollIntoView?.({ block: 'nearest' })
    })
  })

  function askDiscard(next: () => void, wholeSession = false): void {
    pendingAction = next
    discardWholeSession = wholeSession
    confirmOpener = document.activeElement instanceof HTMLElement ? document.activeElement : null
    confirmDiscard = true
    void tick().then(() => document.getElementById('edit-keep')?.focus())
  }

  function keepEditing(): void {
    confirmDiscard = false
    pendingAction = null
    void tick().then(() => confirmOpener?.focus())
  }

  function addSnapshot(): string {
    return JSON.stringify({ bounds, text, fontPath, fontSize, imagePath, linkUrl })
  }

  function requestClose(): void {
    if (
      isAdding
        ? addBaseline !== '' && addSnapshot() !== addBaseline
        : history.edits.size > 0 || formDirty
    )
      askDiscard(close, true)
    else close()
  }

  function guardForm(next: () => void): void {
    if (formDirty) askDiscard(next)
    else next()
  }

  function addChange(): void {
    if (!candidate || atLimit) return
    if (object) {
      const details = new Map(objectDetails)
      details.set(editKey(candidate), {
        kind: object.kind,
        ordinal: index + 1,
        label: object.label,
        bounds: object.bounds,
      })
      objectDetails = details
    }
    history = queueEdit(history, candidate)
    baseline = formSnapshot()
  }

  function changeHistory(direction: 'undo' | 'redo'): void {
    guardForm(() => {
      history = moveHistory(history, direction)
      selectObject(index)
    })
  }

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
    const nativeClose = () => {
      if (phase === 'ready' && !confirmDiscard) requestClose()
    }
    window.addEventListener('900pdf:close-page-editor', nativeClose)
    const dispose = documentStore.subscribeActiveDocument(next => {
      if (phase !== 'saving') current(next)
    })
    if (current()) void loadPage()
    return () => {
      closed = true
      window.removeEventListener('900pdf:close-page-editor', nativeClose)
      dispose()
    }
  })

  function selectObject(next: number): void {
    error = ''
    index = next
    const item = objects[index]
    const queued = item?.objectId
      ? history.edits.get(editKey({ pageIndex, objectId: item.objectId }))
      : undefined
    action =
      queued?.action ??
      (mode === 'replace' && item?.kind === 'text' && eligibleSourceText(item.label)
        ? 'replace'
        : 'transform')
    text =
      queued?.action === 'replace'
        ? queued.replacementText
        : item?.kind === 'text'
          ? (item.label ?? '')
          : ''
    replacementFontPath = queued?.action === 'replace' ? (queued.fontPath ?? null) : null
    if (item?.bounds)
      bounds = queued?.action === 'transform' ? { ...queued.bounds } : { ...item.bounds }
    baseline = formSnapshot()
  }

  function changePage(next: number, objectId?: string): void {
    if (!Number.isInteger(next) || next < 0 || next >= source.pageCount || phase !== 'ready') return
    guardForm(() => {
      pageIndex = next
      phase = 'loading'
      page = { width: 0, height: 0 }
      objects = []
      baseline = ''
      void loadPage(objectId)
    })
  }

  async function loadPage(objectId?: string): Promise<void> {
    inspectionFailed = false
    try {
      if (isAdding) {
        const { width, height } = await getPageDimensions(source.docId, pageIndex)
        if (!current()) return
        if (!Number.isFinite(width) || !Number.isFinite(height) || width <= 0 || height <= 0) {
          inspectionFailed = true
          error = t('toolbar.insert.loadFailed')
          return
        }
        const inset = isShapeAddition ? 1 : 0
        if (width <= inset * 2 || height <= inset * 2) {
          inspectionFailed = true
          error = t('toolbar.insert.boundsError')
          return
        }
        page = { width, height }
        bounds.width = Math.min(bounds.width, width - inset * 2)
        bounds.height = Math.min(bounds.height, height - inset * 2)
        bounds.x = Math.max(inset, Math.min(bounds.x, width - inset - bounds.width))
        bounds.y = Math.max(inset, Math.min(bounds.y, height - inset - bounds.height))
        addBaseline = addSnapshot()
        return
      }
      const result = await inspectDirectPageObjects({ docId: source.docId, pageIndex })
      if (!current()) return
      if (
        result.pageIndex !== pageIndex ||
        !Number.isFinite(result.pageWidth) ||
        !Number.isFinite(result.pageHeight) ||
        result.pageWidth <= 0 ||
        result.pageHeight <= 0
      ) {
        inspectionFailed = true
        error = t('toolbar.insert.loadFailed')
        return
      }
      // Inspection already reports visible-page coordinates in display orientation.
      page = { width: result.pageWidth, height: result.pageHeight }
      objects =
        mode === 'replace' ? result.objects.filter(item => item.kind === 'text') : result.objects
      const first = objects.findIndex(
        item =>
          !!item.objectId &&
          !!item.bounds &&
          (mode !== 'replace' || (item.kind === 'text' && eligibleSourceText(item.label)))
      )
      const requested = objectId ? objects.findIndex(item => item.objectId === objectId) : -1
      if (objectId && requested < 0) {
        inspectionFailed = true
        objects = []
        error = t('toolbar.insert.loadFailed')
        return
      }
      selectObject(requested >= 0 ? requested : Math.max(0, first))
    } catch {
      inspectionFailed = true
      error = t('toolbar.insert.loadFailed')
    } finally {
      phase = 'ready'
    }
  }

  async function chooseFont(): Promise<void> {
    if (phase !== 'ready' || !current()) return
    const replacing = !isAdding
    const targetPage = pageIndex
    const targetObject = object?.objectId
    if (replacing && (action !== 'replace' || !targetObject || replacementSizeUnsupported)) return
    phase = 'choosing'
    error = ''
    try {
      const file = await open({
        multiple: false,
        directory: false,
        filters: [{ name: 'TrueType', extensions: ['ttf'] }],
      })
      if (!file || !current()) return
      if (
        replacing &&
        (pageIndex !== targetPage || object?.objectId !== targetObject || action !== 'replace')
      )
        return
      if (!/\.ttf$/i.test(file)) {
        error = t(replacing ? 'toolbar.insert.replacementFontHelp' : 'toolbar.insert.fontHelp')
        return
      }
      if (replacing) replacementFontPath = file
      else fontPath = file
    } catch {
      if (!closed)
        error = t(replacing ? 'toolbar.insert.replacementFontHelp' : 'toolbar.insert.fontHelp')
    } finally {
      if (!closed) phase = 'ready'
    }
  }

  async function chooseImage(): Promise<void> {
    if (mode !== 'addImage' || phase !== 'ready' || !current()) return
    phase = 'choosing'
    error = ''
    try {
      const file = await open({
        multiple: false,
        directory: false,
        filters: [{ name: 'PNG / JPEG', extensions: ['png', 'jpg', 'jpeg'] }],
      })
      if (!file || !current()) return
      if (!/\.(?:png|jpe?g)$/i.test(file)) {
        error = t('toolbar.signing.errorImageType')
        return
      }
      imagePath = file
    } catch {
      if (!closed) error = t('toolbar.signing.errorImageType')
    } finally {
      if (!closed) phase = 'ready'
    }
  }

  function buildAddition(): PdfDirectEditAddition | null {
    const box = { ...bounds }
    if (mode === 'add')
      return {
        kind: 'textBox',
        pageIndex,
        bounds: box,
        text,
        style: { fontSize, color: '#111111', ...(fontPath ? { fontPath } : {}) },
      }
    else if (mode === 'addImage' && imagePath) {
      const fileName = imagePath.split(/[\\/]/).pop() || 'image'
      return {
        kind: 'image',
        pageIndex,
        bounds: box,
        imageData: null,
        imagePath,
        altText: fileName.replace(/\.[^.]+$/, '') || 'image',
      }
    } else if (mode === 'addLink')
      return { kind: 'link', pageIndex, bounds: box, url: normalizedUrl }
    else if (mode === 'addRectangle' || mode === 'addOval' || mode === 'addLine') {
      const shape = mode === 'addRectangle' ? 'rectangle' : mode === 'addOval' ? 'ellipse' : 'line'
      return {
        kind: 'shape',
        pageIndex,
        bounds: box,
        shape,
        strokeColor: '#1d4ed8',
        fillColor: shape === 'line' ? null : '#dbeafe',
        lineWidth: 2,
      }
    } else return null
  }

  async function writeCopy(
    outputPath: string,
    pendingEdits: PdfDirectObjectEdit[],
    addition: PdfDirectEditAddition | null
  ): Promise<boolean> {
    const docId = source.docId
    if (isAdding) {
      if (!addition) return false
      const result = await applyDirectContentEdits({
        docId,
        outputPath,
        linkDeletions: [],
        additions: [addition],
      })
      return (
        result.outputPath === outputPath &&
        (addition.kind === 'link'
          ? result.addedLinkAnnotationCount === 1
          : result.addedContentObjectCount === 1)
      )
    }
    if (!pendingEdits.length || pendingEdits.length > MAX_QUEUED_EDITS) return false
    const result = await applyDirectObjectEdits({ docId, edits: pendingEdits, outputPath })
    if (result.supported && result.outputPath) return true
    error = result.reason || t('toolbar.insert.failed')
    return false
  }

  async function saveCopy(): Promise<void> {
    if (!canSave || !current()) return
    error = ''
    const pending = candidate ? queueEdit(history, candidate) : history
    const pendingEdits = [...pending.edits.values()]
    const addition = isAdding ? buildAddition() : null
    if (isAdding && !addition) return
    const protectedPaths = [...history.edits.values(), ...pendingEdits].flatMap(edit =>
      edit.action === 'replace' && edit.fontPath ? [edit.fontPath] : []
    )
    if (fontPath) protectedPaths.push(fontPath)
    if (imagePath) protectedPaths.push(imagePath)
    if (replacementFontPath) protectedPaths.push(replacementFontPath)
    phase = 'choosing'
    try {
      const outputPath = await save({
        title,
        filters: [{ name: t('dialog.pdfDocuments'), extensions: ['pdf'] }],
        defaultPath: source.fileName.replace(/\.pdf$/i, '') + '_edited.pdf',
      })
      if (!outputPath || !current()) return
      if (outputPath === source.filePath || protectedPaths.includes(outputPath)) {
        error = t('security.chooseCopy')
        return
      }
      phase = 'saving'
      if (!(await writeCopy(outputPath, pendingEdits, addition))) {
        if (!error) error = t('toolbar.insert.failed')
        return
      }
      if (!current()) return
      close()
      toastStore.toastSuccess(t('toolbar.insert.saved'))
    } catch {
      if (!closed) error = t('toolbar.insert.failed')
    } finally {
      if (!closed) phase = 'ready'
    }
  }
</script>

<dialog
  bind:this={dialog}
  class="modal"
  aria-labelledby="edit-title"
  oncancel={event => {
    event.preventDefault()
    if (confirmDiscard) keepEditing()
    else if (phase !== 'saving') requestClose()
  }}
  onkeydown={event => event.stopPropagation()}
>
  <div class="modal-header">
    <h2 class="modal-title" id="edit-title">{title}</h2>
  </div>
  <div class="modal-body">
    {#if !isAdding}
      <fieldset disabled={phase !== 'ready' || confirmDiscard} class="page-chooser">
        <label for="edit-page">{t('toolbar.pageLabel')}</label>
        <input
          id="edit-page"
          class="form-input"
          type="number"
          min="1"
          max={source.pageCount}
          value={pageIndex + 1}
          onchange={event => {
            const next = Number(event.currentTarget.value) - 1
            event.currentTarget.value = String(pageIndex + 1)
            changePage(next)
          }}
        />
      </fieldset>
    {/if}
    {#if page.width}
      <p class="hint">
        {t('toolbar.insert.position', {
          page: pageIndex + 1,
          width: +page.width.toFixed(2),
          height: +page.height.toFixed(2),
        })}
      </p>
      <fieldset disabled={phase !== 'ready' || confirmDiscard} oninput={() => (error = '')}>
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
        {:else if mode === 'addImage'}
          <div class="font-row">
            <button
              type="button"
              class="toolbar-btn"
              onclick={chooseImage}
              aria-describedby="insert-image-help">{t('toolbar.insert.chooseImage')}</button
            >
            {#if imagePath}<bdi>{imagePath.split(/[\\/]/).pop()}</bdi>{/if}
          </div>
          <p id="insert-image-help" class="hint">{t('toolbar.signing.errorImageType')}</p>
        {:else if mode === 'addLink'}
          <label for="insert-link-url">{t('toolbar.insert.linkUrl')}</label>
          <input
            id="insert-link-url"
            type="text"
            dir="ltr"
            class="form-input"
            bind:value={linkUrl}
            autocomplete="off"
            spellcheck="false"
            aria-describedby="insert-link-help"
            aria-invalid={!!linkUrl && !validLink}
            onpaste={event => {
              const pasted = event.clipboardData?.getData('text/plain')
              if (pasted && /[\r\n\u2028\u2029]/.test(pasted)) {
                event.preventDefault()
                error = t('toolbar.insert.linkUrlHelp')
              }
            }}
          />
          <p id="insert-link-help" class="hint" class:problem={!!linkUrl && !validLink}>
            {t('toolbar.insert.linkUrlHelp')}
          </p>
        {:else if !isAdding}
          <p class="hint">{t('toolbar.insert.editHelp')}</p>
          {#if objects.length}
            <label for="edit-object">{t('toolbar.insert.object')}</label>
            <select
              id="edit-object"
              class="form-select"
              value={String(index)}
              onchange={e => {
                const next = Number(e.currentTarget.value)
                e.currentTarget.value = String(index)
                guardForm(() => selectObject(next))
              }}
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
            {#if editable && (mode !== 'replace' || replaceable)}
              <label for="edit-action">{t('toolbar.insert.action')}</label>
              <select
                id="edit-action"
                class="form-select"
                value={action}
                onchange={event => {
                  const value = event.currentTarget.value
                  if (value === 'transform' || value === 'delete' || value === 'replace') {
                    if (value !== 'replace') replacementFontPath = null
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
                  dir="auto"
                  bind:value={text}
                  autocomplete="off"
                  aria-invalid={tooLong ||
                    !singleLine ||
                    (!!replacementFontPath && !supportedWithFont)}
                  aria-describedby="replacement-font-help"
                  onpaste={event => {
                    const pasted = event.clipboardData?.getData('text/plain')
                    if (pasted && /[\r\n\u2028\u2029]/.test(pasted)) {
                      event.preventDefault()
                      error = t('toolbar.insert.replacementFontHelp')
                    }
                  }}
                />
                <div class="font-row">
                  <button
                    type="button"
                    class="toolbar-btn"
                    onclick={chooseFont}
                    disabled={replacementSizeUnsupported}
                    aria-describedby="replacement-font-help"
                    >{t('toolbar.insert.chooseFont')}</button
                  >
                  {#if replacementFontPath}
                    <bdi>{replacementFontPath.split(/[\\/]/).pop()}</bdi>
                    <button
                      type="button"
                      class="toolbar-btn"
                      onclick={() => {
                        replacementFontPath = null
                        error = ''
                      }}>{t('toolbar.insert.defaultFont')}</button
                    >
                  {/if}
                </div>
                <p
                  id="replacement-font-help"
                  class="hint"
                  class:problem={replacementSizeUnsupported ||
                    (!!text &&
                      ((!ascii && !replacementFontPath) ||
                        (!!replacementFontPath && !supportedWithFont)))}
                >
                  {t('toolbar.insert.replacementFontHelp')}
                </p>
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
        {#if isShapeAddition}<p id="insert-shape-help" class="hint">
            {t('toolbar.insert.shapeStrokeHelp')}
          </p>{/if}
        {#if isAdding || (object?.bounds && action === 'transform' && editable && (mode !== 'replace' || replaceable))}
          <div class="bounds">
            <label
              >X<input
                type="number"
                class="form-input"
                min="0"
                step="any"
                disabled={!isAdding && !editable}
                aria-describedby={isShapeAddition ? 'insert-shape-help' : undefined}
                bind:value={bounds.x}
              /></label
            >
            <label
              >Y<input
                type="number"
                class="form-input"
                min="0"
                step="any"
                disabled={!isAdding && !editable}
                aria-describedby={isShapeAddition ? 'insert-shape-help' : undefined}
                bind:value={bounds.y}
              /></label
            >
            <label
              >{t('toolbar.insert.width')}<input
                type="number"
                class="form-input"
                min="0"
                step="any"
                disabled={!isAdding && !editable}
                aria-describedby={isShapeAddition ? 'insert-shape-help' : undefined}
                bind:value={bounds.width}
              /></label
            >
            <label
              >{t('toolbar.insert.height')}<input
                type="number"
                class="form-input"
                min="0"
                step="any"
                disabled={!isAdding && !editable}
                aria-describedby={isShapeAddition ? 'insert-shape-help' : undefined}
                bind:value={bounds.height}
              /></label
            >
          </div>
          {#if !fits && (isAdding || editable)}
            <p role="alert">{t('toolbar.insert.boundsError')}</p>
          {/if}
        {/if}
        {#if !isAdding}
          {#if formDirty}
            <p class:problem={!candidate} role="status">
              {candidate ? t('toolbar.insert.unsavedChange') : t('toolbar.insert.invalidChange')}
            </p>
          {/if}
          {#if atLimit}<p role="alert">
              {t('toolbar.insert.batchLimit', { count: MAX_QUEUED_EDITS })}
            </p>{/if}
          <button
            type="button"
            class="toolbar-btn queue-action"
            onclick={addChange}
            disabled={!candidate || atLimit}
          >
            {candidate && history.edits.has(editKey(candidate))
              ? t('toolbar.insert.updateChange')
              : t('toolbar.insert.addChange')}
          </button>
        {/if}
      </fieldset>
    {/if}
    {#if !isAdding}
      <section
        class="change-list"
        aria-label={t('toolbar.insert.queuedChanges', { count: history.edits.size })}
      >
        <div class="change-heading">
          <h3>{t('toolbar.insert.queuedChanges', { count: history.edits.size })}</h3>
          <div class="history-controls">
            <button
              class="toolbar-btn"
              onclick={() => changeHistory('undo')}
              disabled={phase !== 'ready' || confirmDiscard || history.cursor === 0}
              >{t('toolbar.insert.undoChange')}</button
            >
            <button
              class="toolbar-btn"
              onclick={() => changeHistory('redo')}
              disabled={phase !== 'ready' ||
                confirmDiscard ||
                history.cursor === history.changes.length}>{t('toolbar.insert.redoChange')}</button
            >
          </div>
        </div>
        {#if history.edits.size}
          <ul>
            {#each [...history.edits.entries()] as [key, edit] (key)}
              {@const detail = objectDetails.get(key)}
              {@const kind =
                detail?.kind === 'text'
                  ? t('toolbar.signing.text')
                  : detail?.kind === 'image'
                    ? t('toolbar.insert.image')
                    : detail?.kind === 'shape'
                      ? t('toolbar.insert.shape')
                      : t('toolbar.insert.object')}
              <li>
                <div class="change-info">
                  <div class="change-title">
                    {t('toolbar.pageLabel')}
                    {edit.pageIndex + 1} · {kind}
                    {detail?.ordinal ?? ''} · {edit.action === 'replace'
                      ? t('toolbar.insert.replaceText')
                      : edit.action === 'delete'
                        ? t('toolbar.signing.delete')
                        : t('toolbar.insert.transform')}
                  </div>
                  {#if edit.action === 'replace'}
                    <div class="change-preview">
                      <bdi title={edit.searchText}>{edit.searchText}</bdi> →
                      <bdi title={edit.replacementText}>{edit.replacementText}</bdi>
                    </div>
                    {#if edit.fontPath}<p class="hint">
                        <bdi>{edit.fontPath.split(/[\\/]/).pop()}</bdi>
                      </p>{/if}
                  {:else if edit.action === 'transform' && detail?.bounds}
                    <div class="change-preview">
                      <bdi
                        >{detail.bounds.x}, {detail.bounds.y} · {detail.bounds.width} × {detail
                          .bounds.height}</bdi
                      >
                      →
                      <bdi
                        >{edit.bounds.x}, {edit.bounds.y} · {edit.bounds.width} × {edit.bounds
                          .height}</bdi
                      >
                    </div>
                  {:else if detail?.label}
                    <div class="change-preview"><bdi title={detail.label}>{detail.label}</bdi></div>
                  {/if}
                </div>
                <div class="change-actions">
                  <button
                    class="toolbar-btn"
                    disabled={phase !== 'ready' || confirmDiscard}
                    onclick={() => changePage(edit.pageIndex, edit.objectId)}
                    >{t('toolbar.insert.editQueued')}</button
                  >
                  <button
                    class="toolbar-btn"
                    disabled={phase !== 'ready' || confirmDiscard}
                    onclick={() =>
                      guardForm(() => {
                        history = removeEdit(history, key)
                        selectObject(index)
                      })}>{t('toolbar.insert.removeQueued')}</button
                  >
                </div>
              </li>
            {/each}
          </ul>
        {:else}
          <p class="hint empty-queue">{t('toolbar.insert.noChanges')}</p>
        {/if}
      </section>
    {/if}
    {#if confirmDiscard}
      <div
        class="confirm"
        role="alertdialog"
        aria-modal="true"
        aria-labelledby="edit-discard-title"
      >
        <p id="edit-discard-title">
          {discardWholeSession
            ? t('toolbar.insert.discardChangesConfirm')
            : t('toolbar.insert.discardDraftConfirm')}
        </p>
        <div class="history-controls">
          <button id="edit-keep" class="toolbar-btn" onclick={keepEditing}
            >{t('toolbar.insert.keepEditing')}</button
          >
          <button
            class="toolbar-btn"
            onclick={() => {
              const next = pendingAction
              confirmDiscard = false
              pendingAction = null
              next?.()
            }}>{t('toolbar.insert.discardChanges')}</button
          >
        </div>
      </div>
    {/if}
    {#if error}<p role="alert" tabindex="-1" bind:this={errorAlert}>{error}</p>{/if}
    {#if phase === 'loading' || phase === 'saving'}
      <p role="status">{phase === 'loading' ? t('app.loading') : t('security.saving')}</p>
    {/if}
  </div>
  <div class="modal-footer">
    <button
      class="toolbar-btn"
      onclick={requestClose}
      disabled={phase === 'saving' || confirmDiscard}>{t('dialog.cancel')}</button
    >
    <button class="toolbar-btn primary" onclick={saveCopy} disabled={!canSave || confirmDiscard}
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
  .page-chooser {
    margin: 0 0 var(--space-3);
  }
  .queue-action {
    justify-self: start;
    border: var(--border-width) solid var(--border-focus);
    color: var(--text-accent);
    padding-inline: var(--space-4);
  }
  .queue-action:not(:disabled):hover {
    background: var(--surface-active);
  }
  .change-list {
    margin-top: var(--space-5);
    border-top: var(--border-width) solid var(--border-default);
    padding-top: var(--space-4);
  }
  .change-heading {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
  }
  .change-list h3 {
    margin: 0;
    font-size: var(--text-sm);
  }
  .change-list ul {
    display: grid;
    gap: var(--space-2);
    max-height: 12rem;
    overflow-y: auto;
    padding: 0;
    margin: var(--space-3) 0 0;
    list-style: none;
  }
  .change-list li {
    min-width: 0;
    padding: var(--space-3);
    border: var(--border-width) solid var(--border-subtle);
    border-radius: var(--border-radius-md);
  }
  .change-info {
    min-width: 0;
  }
  .change-title {
    font-weight: var(--weight-semibold);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .change-preview {
    display: flex;
    gap: var(--space-2);
    color: var(--text-secondary);
    min-width: 0;
  }
  .change-preview bdi {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .change-actions,
  .history-controls {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    align-items: center;
  }
  .change-actions {
    margin-top: var(--space-2);
  }
  .empty-queue {
    margin-top: var(--space-3);
  }
  .modal-body {
    min-height: 0;
    overscroll-behavior: contain;
  }
  .modal-footer {
    flex-wrap: wrap;
  }
  .confirm {
    border: var(--border-width) solid var(--border-default);
    padding: var(--space-3);
    margin-top: var(--space-3);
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
