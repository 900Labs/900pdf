<script lang="ts">
  import { onMount, onDestroy, tick } from 'svelte'
  import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog'
  import { listen, emit } from '@tauri-apps/api/event'
  import { isTauri } from '@tauri-apps/api/core'
  import { getCurrentWebview } from '@tauri-apps/api/webview'
  import { createOpenQueue } from './app-shell/open-queue.js'

  import {
    annotationStore,
    documentStore,
    ensureDefaultAnnotationStore,
    ensureDefaultFormStore,
    formStore,
  } from '../lib/stores/app.js'
  import { searchStore, shortcutStore, toastStore, shellStore } from '$lib/stores/ui/index.js'
  import { settingsStore } from '$lib/stores/settings/index.js'
  import { ensureDefaultDocumentStore } from '$lib/stores/document/index.js'

  import { ApiError } from '$lib/api/core/errors.js'
  import { getErrorTranslationKey } from '$lib/api/error-i18n.js'
  import { toErrorMessage } from '$lib/stores/core/operation.js'

  import { t } from '$lib/i18n/index.js'

  import Toolbar from '$lib/components/Toolbar.svelte'
  import Sidebar from '$lib/components/Sidebar.svelte'
  import Viewer from '$lib/components/Viewer.svelte'
  import WelcomeScreen from '$lib/components/WelcomeScreen.svelte'
  import BatchQueue from '$lib/components/BatchQueue.svelte'
  import MergeSplit from '$lib/components/MergeSplit.svelte'
  import PageReorder from '$lib/components/PageReorder.svelte'
  import PasswordPrompt from '$lib/components/PasswordPrompt.svelte'
  import FormClosePrompt from '$lib/components/FormClosePrompt.svelte'
  import SignedCopyConfirm from '$lib/components/SignedCopyConfirm.svelte'
  import {
    getAnnotationHistoryShortcut,
    registerAppShellShortcuts,
    type AnnotationHistoryCommand,
  } from './app-shell/shortcuts.js'
  import { basename } from '$lib/utils/core/paths.js'
  import { matchesShortcut } from '$lib/utils/format/keyboard.js'
  import type { OpenDocument } from '$lib/domain/document/contracts.js'

  interface PasswordPromptRequest {
    path: string
    fileName: string
    errorMessage: string | null
  }

  interface FormCloseRequest {
    docId: string
    fileName: string
    protectedSource: boolean
    finish: (approved: boolean) => void
  }

  // Initialize the shared reactive state before the route or toolbar reads it.
  ensureDefaultDocumentStore()
  ensureDefaultAnnotationStore()

  let isDragOver = $state(false)
  let isSaving = $state(false)
  let saveDialogOpen = $state(false)
  let signedSave = $state.raw<{
    doc: OpenDocument
    current: () => boolean
    dispose: () => void
  } | null>(null)
  let pageEditorOpen = $state(false)
  let passwordPrompt = $state<PasswordPromptRequest | null>(null)
  let isPasswordSubmitting = $state(false)
  let closeInProgress = $state(false)
  let formClosePrompt = $state<FormCloseRequest | null>(null)
  let isFormCloseSaving = $state(false)
  let formCloseError = $state<string | null>(null)
  let closeGuardStatus = $state<'pending' | 'ready' | 'unavailable'>('pending')
  let windowCloseInProgress = false
  let finishPasswordRequest: (() => void) | null = null
  let cleanupFns: Array<() => void> = []
  let destroyed = false

  const hasDocument = $derived(documentStore.hasDocument)
  const activeModal = $derived(shellStore.activeModal)
  const showMergeSplit = $derived(activeModal === 'merge' || activeModal === 'split')
  const showPageReorder = $derived(activeModal === 'reorder')
  const showBatchQueue = $derived(activeModal === 'batch')
  const hasModal = $derived(shellStore.hasModal)
  const openDocuments = $derived(documentStore.openDocumentList)
  const activeDocId = $derived(documentStore.activeDocId)
  const searchOpen = $derived(searchStore.search.isOpen)
  const docTitle = $derived(documentStore.title)
  const annotationHistoryBusy = $derived(annotationStore.isHistoryBusy)
  const annotationHistoryAvailable = $derived(
    activeDocId !== null &&
      activeDocId === annotationStore.currentDocId &&
      !annotationStore.isLoading &&
      !annotationHistoryBusy &&
      !hasModal &&
      !closeInProgress &&
      !saveDialogOpen
  )
  const canUndoAnnotation = $derived(annotationHistoryAvailable && annotationStore.canUndo)
  const canRedoAnnotation = $derived(annotationHistoryAvailable && annotationStore.canRedo)
  const canOpenDocuments = $derived(closeGuardStatus !== 'pending')
  const canEditForms = $derived(closeGuardStatus === 'ready')
  const activeSidebarTab = $derived(
    !canEditForms && shellStore.sidebarTab === 'forms' ? 'thumbnails' : shellStore.sidebarTab
  )
  const isDirty = $derived(
    (documentStore.activeDocument?.isDirty ?? false) ||
      (activeDocId !== null && formStore.isDirtyForDocument(activeDocId))
  )

  // Keep the OS window title in sync with the open document.
  // Prefix with • when there are unsaved changes (standard macOS/Linux convention).
  $effect(() => {
    const base = '900PDF'
    if (docTitle) {
      document.title = isDirty ? `• ${docTitle} — ${base}` : `${docTitle} — ${base}`
    } else {
      document.title = base
    }
  })

  function handleSave(): void {
    const active = documentStore.activeDocument
    if (!active || isSaving || saveDialogOpen || hasModal || pageEditorOpen) return
    const doc = { ...active }
    saveDialogOpen = true
    let changed = false
    const dispose = documentStore.subscribeActiveDocument(next => {
      if (next !== doc.docId) changed = true
    })
    const current = () =>
      !destroyed &&
      !changed &&
      documentStore.activeDocument?.docId === doc.docId &&
      documentStore.activeDocument.filePath === doc.filePath
    if (doc.hasDigitalSignatures) signedSave = { doc, current, dispose }
    else void saveCopy(doc, false, current, dispose)
  }

  function cancelSignedSave(): void {
    signedSave?.dispose()
    signedSave = null
    saveDialogOpen = false
  }

  function confirmSignedSave(): void {
    const pending = signedSave
    signedSave = null
    if (pending) void saveCopy(pending.doc, true, pending.current, pending.dispose)
  }

  async function saveCopy(
    doc: OpenDocument,
    acknowledged: boolean,
    current: () => boolean,
    dispose: () => void
  ): Promise<void> {
    try {
      if (!current()) {
        toastStore.toastError(t('signedCopy.sourceChanged'))
        return
      }
      const outputPath = await saveDialog({
        title: t('dialog.saveAs'),
        defaultPath: acknowledged
          ? doc.fileName.replace(/\.pdf$/i, '') + '_copy.pdf'
          : doc.filePath,
        filters: [{ name: t('dialog.pdfDocuments'), extensions: ['pdf'] }],
      })
      if (!outputPath) return
      if (!current()) {
        toastStore.toastError(t('signedCopy.sourceChanged'))
        return
      }
      if (acknowledged && outputPath === doc.filePath) {
        toastStore.toastError(t('signedCopy.separate'))
        return
      }
      isSaving = true
      shellStore.setLoading('save-file')
      try {
        if (acknowledged) await documentStore.saveDocument(doc.docId, outputPath, true)
        else await documentStore.saveDocument(doc.docId, outputPath)
        toastStore.toastSuccess(t('toolbar.fileSaved'))
      } catch (err) {
        const message = acknowledged
          ? t('signedCopy.failed')
          : err instanceof ApiError
            ? `${t('errors.saveFailed')}: ${err.message}`
            : t('errors.saveFailed')
        toastStore.toastError(message)
        if (!acknowledged) console.error('[page] Save failed:', err)
      } finally {
        isSaving = false
        shellStore.clearLoading('save-file')
      }
    } catch {
      toastStore.toastError(t('errors.saveDialogFailed'))
    } finally {
      dispose()
      saveDialogOpen = false
    }
  }

  function getOpenErrorMessage(err: unknown): string {
    if (err instanceof ApiError) {
      return t(getErrorTranslationKey(err.code))
    }
    return err instanceof Error ? err.message : t('errors.openFailed')
  }

  function getErrorSourceCode(err: unknown, depth = 0): string | null {
    if (depth > 6 || typeof err !== 'object' || err === null) {
      return null
    }

    if (err instanceof ApiError) {
      return err.code
    }

    const record = err as {
      code?: unknown
      kind?: unknown
      details?: unknown
      cause?: unknown
    }
    const details = record.details

    if (typeof details === 'object' && details !== null) {
      const sourceCode = (details as { sourceCode?: unknown }).sourceCode
      if (typeof sourceCode === 'string') {
        return sourceCode
      }
    }

    if (typeof record.kind === 'string') {
      return record.kind
    }

    if (typeof record.code === 'string' && record.code !== 'StoreOperationFailed') {
      return record.code
    }

    return getErrorSourceCode(record.cause, depth + 1)
  }

  function isPasswordRequiredError(err: unknown): boolean {
    return getErrorSourceCode(err) === 'Unauthorized'
  }

  function openPasswordPrompt(path: string, errorMessage: string | null = null): void {
    passwordPrompt = {
      path,
      fileName: basename(path) || path,
      errorMessage,
    }
    shellStore.openModal('password')
  }

  function closePasswordPrompt(): void {
    passwordPrompt = null
    isPasswordSubmitting = false
    shellStore.closeModal()
    const finish = finishPasswordRequest
    finishPasswordRequest = null
    finish?.()
  }

  async function openDocumentByPath(path: string): Promise<void> {
    try {
      await documentStore.openDocumentByPath(path)
    } catch (err) {
      if (isPasswordRequiredError(err)) {
        await new Promise<void>(resolve => {
          finishPasswordRequest = resolve
          openPasswordPrompt(path)
        })
        return
      }

      toastStore.toastError(getOpenErrorMessage(err))
      console.error('[page] Open by path failed:', path, err)
    }
  }

  const openQueue = createOpenQueue(
    openDocumentByPath,
    () => canOpenDocuments && !shellStore.hasModal && !closeInProgress && !pageEditorOpen
  )

  $effect(() => {
    if (canOpenDocuments && !hasModal && !closeInProgress && !pageEditorOpen)
      queueMicrotask(() => openQueue.resume())
  })

  function enqueuePaths(paths: readonly string[]): void {
    if (paths.some(path => !/\.pdf$/i.test(path))) toastStore.toast(t('errors.notAPdf'), 'warning')
    openQueue.enqueue(paths)
  }

  async function submitPassword(password: string): Promise<void> {
    const prompt = passwordPrompt
    if (!prompt || isPasswordSubmitting) return

    isPasswordSubmitting = true

    try {
      await documentStore.openDocumentByPath(prompt.path, password)
      closePasswordPrompt()
    } catch (err) {
      if (isPasswordRequiredError(err)) {
        passwordPrompt = {
          ...prompt,
          errorMessage: t('errors.wrongPassword'),
        }
        return
      }

      closePasswordPrompt()
      toastStore.toastError(getOpenErrorMessage(err))
      console.error('[page] Password-protected open failed:', prompt.path, err)
    } finally {
      isPasswordSubmitting = false
    }
  }

  function reportDocumentCloseError(err: unknown): void {
    console.error('[page] Failed to close document:', err)
    toastStore.toastError(toErrorMessage(err))
  }

  function hasSaveInProgress(docId?: string): boolean {
    if (saveDialogOpen || isSaving || formStore.isSaving) return true
    if (docId) return documentStore.isSavingDocument(docId)
    return openDocuments.some(doc => documentStore.isSavingDocument(doc.docId))
  }

  function confirmFormClose(doc: OpenDocument): Promise<boolean> {
    return new Promise(finish => {
      formClosePrompt = {
        docId: doc.docId,
        fileName: doc.fileName || doc.title,
        protectedSource: doc.hasDigitalSignatures,
        finish,
      }
    })
  }

  function finishFormClose(approved: boolean): void {
    const finish = formClosePrompt?.finish
    formClosePrompt = null
    formCloseError = null
    finish?.(approved)
  }

  async function saveBeforeFormClose(): Promise<void> {
    const prompt = formClosePrompt
    if (!prompt || isFormCloseSaving) return
    const { docId, fileName } = prompt
    isFormCloseSaving = true
    formCloseError = null
    try {
      const result = await formStore.saveFilledCopyWithDialog(docId, () =>
        saveDialog({
          defaultPath: `${fileName.replace(/\.pdf$/i, '')}-filled.pdf`,
          filters: [{ name: t('dialog.pdfDocuments'), extensions: ['pdf'] }],
        })
      )
      if (destroyed || result === 'cancelled') return
      if (result === 'stale' || formStore.isDirtyForDocument(docId)) {
        formCloseError = t('forms.saveStale')
        return
      }
      toastStore.toastSuccess(t('forms.saveSuccess'))
      finishFormClose(true)
    } catch (error) {
      if (prompt.protectedSource) formCloseError = t('signedCopy.failed')
      else {
        console.error('[page] Failed to save form before closing:', error)
        formCloseError = `${t('errors.saveFailed')} ${toErrorMessage(error)}`
      }
    } finally {
      isFormCloseSaving = false
    }
  }

  async function closeDocumentFromUi(docId = documentStore.activeDocId): Promise<void> {
    if (!docId || closeInProgress || showPageReorder || hasSaveInProgress(docId)) return
    const doc = documentStore.documents.get(docId)
    if (!doc) return

    const opener = beginClose()
    try {
      if (formStore.isDirtyForDocument(docId) && !(await confirmFormClose(doc))) return
      if (destroyed || !documentStore.documents.has(docId) || hasSaveInProgress(docId)) return
      await documentStore.closeDocument(docId)
    } catch (err) {
      reportDocumentCloseError(err)
    } finally {
      endClose(opener)
    }
  }

  async function closeWindowFromUi(): Promise<void> {
    if (windowCloseInProgress) return
    if (pageEditorOpen) {
      // Keep native quit from bypassing the editor's draft and save guards.
      window.dispatchEvent(new Event('900pdf:close-page-editor'))
      await cancelNativeClose()
      return
    }
    if (closeInProgress || showPageReorder || hasSaveInProgress()) {
      await cancelNativeClose()
      return
    }
    windowCloseInProgress = true
    const opener = beginClose()
    let exitConfirmed = false
    try {
      // Keep every draft available if the user later cancels the window close.
      const approved = new Set<string>()
      while (!destroyed) {
        const dirty = openDocuments.find(
          doc => formStore.isDirtyForDocument(doc.docId) && !approved.has(doc.docId)
        )
        if (!dirty) break
        if (!(await confirmFormClose(dirty))) return
        approved.add(dirty.docId)
      }
      if (destroyed || hasSaveInProgress()) return
      await emit('desktop-close-confirmed')
      exitConfirmed = true
    } catch (error) {
      reportDocumentCloseError(error)
    } finally {
      if (!exitConfirmed) {
        await cancelNativeClose()
        windowCloseInProgress = false
        endClose(opener)
      }
    }
  }

  async function cancelNativeClose(): Promise<void> {
    try {
      await emit('desktop-close-cancelled')
    } catch (error) {
      reportDocumentCloseError(error)
    }
  }

  function beginClose(): HTMLElement | null {
    closeInProgress = true
    const focused = document.activeElement
    if (!(focused instanceof HTMLElement)) return null
    focused.blur()
    return focused
  }

  function endClose(opener: HTMLElement | null): void {
    closeInProgress = false
    void tick().then(() => {
      if (!closeInProgress && opener?.isConnected) opener.focus()
    })
  }

  async function handleOpenFile(): Promise<void> {
    if (documentStore.isOpening) return
    try {
      const selected = await openDialog({
        multiple: false,
        filters: [{ name: t('dialog.pdfDocuments'), extensions: ['pdf'] }],
      })
      if (!selected || typeof selected !== 'string') return

      enqueuePaths([selected])
    } catch (err) {
      toastStore.toastError(getOpenErrorMessage(err))
      console.error('[page] Open dialog failed:', err)
    }
  }

  async function installDesktopOpenHandlers(): Promise<void> {
    if (!isTauri()) return
    const registered: Array<() => void> = []
    try {
      const pathsUnlisten = await listen<string[]>('desktop-open-paths', event =>
        enqueuePaths(event.payload)
      )
      registered.push(pathsUnlisten)
      const wakeUnlisten = await listen('desktop-open-available', () => {
        void emit('desktop-open-drain')
      })
      registered.push(wakeUnlisten)
      const dropUnlisten = await getCurrentWebview().onDragDropEvent(event => {
        // MergeSplit owns native drops while its merge modal is open.
        if (shellStore.activeModal === 'merge') return
        if (event.payload.type === 'enter' || event.payload.type === 'over') {
          isDragOver = true
          shellStore.isDragOver = true
        } else {
          isDragOver = false
          shellStore.isDragOver = false
          if (event.payload.type === 'drop') enqueuePaths(event.payload.paths)
        }
      })
      registered.push(dropUnlisten)
      if (destroyed) {
        registered.forEach(unlisten => unlisten())
        return
      }
      cleanupFns.push(...registered)
      await emit('desktop-open-drain')
    } catch (error) {
      registered.forEach(unlisten => unlisten())
      console.error('[page] Native desktop opening unavailable:', error)
    }
  }

  async function installDesktopCloseHandlers(): Promise<boolean> {
    if (!isTauri()) return true
    const registered: Array<() => void> = []
    let listenersInstalled = false
    try {
      registered.push(await listen('desktop-close-requested', () => void closeWindowFromUi()))
      registered.push(
        await listen('desktop-close-tab-requested', () => {
          if (hasModal || toolbarDialogOpen()) return
          if (hasDocument) void closeDocumentFromUi()
          else void closeWindowFromUi()
        })
      )
      if (destroyed) {
        registered.forEach(unlisten => unlisten())
        return false
      }
      cleanupFns.push(...registered)
      listenersInstalled = true
      await emit('desktop-close-guard-ready')
      return !destroyed
    } catch (error) {
      // The ready event may have reached native code before its reply failed.
      if (!listenersInstalled) registered.forEach(unlisten => unlisten())
      console.error('[page] Native desktop close guard unavailable:', error)
      return false
    }
  }

  function handleCloseShortcut(event: KeyboardEvent): void {
    if (closeInProgress && !formClosePrompt) {
      event.preventDefault()
      return
    }
    if (event.defaultPrevented || !hasDocument || !matchesShortcut(event, 'w', { ctrl: true }))
      return
    // Close must work while focus is in a form control, before its key handlers run.
    event.preventDefault()
    if (!hasModal && !toolbarDialogOpen()) void closeDocumentFromUi()
  }

  function toolbarDialogOpen(): boolean {
    // Toolbar dialogs live outside the shell modal store. Capture-phase close
    // shortcuts and native tab requests can arrive before their key handlers.
    return !!document.querySelector('[role="dialog"][aria-modal="true"], dialog[open]')
  }

  function canApplyAnnotationHistory(command: AnnotationHistoryCommand): boolean {
    const available = command === 'undo' ? canUndoAnnotation : canRedoAnnotation
    return available && !toolbarDialogOpen()
  }

  async function applyAnnotationHistory(command: AnnotationHistoryCommand): Promise<void> {
    if (!canApplyAnnotationHistory(command)) return

    const docId = activeDocId
    try {
      await annotationStore[command]()
    } catch {
      if (!destroyed && activeDocId === docId) {
        toastStore.toastError(t('annotations.historyFailed'))
      }
    }
  }

  function handleKeyDown(event: KeyboardEvent): void {
    if (event.defaultPrevented || closeInProgress) return

    if (event.key === 'Escape') {
      if (hasModal) {
        event.preventDefault()
        if (activeModal === 'password') {
          if (!isPasswordSubmitting) closePasswordPrompt()
        } else {
          shellStore.closeModal()
        }
        return
      } else if (searchOpen) {
        event.preventDefault()
        searchStore.closeSearch()
        return
      }
    }
    const historyCommand = getAnnotationHistoryShortcut(event)
    if (historyCommand && canApplyAnnotationHistory(historyCommand)) {
      event.preventDefault()
      void applyAnnotationHistory(historyCommand)
      return
    }

    shortcutStore.handleKeyDown(event)
  }

  function getSettingsStartupErrorMessage(err: unknown): string {
    return err instanceof Error ? err.message : t('errors.unknown')
  }

  async function initializeSettings(): Promise<void> {
    try {
      await settingsStore.init()
    } catch (err) {
      console.error('[page] Settings initialization failed:', err)
      toastStore.toastError(getSettingsStartupErrorMessage(err))
    }
  }

  onMount(async () => {
    // The shell is mounted; later runtime errors must not replace its tabs.
    ;(
      window as Window & { __NINEHUNDREDPDF_FRONTEND_READY__?: boolean }
    ).__NINEHUNDREDPDF_FRONTEND_READY__ = true
    // Initialize form state before the first document opens.
    ensureDefaultFormStore()
    // Let paths queue until desktop startup has determined whether forms can be edited.
    void installDesktopCloseHandlers().then(ready => {
      if (!destroyed) closeGuardStatus = ready ? 'ready' : 'unavailable'
    })
    void installDesktopOpenHandlers()
    await initializeSettings()
    if (destroyed) return

    try {
      await documentStore.loadRecentFiles()
    } catch (err) {
      console.error('[page] Failed to load recent files:', err)
    }

    cleanupFns.push(
      ...registerAppShellShortcuts({
        t,
        hasDocument: () => hasDocument,
        register: shortcut => shortcutStore.register(shortcut),
        openFile: handleOpenFile,
        saveFile: handleSave,
        closeDocument: () => closeDocumentFromUi(),
        openSearch: () => {
          searchStore.openSearch()
        },
        zoomIn: () => documentStore.zoomIn(),
        zoomOut: () => documentStore.zoomOut(),
        setActualSize: () => documentStore.setZoom(1.0),
        previousPage: () => documentStore.prevPage(),
        nextPage: () => documentStore.nextPage(),
        firstPage: () => documentStore.firstPage(),
        lastPage: () => documentStore.lastPage(),
      })
    )

    // We use `document` (not the app element) so keydowns in Tauri's webview
    // always bubble to us, even when focus is on a child component.
    document.addEventListener('keydown', handleCloseShortcut, { capture: true })
    document.addEventListener('keydown', handleKeyDown, { capture: false })
    cleanupFns.push(() => {
      document.removeEventListener('keydown', handleCloseShortcut, { capture: true })
      document.removeEventListener('keydown', handleKeyDown)
    })

    // Without this the browser would navigate to a blob: URL when files are
    // dropped onto non-drop-zone areas.
    function blockBrowserDrop(e: DragEvent) {
      if (!(e.currentTarget instanceof HTMLElement)) {
        e.preventDefault()
      }
    }
    document.addEventListener('dragover', blockBrowserDrop)
    document.addEventListener('drop', blockBrowserDrop)
    cleanupFns.push(() => {
      document.removeEventListener('dragover', blockBrowserDrop)
      document.removeEventListener('drop', blockBrowserDrop)
    })
  })

  onDestroy(() => {
    destroyed = true
    signedSave?.dispose()
    finishFormClose(false)
    if (passwordPrompt) closePasswordPrompt()
    openQueue.dispose()
    for (const fn of cleanupFns) {
      fn()
    }
    cleanupFns = []
  })
</script>

<div
  class="app-shell"
  aria-busy={shellStore.isLoading}
  inert={closeInProgress}
  data-drag-over={isDragOver ? '' : undefined}
  data-read-only-forms={canEditForms ? undefined : ''}
  role="application"
  aria-label={t('app.name')}
>
  <header class="app-toolbar-region">
    <Toolbar
      onOpenFile={handleOpenFile}
      onSaveFile={handleSave}
      onCloseFile={() => void closeDocumentFromUi()}
      canEditPage={closeGuardStatus === 'ready'}
      onPageEditorChange={open => (pageEditorOpen = open)}
      annotationHistory={{
        canUndo: canUndoAnnotation,
        canRedo: canRedoAnnotation,
        busy: annotationHistoryBusy,
        apply: applyAnnotationHistory,
      }}
    />
    {#if documentStore.activeDocument?.hasDigitalSignatures}
      <div class="signed-notice" role="status">
        <strong>{t('signedCopy.indicator')}</strong>
        {t('signedCopy.warning')}
      </div>
    {/if}
    {#if closeGuardStatus === 'unavailable'}
      <p class="form-editing-unavailable" role="alert">{t('forms.closeGuardUnavailable')}</p>
    {/if}
  </header>

  {#if openDocuments.length > 1}
    <nav class="app-document-tabs-region" aria-label={t('accessibility.documentPanels')}>
      <div class="document-tabs" role="tablist">
        {#each openDocuments as doc (doc.docId)}
          {@const dirty = doc.isDirty || formStore.isDirtyForDocument(doc.docId)}
          <div class="document-tab" class:active={doc.docId === activeDocId} class:dirty>
            <button
              class="document-tab__select"
              role="tab"
              aria-selected={doc.docId === activeDocId}
              title={doc.filePath}
              onclick={() => documentStore.setActiveDocument(doc.docId)}
            >
              <span class="document-tab__title">{doc.fileName || doc.title}</span>
              {#if dirty}
                <span class="document-tab__dirty" aria-hidden="true">•</span>
              {/if}
            </button>
            <button
              class="document-tab__close"
              aria-label="{t('actions.close')} {doc.fileName || doc.title}"
              onclick={event => {
                event.stopPropagation()
                void closeDocumentFromUi(doc.docId)
              }}
            >
              ×
            </button>
          </div>
        {/each}
      </div>
    </nav>
  {/if}

  <div class="app-body">
    <aside
      class="app-sidebar-region"
      aria-label={t('accessibility.sidebarNavigation')}
      aria-hidden={!shellStore.sidebarOpen}
      inert={!shellStore.sidebarOpen ? true : undefined}
    >
      <Sidebar
        open={shellStore.sidebarOpen}
        activeTab={activeSidebarTab}
        docId={documentStore.activeDocument?.docId ?? null}
        pageCount={documentStore.pageCount}
        currentPage={documentStore.currentPage}
        onTabChange={tab => {
          if (tab !== 'forms' || canEditForms) shellStore.setSidebarTab(tab)
        }}
        onPageClick={page => documentStore.setPage(page)}
      />
    </aside>

    <main
      class="app-viewer-region"
      aria-label={hasDocument ? t('accessibility.documentViewer') : t('welcome.title')}
    >
      {#if hasDocument}
        <Viewer readOnlyForms={!canEditForms} />
      {:else}
        <WelcomeScreen onOpenFile={handleOpenFile} onOpenPath={path => enqueuePaths([path])} />
      {/if}
    </main>
  </div>

  {#if isDragOver}
    <div class="app-drop-overlay" aria-hidden="true" aria-label={t('app.dropFilesHere')}>
      <div class="app-drop-overlay__inner">
        <svg
          class="app-drop-overlay__icon"
          viewBox="0 0 48 48"
          fill="none"
          stroke="currentColor"
          stroke-width="2"
          stroke-linecap="round"
          stroke-linejoin="round"
          aria-hidden="true"
          width="64"
          height="64"
        >
          <circle cx="24" cy="24" r="20" stroke-opacity="0.4" />
          <path d="M24 14v14M17 22l7 7 7-7" />
          <path d="M16 35h16" stroke-opacity="0.6" />
        </svg>
        <p class="app-drop-overlay__label">{t('app.dropFilesHere')}</p>
        <p class="app-drop-overlay__sublabel">{t('app.dropPdfOnly')}</p>
      </div>
    </div>
  {/if}

  {#if showMergeSplit}
    <MergeSplit
      mode={activeModal === 'merge' ? 'merge' : 'split'}
      onClose={() => shellStore.closeModal()}
    />
  {/if}

  {#if showPageReorder && documentStore.activeDocument}
    {#key documentStore.activeDocument.docId}
      <PageReorder
        docId={documentStore.activeDocument.docId}
        pageCount={documentStore.activeDocument.pageCount}
        onClose={() => shellStore.closeModal()}
      />
    {/key}
  {/if}

  {#if showBatchQueue}
    <BatchQueue onClose={() => shellStore.closeModal()} />
  {/if}

  {#if passwordPrompt}
    <PasswordPrompt
      fileName={passwordPrompt.fileName}
      errorMessage={passwordPrompt.errorMessage}
      isSubmitting={isPasswordSubmitting}
      onCancel={closePasswordPrompt}
      onSubmit={submitPassword}
    />
  {/if}

  {#if shellStore.isLoading}
    <div
      class="app-progress-bar"
      role="progressbar"
      aria-valuemin={0}
      aria-valuemax={100}
      aria-label={t('app.loading')}
      aria-live="polite"
    ></div>
  {/if}
</div>

{#if signedSave}
  <SignedCopyConfirm onConfirm={confirmSignedSave} onCancel={cancelSignedSave} />
{/if}

{#if formClosePrompt}
  {#key formClosePrompt.docId}
    <FormClosePrompt
      fileName={formClosePrompt.fileName}
      protectedSource={formClosePrompt.protectedSource}
      error={formCloseError}
      saving={isFormCloseSaving}
      onCancel={() => finishFormClose(false)}
      onDiscard={() => finishFormClose(true)}
      onSave={() => void saveBeforeFormClose()}
    />
  {/key}
{/if}

<style>
  .signed-notice {
    padding: var(--space-2) var(--space-3);
    border-inline-start: 4px solid var(--text-accent);
    background: var(--surface-secondary);
    color: var(--text-primary);
    font-size: var(--text-sm);
  }

  .app-shell {
    display: grid;
    grid-template-rows: auto auto 1fr;
    grid-template-columns: 1fr;
    width: 100%;
    height: 100vh;
    min-width: 800px;
    overflow: hidden;
    background-color: var(--surface-0);
    color: var(--text-primary);
    position: relative; /* stacking context for modals and overlays */

    --drag-over: 0;
  }

  .app-shell[inert] {
    pointer-events: none;
  }

  .app-shell[data-drag-over] {
    --drag-over: 1;
  }

  .app-toolbar-region {
    grid-row: 1;
    grid-column: 1;
    z-index: var(--z-toolbar, 100);
  }

  .form-editing-unavailable {
    margin: 0;
    padding: var(--space-2) var(--space-4);
    border-bottom: 1px solid var(--border-default);
    background: var(--surface-1);
    color: var(--text-primary);
    font-size: var(--text-sm);
  }

  .app-shell[data-read-only-forms] :global(#sidebar-tab-forms) {
    display: none;
  }

  .app-document-tabs-region {
    grid-row: 2;
    grid-column: 1;
    z-index: var(--z-toolbar, 100);
    background-color: var(--surface-0);
    border-bottom: 1px solid var(--border-subtle, rgba(0, 0, 0, 0.08));
    overflow: hidden;
  }

  .document-tabs {
    display: flex;
    align-items: stretch;
    gap: var(--space-1, 4px);
    min-height: 34px;
    padding: var(--space-1, 4px) var(--space-2, 8px) 0;
    overflow-x: auto;
    overflow-y: hidden;
    scrollbar-width: thin;
  }

  .document-tab {
    display: inline-flex;
    align-items: stretch;
    min-width: 140px;
    max-width: 240px;
    height: 30px;
    border: 1px solid var(--border-subtle, rgba(0, 0, 0, 0.08));
    border-bottom: none;
    border-radius: var(--radius-sm, 4px) var(--radius-sm, 4px) 0 0;
    background-color: var(--surface-1);
    color: var(--text-secondary);
    overflow: hidden;
  }

  .document-tab.active {
    background-color: var(--surface-0);
    color: var(--text-primary);
    border-color: var(--border-default, rgba(0, 0, 0, 0.16));
  }

  .document-tab__select,
  .document-tab__close {
    border: 0;
    background: transparent;
    color: inherit;
    font: inherit;
  }

  .document-tab__select {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1, 4px);
    min-width: 0;
    flex: 1;
    padding: 0 var(--space-2, 8px);
    cursor: pointer;
  }

  .document-tab__title {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--text-sm, 0.875rem);
  }

  .document-tab__dirty {
    color: var(--color-primary, #20808d);
    font-size: var(--text-lg, 1rem);
    line-height: 1;
  }

  .document-tab__close {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    width: 28px;
    flex: 0 0 28px;
    cursor: pointer;
    font-size: 16px;
    line-height: 1;
  }

  .document-tab__select:hover,
  .document-tab__close:hover {
    background-color: var(--surface-hover, rgba(0, 0, 0, 0.05));
  }

  .app-body {
    grid-row: 3;
    grid-column: 1;
    display: flex;
    flex-direction: row;
    overflow: hidden;
    height: 100%;
  }

  .app-sidebar-region {
    /* Width is controlled by the Sidebar component itself via CSS variable
       driven by settingsStore.sidebarWidth. Here we just hide/show. */
    flex-shrink: 0;
    overflow: hidden;
    height: 100%;

    /* Animate open/close with a width transition driven by the Sidebar internals.
       The sidebar component sets its own --sidebar-width custom property. */
    transition: width var(--duration-200, 200ms) var(--ease-out, ease-out);
  }

  /* When aria-hidden, collapse the sidebar to zero width so the viewer
     expands to fill the space. The Sidebar component's own transition
     handles the animation. */
  .app-sidebar-region[aria-hidden='true'] {
    width: 0 !important;
    /* Pointer events are already blocked by `inert` */
  }

  .app-viewer-region {
    flex: 1;
    min-width: 0; /* allow flex child to shrink below content width */
    height: 100%;
    position: relative; /* stacking context for the search overlay */
    overflow: hidden;
    background-color: var(--surface-1);
  }

  .app-drop-overlay {
    position: fixed;
    inset: 0;
    z-index: var(--z-drop-overlay, 500);
    background-color: color-mix(in srgb, var(--color-primary, #20808d) 12%, transparent);
    backdrop-filter: blur(2px);
    display: flex;
    align-items: center;
    justify-content: center;
    pointer-events: none; /* Pointer events pass through to the drop handler */
  }

  .app-drop-overlay__inner {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-3, 12px);
    padding: var(--space-8, 32px) var(--space-10, 40px);
    background-color: var(--surface-0);
    border: 2px dashed var(--color-primary, #20808d);
    border-radius: var(--radius-xl, 16px);
    color: var(--color-primary, #20808d);
    box-shadow: var(--shadow-lg, 0 8px 24px rgba(0, 0, 0, 0.15));
  }

  .app-drop-overlay__icon {
    color: var(--color-primary, #20808d);
    opacity: 0.85;
    animation: drop-bounce 1s ease-in-out infinite alternate;
  }

  @keyframes drop-bounce {
    from {
      transform: translateY(-4px);
    }
    to {
      transform: translateY(4px);
    }
  }

  .app-drop-overlay__label {
    font-size: var(--text-lg, 1.125rem);
    font-weight: 600;
    margin: 0;
    color: var(--text-primary);
  }

  .app-drop-overlay__sublabel {
    font-size: var(--text-sm, 0.875rem);
    margin: 0;
    color: var(--text-secondary);
  }

  /*
   * 3px indeterminate progress bar at the very top of the viewport.
   * Uses an animated gradient sweep to indicate background activity without
   * blocking the UI or showing a percentage (which we don't know).
   */

  .app-progress-bar {
    position: fixed;
    top: 0;
    left: 0;
    right: 0;
    height: 3px;
    z-index: var(--z-progress, 600);
    background: linear-gradient(
      90deg,
      transparent 0%,
      var(--color-primary, #20808d) 40%,
      var(--color-primary-light, #2a9aaa) 60%,
      transparent 100%
    );
    background-size: 200% 100%;
    animation: progress-sweep 1.4s ease-in-out infinite;
    pointer-events: none;
  }

  @keyframes progress-sweep {
    0% {
      background-position: 200% 0;
    }
    100% {
      background-position: -200% 0;
    }
  }

  /*
   * The app targets 800px minimum width (Tauri window min-width constraint).
   * Below 1024px we auto-collapse the sidebar to give the viewer more room.
   * This is a progressive enhancement — the sidebar is still accessible via
   * the toolbar toggle button.
   */
  @media (max-width: 1024px) {
    .app-sidebar-region {
      transition: none;
    }
  }

  /*
   * The app-shell itself is not focusable, but it contains the focus trap
   * for modal dialogs. Ensure the focus ring is visible inside modals and
   * not clipped by overflow:hidden on parent containers.
   */
  :global(.app-modal-backdrop :focus-visible) {
    outline: 2px solid var(--color-primary, #20808d);
    outline-offset: 2px;
  }

  /*
   * While dragging a file over the window, prevent accidental text selection
   * which can look jarring. The overlay blocks pointer events anyway, but
   * this CSS reinforces the intent.
   */
  .app-shell[data-drag-over] * {
    user-select: none;
    -webkit-user-select: none;
  }
</style>
