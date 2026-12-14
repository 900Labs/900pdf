<script lang="ts">
  import { onMount } from 'svelte'
  import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog'
  import { t, type TranslationKey } from '$lib/i18n/index.js'
  import { annotationStore, documentStore, formStore } from '$lib/stores/app.js'
  import { settingsStore } from '$lib/stores/settings/index.js'
  import { presentUiOperationError, toastStore, type SidebarTab } from '$lib/stores/ui/index.js'
  import {
    comparePdfs,
    getOutline,
    inspectPageBoxes,
    inspectPdfAccessibility,
    inspectPdfTagTree,
    measurePdfGeometry,
  } from '$lib/api/pdf/index.js'
  import { addBookmark, getBookmarks, deleteBookmark } from '$lib/api/bookmarks/index.js'
  import type { AnnotationStatus, AnnotationType } from '$lib/api/annotations/index.js'
  import type {
    OutlineEntry,
    PdfAccessibilityIssueSeverity,
    PdfAccessibilityReport,
    PdfMeasurementKind,
    PdfMeasurementResult,
    PdfPageBox,
    PdfPageBoxInspection,
    PdfTagTreeInspection,
    PdfTagTreeNode,
  } from '$lib/api/pdf/index.js'
  import type { Bookmark } from '$lib/api/bookmarks/index.js'
  import { formatDate } from '$lib/utils/format/formatting.js'
  import { clamp } from '$lib/utils/core/numbers.js'
  import { safeHexColor } from '$lib/utils/color/index.js'
  import Thumbnails from './sidebar/Thumbnails.svelte'
  import {
    createSidebarRequestGate,
    flattenOutline,
    groupAnnotationsByPage,
  } from './sidebar/data.js'

  // ── Props ───────────────────────────────────────────────────────────────────
  interface Props {
    open: boolean
    activeTab: SidebarTab
    docId: string | null
    pageCount: number
    currentPage: number
    onTabChange: (tab: SidebarTab) => void
    onPageClick: (page: number) => void
  }

  const { open, activeTab, docId, pageCount, currentPage, onTabChange, onPageClick }: Props =
    $props()

  // ── Tab definitions ─────────────────────────────────────────────────────────

  const TABS: Array<{ id: SidebarTab; label: TranslationKey; shortLabel: TranslationKey }> = [
    { id: 'thumbnails', label: 'sidebar.thumbnailsTab', shortLabel: 'sidebar.thumbnailsTab' },
    { id: 'outline', label: 'sidebar.outlineTab', shortLabel: 'sidebar.outlineTab' },
    { id: 'bookmarks', label: 'sidebar.bookmarksTab', shortLabel: 'sidebar.bookmarksTab' },
    { id: 'forms', label: 'sidebar.formsTab', shortLabel: 'sidebar.formsTab' },
    { id: 'annotations', label: 'sidebar.annotationsTab', shortLabel: 'sidebar.annotationsTab' },
    {
      id: 'accessibility',
      label: 'sidebar.accessibilityTab',
      shortLabel: 'sidebar.accessibilityTab',
    },
  ]

  const SIDEBAR_MIN_WIDTH = 300
  const SIDEBAR_DEFAULT_WIDTH = 320
  const SIDEBAR_MAX_WIDTH = 560

  function normalizeSidebarWidth(width: number): number {
    return clamp(
      width < SIDEBAR_MIN_WIDTH ? SIDEBAR_DEFAULT_WIDTH : width,
      SIDEBAR_MIN_WIDTH,
      SIDEBAR_MAX_WIDTH
    )
  }

  // ── Resize handle logic ─────────────────────────────────────────────────────

  let sidebarWidth = $state<number>(normalizeSidebarWidth(settingsStore.sidebarWidth))
  let isResizing = $state<boolean>(false)
  let resizeStartX = 0
  let resizeStartWidth = 0
  let sidebarEl: HTMLElement | null = null

  function startResize(e: MouseEvent): void {
    isResizing = true
    resizeStartX = e.clientX
    resizeStartWidth = sidebarWidth
    e.preventDefault()
  }

  function onMouseMove(e: MouseEvent): void {
    if (!isResizing) return
    const delta = e.clientX - resizeStartX
    sidebarWidth = clamp(resizeStartWidth + delta, SIDEBAR_MIN_WIDTH, SIDEBAR_MAX_WIDTH)
  }

  function onMouseUp(): void {
    if (!isResizing) return
    isResizing = false
    // Persist the new width
    settingsStore.setSidebarWidth(sidebarWidth)
  }

  onMount(() => {
    document.addEventListener('mousemove', onMouseMove)
    document.addEventListener('mouseup', onMouseUp)
    return () => {
      document.removeEventListener('mousemove', onMouseMove)
      document.removeEventListener('mouseup', onMouseUp)
    }
  })

  $effect(() => {
    if (!isResizing) {
      sidebarWidth = normalizeSidebarWidth(settingsStore.sidebarWidth)
    }
  })

  let annotationPageFilter = $state<string>('all')
  let annotationTypeFilter = $state<'all' | AnnotationType>('all')
  let annotationStatusFilter = $state<'all' | AnnotationStatus>('all')
  let replyDrafts = $state<Record<string, string>>({})
  let isTransferringAnnotationFile = $state(false)
  const annotationFileActionsDisabled = $derived(
    isTransferringAnnotationFile ||
      annotationStore.isReplayingHistory ||
      annotationStore.currentDocId !== docId
  )
  let isComparing = $state<boolean>(false)
  const filteredAnnotationsByPage = $derived(
    groupAnnotationsByPage(
      docId,
      annotationStore.items.filter(annotation => {
        const pageMatches =
          annotationPageFilter === 'all' ||
          annotation.pageIndex === Math.max(Number(annotationPageFilter) - 1, 0)
        const typeMatches =
          annotationTypeFilter === 'all' || annotation.annotationType === annotationTypeFilter
        const statusMatches =
          annotationStatusFilter === 'all' || annotation.status === annotationStatusFilter
        return pageMatches && typeMatches && statusMatches
      })
    )
  )

  // ── Outline and bookmarks data ─────────────────────────────────────────────

  let outline = $state<OutlineEntry[]>([])
  let bookmarks = $state<Bookmark[]>([])
  let outlineLoading = $state<boolean>(false)
  let bookmarksLoading = $state<boolean>(false)
  let accessibilityReport = $state<PdfAccessibilityReport | null>(null)
  let tagTreeInspection = $state<PdfTagTreeInspection | null>(null)
  let pageBoxInspection = $state<PdfPageBoxInspection | null>(null)
  let accessibilityLoading = $state<boolean>(false)
  let pageBoxesLoading = $state<boolean>(false)
  let measuringGeometry = $state<boolean>(false)
  let measurementKind = $state<PdfMeasurementKind>('distance')
  let measurementPointsInput = $state<string>('0,0 72,0')
  let measurementResult = $state<PdfMeasurementResult | null>(null)

  const outlineRequests = createSidebarRequestGate()
  const bookmarksRequests = createSidebarRequestGate()
  const accessibilityRequests = createSidebarRequestGate()
  const pageBoxRequests = createSidebarRequestGate()
  const tagTreeRows = $derived(flattenTagTree(tagTreeInspection?.root ?? null))
  const currentAccessibilityPage = $derived(
    accessibilityReport?.pages.find(page => page.pageIndex === Math.max(currentPage - 1, 0)) ?? null
  )
  const UNTITLED_KEY: TranslationKey = 'sidebar.untitled'
  const BOOKMARK_KEY: TranslationKey = 'sidebar.bookmark'
  const ANNOTATION_TYPE_KEYS: Record<AnnotationType, TranslationKey> = {
    Highlight: 'annotations.highlight',
    Underline: 'annotations.underline',
    Strikethrough: 'annotations.strikethrough',
    FreehandDraw: 'annotations.freehand',
    TextNote: 'annotations.textNote',
    Rectangle: 'annotations.rectangle',
    Circle: 'annotations.circle',
    Arrow: 'annotations.arrow',
    Stamp: 'annotations.stamp',
    Redaction: 'annotations.redaction',
  }
  const ANNOTATION_STATUSES: AnnotationStatus[] = ['open', 'resolved', 'accepted', 'rejected']
  const ANNOTATION_STATUS_KEYS: Record<AnnotationStatus, TranslationKey> = {
    open: 'annotations.statusOpen',
    resolved: 'annotations.statusResolved',
    accepted: 'annotations.statusAccepted',
    rejected: 'annotations.statusRejected',
  }
  const ANNOTATION_FILE_ACTIONS = [
    { direction: 'export', format: 'review', label: 'annotations.exportReviewPackage' },
    { direction: 'import', format: 'review', label: 'annotations.importReviewPackage' },
    { direction: 'export', format: 'annotations', label: 'annotations.exportAnnotations' },
    { direction: 'import', format: 'annotations', label: 'annotations.importAnnotations' },
    { direction: 'export', format: 'csv', label: 'annotations.exportReviewCsv' },
  ] as const

  function fallbackTitle(title: string | null | undefined): string {
    return title?.trim() || t(UNTITLED_KEY)
  }

  function annotationTypeLabel(annotationType: AnnotationType): string {
    return t(ANNOTATION_TYPE_KEYS[annotationType])
  }

  function annotationStatusLabel(status: AnnotationStatus): string {
    return t(ANNOTATION_STATUS_KEYS[status])
  }

  function stopAnnotationControlKeydown(event: KeyboardEvent): void {
    event.stopPropagation()
  }

  function fieldInputType(label: string): 'date' | 'text' {
    return /\b(date|dob|birth)\b/i.test(label) ? 'date' : 'text'
  }

  async function handleSaveFilledForm(): Promise<void> {
    if (!docId) return

    try {
      const outcome = await formStore.saveFilledCopyWithDialog(
        docId,
        () =>
          saveDialog({
            defaultPath: 'filled-form.pdf',
            filters: [{ name: 'PDF Document', extensions: ['pdf'] }],
          }),
        { requireActive: true }
      )
      if (outcome === 'saved') toastStore.toastSuccess(t('forms.saveSuccess'))
      if (outcome === 'stale') toastStore.toastError(t('forms.saveStale'))
    } catch (error) {
      presentSidebarError(error, '[Sidebar] Failed to save filled form', 'errors.saveFailed')
    }
  }

  function presentSidebarError(
    error: unknown,
    logPrefix: string,
    fallbackKey: TranslationKey
  ): void {
    presentUiOperationError(error, {
      t,
      toastError: message => toastStore.toastError(message),
      logPrefix,
      fallbackKey,
    })
  }

  const flattenedOutline = $derived(flattenOutline(outline))

  async function loadOutline(targetDocId: string): Promise<void> {
    const requestId = outlineRequests.next()
    outlineLoading = true
    try {
      const entries = await getOutline(targetDocId)
      if (!outlineRequests.isLatest(requestId) || docId !== targetDocId) return
      outline = entries
    } catch (error) {
      if (!outlineRequests.isLatest(requestId)) return
      outline = []
      presentSidebarError(error, '[Sidebar] Failed to load outline', 'errors.loadOutlineFailed')
    } finally {
      if (outlineRequests.isLatest(requestId)) {
        outlineLoading = false
      }
    }
  }

  async function loadBookmarks(targetDocId: string): Promise<void> {
    const requestId = bookmarksRequests.next()
    bookmarksLoading = true
    try {
      const entries = await getBookmarks(targetDocId)
      if (!bookmarksRequests.isLatest(requestId) || docId !== targetDocId) return
      bookmarks = entries
    } catch (error) {
      if (!bookmarksRequests.isLatest(requestId)) return
      bookmarks = []
      presentSidebarError(error, '[Sidebar] Failed to load bookmarks', 'errors.loadBookmarksFailed')
    } finally {
      if (bookmarksRequests.isLatest(requestId)) {
        bookmarksLoading = false
      }
    }
  }

  async function loadAccessibilityInspection(targetDocId: string): Promise<void> {
    const requestId = accessibilityRequests.next()
    accessibilityLoading = true
    try {
      const [report, tagTree] = await Promise.all([
        inspectPdfAccessibility(targetDocId),
        inspectPdfTagTree(targetDocId),
      ])
      if (!accessibilityRequests.isLatest(requestId) || docId !== targetDocId) return
      accessibilityReport = report
      tagTreeInspection = tagTree
    } catch (error) {
      if (!accessibilityRequests.isLatest(requestId)) return
      accessibilityReport = null
      tagTreeInspection = null
      presentSidebarError(error, '[Sidebar] Failed to inspect accessibility', 'errors.invalidInput')
    } finally {
      if (accessibilityRequests.isLatest(requestId)) {
        accessibilityLoading = false
      }
    }
  }

  async function loadPageBoxInspection(targetDocId: string, pageIndex: number): Promise<void> {
    const requestId = pageBoxRequests.next()
    pageBoxesLoading = true
    try {
      const inspection = await inspectPageBoxes({ docId: targetDocId, pageIndex })
      if (!pageBoxRequests.isLatest(requestId) || docId !== targetDocId) return
      pageBoxInspection = inspection
    } catch (error) {
      if (!pageBoxRequests.isLatest(requestId)) return
      pageBoxInspection = null
      presentSidebarError(error, '[Sidebar] Failed to inspect page boxes', 'errors.invalidInput')
    } finally {
      if (pageBoxRequests.isLatest(requestId)) {
        pageBoxesLoading = false
      }
    }
  }

  function resetAccessibilityInspection(): void {
    accessibilityRequests.reset()
    pageBoxRequests.reset()
    accessibilityReport = null
    tagTreeInspection = null
    pageBoxInspection = null
    measurementResult = null
    accessibilityLoading = false
    pageBoxesLoading = false
    measuringGeometry = false
  }

  async function handleRefreshAccessibility(): Promise<void> {
    if (!docId) return
    await Promise.all([
      loadAccessibilityInspection(docId),
      loadPageBoxInspection(docId, Math.max(currentPage - 1, 0)),
    ])
  }

  async function handleMeasureGeometry(): Promise<void> {
    measuringGeometry = true
    try {
      measurementResult = await measurePdfGeometry({
        kind: measurementKind,
        points: parseMeasurementPoints(measurementPointsInput),
      })
    } catch (error) {
      measurementResult = null
      presentSidebarError(error, '[Sidebar] Failed to measure PDF geometry', 'errors.invalidInput')
    } finally {
      measuringGeometry = false
    }
  }

  function parseMeasurementPoints(input: string): Array<{ x: number; y: number }> {
    const points = input
      .split(/\s+/)
      .map(value => value.trim())
      .filter(Boolean)
      .map(value => {
        const [x, y] = value.split(',').map(Number)
        return { x, y }
      })

    if (points.some(point => !Number.isFinite(point.x) || !Number.isFinite(point.y))) {
      throw new Error(t('accessibilityTools.invalidMeasurementPoints'))
    }

    return points
  }

  function flattenTagTree(
    root: PdfTagTreeNode | null
  ): Array<{ node: PdfTagTreeNode; depth: number }> {
    if (!root) return []
    const rows: Array<{ node: PdfTagTreeNode; depth: number }> = []
    function walk(node: PdfTagTreeNode, depth: number): void {
      rows.push({ node, depth })
      node.children.forEach(child => walk(child, depth + 1))
    }
    walk(root, 0)
    return rows
  }

  function severityLabel(severity: PdfAccessibilityIssueSeverity): string {
    switch (severity) {
      case 'error':
        return t('accessibilityTools.severityError')
      case 'warning':
        return t('accessibilityTools.severityWarning')
      default:
        return t('accessibilityTools.severityInfo')
    }
  }

  function boxLabel(box: PdfPageBox | null, fallback: string): string {
    if (!box) return t('accessibilityTools.boxMissing', { name: fallback })
    return `${fallback}: ${formatMeasurement(box.width)} x ${formatMeasurement(box.height)} pt`
  }

  function pageBoxRows(
    inspection: PdfPageBoxInspection
  ): Array<{ label: string; box: PdfPageBox | null }> {
    return [
      { label: 'MediaBox', box: inspection.mediaBox },
      { label: 'CropBox', box: inspection.cropBox },
      { label: 'BleedBox', box: inspection.bleedBox },
      { label: 'TrimBox', box: inspection.trimBox },
      { label: 'ArtBox', box: inspection.artBox },
    ]
  }

  function formatMeasurement(value: number | null | undefined): string {
    if (value === null || value === undefined || !Number.isFinite(value)) return '-'
    return value.toLocaleString(undefined, { maximumFractionDigits: 2 })
  }

  async function handleAddBookmark(): Promise<void> {
    if (!docId) return
    try {
      await addBookmark(
        docId,
        Math.max(currentPage - 1, 0),
        t('sidebar.pageNumber', { page: currentPage })
      )
      await loadBookmarks(docId)
      toastStore.toastSuccess(t('sidebar.bookmarkAdded'))
    } catch (error) {
      presentSidebarError(error, '[Sidebar] Failed to add bookmark', 'errors.addBookmarkFailed')
    }
  }

  async function handleDeleteBookmark(bookmarkId: string): Promise<void> {
    try {
      if (!docId) return
      await deleteBookmark(docId, bookmarkId)
      if (docId) {
        await loadBookmarks(docId)
      } else {
        bookmarks = bookmarks.filter(entry => entry.id !== bookmarkId)
      }
    } catch (error) {
      presentSidebarError(
        error,
        '[Sidebar] Failed to delete bookmark',
        'errors.deleteBookmarkFailed'
      )
    }
  }

  async function handleEditBookmark(bookmark: Bookmark): Promise<void> {
    if (!docId) return
    const label = window.prompt(
      t('sidebar.bookmarkRenamePrompt'),
      bookmark.label || t('sidebar.pageNumber', { page: bookmark.pageIndex + 1 })
    )
    if (label === null) return

    try {
      await addBookmark(docId, bookmark.pageIndex, label.trim() || undefined)
      await loadBookmarks(docId)
      toastStore.toastSuccess(t('sidebar.bookmarkUpdated'))
    } catch (error) {
      presentSidebarError(error, '[Sidebar] Failed to edit bookmark', 'errors.addBookmarkFailed')
    }
  }

  async function handleAnnotationFile(
    direction: 'import' | 'export',
    format: 'annotations' | 'review' | 'csv'
  ): Promise<void> {
    const targetDocId = docId
    if (!targetDocId || annotationFileActionsDisabled) return

    isTransferringAnnotationFile = true
    let documentChanged = false
    const unsubscribe = documentStore.subscribeActiveDocument(activeDocId => {
      if (activeDocId !== targetDocId) documentChanged = true
    })
    const isCurrent = () => !documentChanged && docId === targetDocId
    const reviewPackage = format === 'review'
    const csv = format === 'csv'
    const filters = csv
      ? [{ name: 'CSV', extensions: ['csv'] }]
      : [{ name: 'JSON', extensions: ['json'] }]
    const defaultPath = csv
      ? '900pdf-review.csv'
      : reviewPackage
        ? '900pdf-review-package.json'
        : '900pdf-annotations.json'
    try {
      if (!isCurrent()) return
      const path =
        direction === 'export'
          ? await saveDialog({ filters, defaultPath })
          : await openDialog({ multiple: false, filters })
      if (
        !path ||
        Array.isArray(path) ||
        !isCurrent() ||
        annotationStore.isReplayingHistory ||
        annotationStore.currentDocId !== targetDocId
      ) {
        return
      }

      if (direction === 'export') {
        if (csv) await annotationStore.exportAnnotationSummaryCsv(path)
        else if (reviewPackage) await annotationStore.exportReviewPackageToFile(path)
        else await annotationStore.exportAnnotationsToFile(path)
        if (isCurrent()) {
          toastStore.toastSuccess(
            t(
              reviewPackage ? 'annotations.reviewPackageExportSuccess' : 'annotations.exportSuccess'
            )
          )
        }
      } else {
        const count = reviewPackage
          ? await annotationStore.importReviewPackageFromFile(path)
          : await annotationStore.importAnnotationsFromFile(path)
        if (isCurrent()) {
          toastStore.toastSuccess(
            t(
              reviewPackage
                ? 'annotations.reviewPackageImportSuccess'
                : 'annotations.importSuccess',
              { count }
            )
          )
        }
      }
    } catch (error) {
      if (isCurrent()) {
        presentSidebarError(
          error,
          `[Sidebar] Failed to ${direction} ${reviewPackage ? 'review package' : 'annotations'}`,
          direction === 'export' ? 'errors.saveFailed' : 'errors.invalidInput'
        )
      }
    } finally {
      unsubscribe()
      isTransferringAnnotationFile = false
    }
  }

  async function handleAddReply(annotationId: string): Promise<void> {
    const content = (replyDrafts[annotationId] ?? '').trim()
    if (!content || annotationStore.isReplayingHistory) return

    try {
      await annotationStore.addReply(annotationId, { content })
      replyDrafts = { ...replyDrafts, [annotationId]: '' }
      toastStore.toastSuccess(t('annotations.replyAdded'))
    } catch (error) {
      presentSidebarError(error, '[Sidebar] Failed to add annotation reply', 'errors.invalidInput')
    }
  }

  async function handleStatusChange(annotationId: string, status: AnnotationStatus): Promise<void> {
    if (annotationStore.isReplayingHistory) return
    try {
      await annotationStore.updateAnnotationStatus(annotationId, status)
    } catch (error) {
      presentSidebarError(error, '[Sidebar] Failed to update annotation status', 'errors.database')
    }
  }

  async function handleComparePdfs(): Promise<void> {
    if (isComparing) return
    try {
      const selected = await openDialog({
        multiple: true,
        filters: [{ name: 'PDF', extensions: ['pdf'] }],
      })
      if (!Array.isArray(selected) || selected.length !== 2) return

      isComparing = true
      const summary = await comparePdfs({
        leftPath: selected[0],
        rightPath: selected[1],
        dpi: 96,
      })
      toastStore.toastSuccess(
        t('annotations.compareSummary', {
          pages: summary.differentPages.length,
          compared: summary.comparedPages,
        })
      )
    } catch (error) {
      presentSidebarError(error, '[Sidebar] Failed to compare PDFs', 'errors.pdfEngine')
    } finally {
      isComparing = false
    }
  }

  $effect(() => {
    const activeDocId = docId
    if (!activeDocId) {
      outlineRequests.reset()
      bookmarksRequests.reset()
      outline = []
      bookmarks = []
      resetAccessibilityInspection()
      outlineLoading = false
      bookmarksLoading = false
      return
    }
    void loadOutline(activeDocId)
    void loadBookmarks(activeDocId)
  })

  $effect(() => {
    const activeDocId = docId
    const activePageIndex = Math.max(currentPage - 1, 0)
    if (!activeDocId || activeTab !== 'accessibility') return

    void loadAccessibilityInspection(activeDocId)
    void loadPageBoxInspection(activeDocId, activePageIndex)
  })
</script>

<!-- Sidebar outer: animates in/out via width transition -->
<aside
  class="sidebar panel"
  class:sidebar-open={open}
  bind:this={sidebarEl}
  style="width: {open ? sidebarWidth + 'px' : '0'};"
  aria-label={t('accessibility.documentPanels')}
  aria-hidden={!open}
>
  {#if open}
    <!-- Tab bar -->
    <div class="tab-bar" role="tablist" aria-label={t('accessibility.sidebarTabs')}>
      {#each TABS as tab (tab.id)}
        <button
          class="tab"
          class:active={activeTab === tab.id}
          role="tab"
          aria-selected={activeTab === tab.id}
          aria-controls="sidebar-panel-{tab.id}"
          id="sidebar-tab-{tab.id}"
          onclick={() => onTabChange(tab.id)}
          tabindex={activeTab === tab.id ? 0 : -1}
        >
          {t(tab.label)}
        </button>
      {/each}
    </div>

    <!-- Tab panels -->
    <div class="sidebar-content">
      <!-- Thumbnails -->
      {#if activeTab === 'thumbnails'}
        <div
          id="sidebar-panel-thumbnails"
          role="tabpanel"
          aria-labelledby="sidebar-tab-thumbnails"
          class="tab-panel"
        >
          {#if docId}
            {#key docId}
              <Thumbnails {docId} {pageCount} {currentPage} {onPageClick} />
            {/key}
          {:else}
            <p class="sidebar-empty">{t('viewer.noDocument')}</p>
          {/if}
        </div>

        <!-- Outline / table of contents -->
      {:else if activeTab === 'outline'}
        <div
          id="sidebar-panel-outline"
          role="tabpanel"
          aria-labelledby="sidebar-tab-outline"
          class="tab-panel"
        >
          {#if !docId}
            <p class="sidebar-empty">{t('viewer.noDocument')}</p>
          {:else if outlineLoading}
            <p class="sidebar-empty">{t('sidebar.loadingOutline')}</p>
          {:else if flattenedOutline.length === 0}
            <p class="sidebar-empty">{t('sidebar.noOutline')}</p>
          {:else}
            <div class="outline-list" role="list">
              {#each flattenedOutline as entry, idx (`${entry.title}-${entry.pageIndex ?? 'none'}-${entry.level}-${idx}`)}
                <div role="listitem">
                  <button
                    class="outline-item"
                    style="padding-left: {Math.min(entry.level * 12 + 12, 48)}px;"
                    disabled={entry.pageIndex === null}
                    onclick={() => {
                      if (entry.pageIndex !== null) {
                        onPageClick(entry.pageIndex + 1)
                      }
                    }}
                    aria-label={entry.pageIndex !== null
                      ? t('sidebar.outlineItemWithPage', {
                          title: fallbackTitle(entry.title),
                          page: entry.pageIndex + 1,
                        })
                      : fallbackTitle(entry.title)}
                  >
                    <span class="outline-title">{fallbackTitle(entry.title)}</span>
                    {#if entry.pageIndex !== null}
                      <span class="outline-page">{entry.pageIndex + 1}</span>
                    {/if}
                  </button>
                </div>
              {/each}
            </div>
          {/if}
        </div>

        <!-- Bookmarks -->
      {:else if activeTab === 'bookmarks'}
        <div
          id="sidebar-panel-bookmarks"
          role="tabpanel"
          aria-labelledby="sidebar-tab-bookmarks"
          class="tab-panel"
        >
          {#if !docId}
            <p class="sidebar-empty">{t('viewer.noDocument')}</p>
          {:else}
            <!-- Add bookmark button -->
            <div class="sidebar-toolbar">
              <button
                class="toolbar-btn"
                aria-label={t('sidebar.addBookmark')}
                onclick={handleAddBookmark}
              >
                <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
                  <path
                    d="M2 1h8v10l-4-3-4 3V1z"
                    stroke="currentColor"
                    stroke-width="1.25"
                    stroke-linejoin="round"
                  />
                  <path
                    d="M6 4v4M4 6h4"
                    stroke="currentColor"
                    stroke-width="1"
                    stroke-linecap="round"
                  />
                </svg>
                {t('sidebar.addBookmark')}
              </button>
            </div>
            {#if bookmarksLoading}
              <p class="sidebar-empty">{t('sidebar.loadingBookmarks')}</p>
            {:else if bookmarks.length === 0}
              <p class="sidebar-empty">{t('sidebar.noBookmarks')}</p>
            {:else}
              <div class="bookmarks-list" role="list">
                {#each bookmarks as bookmark (bookmark.id)}
                  <div class="bookmark-item" role="listitem">
                    <button
                      class="bookmark-main"
                      onclick={() => onPageClick(bookmark.pageIndex + 1)}
                      aria-label={t('sidebar.bookmarkItemLabel', {
                        label: bookmark.label || t(BOOKMARK_KEY),
                        page: bookmark.pageIndex + 1,
                      })}
                    >
                      <span class="bookmark-label">
                        {bookmark.label ||
                          t('sidebar.pageNumber', { page: bookmark.pageIndex + 1 })}
                      </span>
                      <span class="bookmark-meta">
                        {t('sidebar.pageNumber', { page: bookmark.pageIndex + 1 })} · {formatDate(
                          bookmark.createdAt
                        )}
                      </span>
                    </button>
                    <button
                      class="bookmark-edit-btn icon-btn"
                      onclick={async event => {
                        event.stopPropagation()
                        await handleEditBookmark(bookmark)
                      }}
                      aria-label={t('sidebar.editBookmarkItem', {
                        label:
                          bookmark.label ||
                          t('sidebar.pageNumber', { page: bookmark.pageIndex + 1 }),
                      })}
                    >
                      <svg
                        width="11"
                        height="11"
                        viewBox="0 0 11 11"
                        fill="none"
                        aria-hidden="true"
                      >
                        <path
                          d="M2 8.5l2.1-.4L8.6 3.6 7.4 2.4 2.9 6.9 2 8.5z"
                          stroke="currentColor"
                          stroke-width="1.1"
                          stroke-linejoin="round"
                        />
                      </svg>
                    </button>
                    <button
                      class="bookmark-delete-btn icon-btn"
                      onclick={async event => {
                        event.stopPropagation()
                        await handleDeleteBookmark(bookmark.id)
                      }}
                      aria-label={t('sidebar.deleteBookmarkItem', {
                        label:
                          bookmark.label ||
                          t('sidebar.pageNumber', { page: bookmark.pageIndex + 1 }),
                      })}
                    >
                      <svg
                        width="10"
                        height="10"
                        viewBox="0 0 10 10"
                        fill="none"
                        aria-hidden="true"
                      >
                        <path
                          d="M2 2l6 6M8 2L2 8"
                          stroke="currentColor"
                          stroke-width="1.5"
                          stroke-linecap="round"
                        />
                      </svg>
                    </button>
                  </div>
                {/each}
              </div>
            {/if}
          {/if}
        </div>

        <!-- Forms list -->
      {:else if activeTab === 'forms'}
        <div
          id="sidebar-panel-forms"
          role="tabpanel"
          aria-labelledby="sidebar-tab-forms"
          class="tab-panel"
        >
          {#if !docId}
            <p class="sidebar-empty">{t('viewer.noDocument')}</p>
          {:else if formStore.isLoading}
            <p class="sidebar-empty">{t('forms.loading')}</p>
          {:else if formStore.fields.length === 0}
            <p class="sidebar-empty">{t('forms.empty')}</p>
          {:else}
            <div class="sidebar-toolbar">
              <button
                class="toolbar-btn"
                onclick={handleSaveFilledForm}
                disabled={formStore.isSaving || formStore.validationErrors.length > 0}
                aria-label={t('forms.saveFilledCopy')}
              >
                <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
                  <path
                    d="M2 1.5h6.5L10 3v7.5H2v-9z"
                    stroke="currentColor"
                    stroke-width="1.25"
                    stroke-linejoin="round"
                  />
                  <path
                    d="M4 1.5v3h4v-3M4 8h4"
                    stroke="currentColor"
                    stroke-width="1.25"
                    stroke-linecap="round"
                    stroke-linejoin="round"
                  />
                </svg>
                {formStore.isSaving ? t('forms.saving') : t('forms.saveFilledCopy')}
              </button>
              <button
                class="toolbar-btn"
                onclick={() => formStore.resetDrafts()}
                disabled={!formStore.dirty || formStore.isSaving}
                aria-label={t('forms.reset')}
              >
                {t('forms.reset')}
              </button>
            </div>

            {#if formStore.validationErrors.length > 0}
              <div class="form-validation-summary" role="alert">
                {t('forms.validationSummary', { count: formStore.validationErrors.length })}
              </div>
            {/if}

            <div class="forms-list" role="list">
              {#each formStore.fields as field (field.name)}
                <div class="form-item" role="listitem">
                  <button
                    class="form-field-jump"
                    onclick={() => {
                      const firstWidget = field.widgets[0]
                      if (firstWidget) onPageClick(firstWidget.pageIndex + 1)
                    }}
                  >
                    <span class="form-field-label">
                      {field.label}
                      {#if field.required}
                        <span aria-hidden="true">*</span>
                      {/if}
                    </span>
                    {#if field.widgets[0]}
                      <span class="form-field-page">
                        {t('sidebar.pageNumber', { page: field.widgets[0].pageIndex + 1 })}
                      </span>
                    {/if}
                  </button>

                  {#if field.fieldType === 'text'}
                    {#if field.multiline}
                      <textarea
                        class="form-sidebar-input"
                        value={formStore.valueFor(field.name)}
                        disabled={field.readOnly}
                        maxlength={field.maxLength ?? undefined}
                        aria-invalid={formStore.errorFor(field.name) !== null}
                        oninput={event =>
                          formStore.setValue(
                            field.name,
                            (event.target as HTMLTextAreaElement).value
                          )}
                      ></textarea>
                    {:else}
                      <input
                        class="form-sidebar-input"
                        type={fieldInputType(`${field.name} ${field.label}`)}
                        value={formStore.valueFor(field.name)}
                        disabled={field.readOnly}
                        maxlength={field.maxLength ?? undefined}
                        aria-invalid={formStore.errorFor(field.name) !== null}
                        oninput={event =>
                          formStore.setValue(field.name, (event.target as HTMLInputElement).value)}
                      />
                    {/if}
                  {:else if field.fieldType === 'checkbox'}
                    <label class="form-sidebar-check">
                      <input
                        type="checkbox"
                        checked={formStore.valueFor(field.name) === 'true'}
                        disabled={field.readOnly}
                        onchange={event =>
                          formStore.setValue(
                            field.name,
                            (event.target as HTMLInputElement).checked ? 'true' : 'false'
                          )}
                      />
                      <span>{t('forms.checked')}</span>
                    </label>
                  {:else if field.fieldType === 'radio'}
                    <div class="form-sidebar-options">
                      {#each field.options as option (option.value)}
                        <label class="form-sidebar-check">
                          <input
                            type="radio"
                            name="sidebar-{field.name}"
                            value={option.value}
                            checked={formStore.valueFor(field.name) === option.value}
                            disabled={field.readOnly}
                            onchange={event =>
                              formStore.setValue(
                                field.name,
                                (event.target as HTMLInputElement).value
                              )}
                          />
                          <span>{option.label}</span>
                        </label>
                      {/each}
                    </div>
                  {:else if field.fieldType === 'choice'}
                    <select
                      class="form-sidebar-input"
                      value={formStore.valueFor(field.name)}
                      disabled={field.readOnly}
                      aria-invalid={formStore.errorFor(field.name) !== null}
                      onchange={event =>
                        formStore.setValue(field.name, (event.target as HTMLSelectElement).value)}
                    >
                      <option value=""></option>
                      {#each field.options as option (option.value)}
                        <option value={option.value}>{option.label}</option>
                      {/each}
                    </select>
                  {:else}
                    <div class="form-readonly-note">{t('forms.unsupported')}</div>
                  {/if}

                  {#if field.readOnly}
                    <div class="form-readonly-note">{t('forms.readOnly')}</div>
                  {/if}
                  {#if formStore.errorFor(field.name)}
                    <div class="form-field-error" role="alert">
                      {formStore.errorFor(field.name)}
                    </div>
                  {/if}
                </div>
              {/each}
            </div>
          {/if}
        </div>

        <!-- Accessibility and compliance inspection -->
      {:else if activeTab === 'accessibility'}
        <div
          id="sidebar-panel-accessibility"
          role="tabpanel"
          aria-labelledby="sidebar-tab-accessibility"
          class="tab-panel"
        >
          {#if !docId}
            <p class="sidebar-empty">{t('viewer.noDocument')}</p>
          {:else}
            <div class="sidebar-toolbar">
              <button
                class="toolbar-btn"
                onclick={handleRefreshAccessibility}
                disabled={accessibilityLoading || pageBoxesLoading}
                aria-label={t('accessibilityTools.refresh')}
              >
                {accessibilityLoading || pageBoxesLoading
                  ? t('accessibilityTools.checking')
                  : t('accessibilityTools.refresh')}
              </button>
            </div>

            <div class="inspection-panel">
              {#if accessibilityLoading && !accessibilityReport}
                <p class="sidebar-empty">{t('accessibilityTools.checking')}</p>
              {:else if accessibilityReport}
                <section class="inspection-section" aria-label={t('accessibilityTools.summary')}>
                  <div class="inspection-metrics">
                    <div class="inspection-metric">
                      <span>{t('accessibilityTools.tagged')}</span>
                      <strong>
                        {accessibilityReport.isTagged
                          ? t('accessibilityTools.pass')
                          : t('accessibilityTools.fail')}
                      </strong>
                    </div>
                    <div class="inspection-metric">
                      <span>{t('accessibilityTools.language')}</span>
                      <strong>
                        {accessibilityReport.hasLanguage
                          ? t('accessibilityTools.pass')
                          : t('accessibilityTools.fail')}
                      </strong>
                    </div>
                    <div class="inspection-metric">
                      <span>{t('accessibilityTools.title')}</span>
                      <strong>
                        {accessibilityReport.hasTitle
                          ? t('accessibilityTools.pass')
                          : t('accessibilityTools.fail')}
                      </strong>
                    </div>
                    <div class="inspection-metric">
                      <span>{t('accessibilityTools.outlineItems')}</span>
                      <strong>{accessibilityReport.outlineItemCount}</strong>
                    </div>
                    <div class="inspection-metric">
                      <span>{t('accessibilityTools.links')}</span>
                      <strong>{accessibilityReport.linkAnnotationCount}</strong>
                    </div>
                    <div class="inspection-metric">
                      <span>{t('accessibilityTools.images')}</span>
                      <strong>
                        {accessibilityReport.imagesWithAltTextCount}/{accessibilityReport.imageObjectCount}
                      </strong>
                    </div>
                  </div>
                </section>

                <section class="inspection-section" aria-label={t('accessibilityTools.issues')}>
                  <div class="inspection-heading">
                    <span>{t('accessibilityTools.issues')}</span>
                    <span class="badge">{accessibilityReport.issues.length}</span>
                  </div>
                  {#if accessibilityReport.issues.length === 0}
                    <p class="sidebar-empty compact">{t('accessibilityTools.noIssues')}</p>
                  {:else}
                    <div class="inspection-list" role="list">
                      {#each accessibilityReport.issues as issue, index (`${issue.category}-${issue.pageIndex ?? 'doc'}-${index}`)}
                        <div class="inspection-item" role="listitem">
                          <span class="severity-pill severity-{issue.severity}">
                            {severityLabel(issue.severity)}
                          </span>
                          <span class="inspection-item-title">{issue.message}</span>
                          {#if issue.pageIndex !== null}
                            <button
                              class="link-button"
                              onclick={() => {
                                if (issue.pageIndex !== null) onPageClick(issue.pageIndex + 1)
                              }}
                            >
                              {t('sidebar.pageNumber', { page: issue.pageIndex + 1 })}
                            </button>
                          {/if}
                        </div>
                      {/each}
                    </div>
                  {/if}
                </section>
              {:else}
                <p class="sidebar-empty">{t('accessibilityTools.noReport')}</p>
              {/if}

              <section class="inspection-section" aria-label={t('accessibilityTools.pageBoxes')}>
                <div class="inspection-heading">
                  <span>{t('accessibilityTools.pageBoxes')}</span>
                  <span class="inspection-subtle">
                    {t('sidebar.pageNumber', { page: currentPage })}
                  </span>
                </div>
                {#if pageBoxesLoading && !pageBoxInspection}
                  <p class="sidebar-empty compact">{t('accessibilityTools.loadingPageBoxes')}</p>
                {:else if pageBoxInspection}
                  <div class="inspection-list compact-list" role="list">
                    {#each pageBoxRows(pageBoxInspection) as row (row.label)}
                      <div class="inspection-row" role="listitem">
                        <span>{boxLabel(row.box, row.label)}</span>
                        {#if row.box?.inherited}
                          <span class="inspection-subtle">{t('accessibilityTools.inherited')}</span>
                        {/if}
                      </div>
                    {/each}
                  </div>
                  {#if currentAccessibilityPage}
                    <div class="inspection-row">
                      <span>{t('accessibilityTools.currentPageLinks')}</span>
                      <strong>{currentAccessibilityPage.linkAnnotationCount}</strong>
                    </div>
                  {/if}
                {:else}
                  <p class="sidebar-empty compact">{t('accessibilityTools.noPageBoxes')}</p>
                {/if}
              </section>

              <section class="inspection-section" aria-label={t('accessibilityTools.tagTree')}>
                <div class="inspection-heading">
                  <span>{t('accessibilityTools.tagTree')}</span>
                  {#if tagTreeInspection}
                    <span class="inspection-subtle">
                      {tagTreeInspection.hasStructTreeRoot
                        ? t('accessibilityTools.structTreeFound')
                        : t('accessibilityTools.structTreeMissing')}
                    </span>
                  {/if}
                </div>
                {#if tagTreeRows.length === 0}
                  <p class="sidebar-empty compact">{t('accessibilityTools.noTagTree')}</p>
                {:else}
                  <div class="inspection-list compact-list" role="list">
                    {#each tagTreeRows as row, index (`${row.node.role}-${row.depth}-${index}`)}
                      <div
                        class="tag-tree-row"
                        style="padding-left: {Math.min(row.depth * 12, 48)}px;"
                        role="listitem"
                      >
                        <span>{row.node.role}</span>
                        {#if row.node.pageIndex !== null}
                          <button
                            class="link-button"
                            onclick={() => {
                              if (row.node.pageIndex !== null) onPageClick(row.node.pageIndex + 1)
                            }}
                          >
                            {t('sidebar.pageNumber', { page: row.node.pageIndex + 1 })}
                          </button>
                        {/if}
                      </div>
                    {/each}
                  </div>
                {/if}
              </section>

              <section class="inspection-section" aria-label={t('accessibilityTools.measurement')}>
                <div class="inspection-heading">
                  <span>{t('accessibilityTools.measurement')}</span>
                </div>
                <div class="measurement-controls">
                  <select
                    class="sidebar-select"
                    value={measurementKind}
                    aria-label={t('accessibilityTools.measurementKind')}
                    onchange={event =>
                      (measurementKind = (event.target as HTMLSelectElement)
                        .value as PdfMeasurementKind)}
                  >
                    <option value="distance">{t('accessibilityTools.measureDistance')}</option>
                    <option value="perimeter">{t('accessibilityTools.measurePerimeter')}</option>
                    <option value="area">{t('accessibilityTools.measureArea')}</option>
                  </select>
                  <input
                    class="form-sidebar-input"
                    value={measurementPointsInput}
                    aria-label={t('accessibilityTools.measurementPoints')}
                    oninput={event =>
                      (measurementPointsInput = (event.target as HTMLInputElement).value)}
                  />
                  <button
                    class="toolbar-btn"
                    onclick={handleMeasureGeometry}
                    disabled={measuringGeometry}
                  >
                    {measuringGeometry
                      ? t('accessibilityTools.measuring')
                      : t('accessibilityTools.measure')}
                  </button>
                </div>
                {#if measurementResult}
                  <div class="inspection-list compact-list">
                    {#if measurementResult.distancePoints !== null}
                      <div class="inspection-row">
                        <span>{t('accessibilityTools.distance')}</span>
                        <strong>
                          {formatMeasurement(measurementResult.distancePoints)} pt · {formatMeasurement(
                            measurementResult.distanceInches
                          )} in · {formatMeasurement(measurementResult.distanceMillimeters)} mm
                        </strong>
                      </div>
                    {/if}
                    {#if measurementResult.perimeterPoints !== null}
                      <div class="inspection-row">
                        <span>{t('accessibilityTools.perimeter')}</span>
                        <strong>
                          {formatMeasurement(measurementResult.perimeterPoints)} pt · {formatMeasurement(
                            measurementResult.perimeterInches
                          )} in
                        </strong>
                      </div>
                    {/if}
                    {#if measurementResult.areaSquarePoints !== null}
                      <div class="inspection-row">
                        <span>{t('accessibilityTools.area')}</span>
                        <strong>
                          {formatMeasurement(measurementResult.areaSquarePoints)} pt² · {formatMeasurement(
                            measurementResult.areaSquareInches
                          )} in²
                        </strong>
                      </div>
                    {/if}
                  </div>
                {/if}
              </section>
            </div>
          {/if}
        </div>

        <!-- Annotations list -->
      {:else if activeTab === 'annotations'}
        <div
          id="sidebar-panel-annotations"
          role="tabpanel"
          aria-labelledby="sidebar-tab-annotations"
          class="tab-panel"
        >
          {#if !docId}
            <p class="sidebar-empty">{t('viewer.noDocument')}</p>
          {:else}
            <div class="sidebar-toolbar">
              {#each ANNOTATION_FILE_ACTIONS as { direction, format, label } (label)}
                <button
                  type="button"
                  class="toolbar-btn"
                  disabled={annotationFileActionsDisabled}
                  onclick={() => handleAnnotationFile(direction, format)}
                >
                  <svg width="12" height="12" viewBox="0 0 12 12" fill="none" aria-hidden="true">
                    <path
                      d={direction === 'export'
                        ? 'M6 1v6M3.5 4.5L6 7l2.5-2.5M2 9.5h8'
                        : 'M6 11V5M3.5 7.5L6 5l2.5 2.5M2 2.5h8'}
                      stroke="currentColor"
                      stroke-width="1.25"
                      stroke-linecap="round"
                      stroke-linejoin="round"
                    />
                  </svg>
                  {t(label)}
                </button>
              {/each}
              <button
                class="toolbar-btn"
                aria-label={t('annotations.comparePdfs')}
                onclick={handleComparePdfs}
                disabled={isComparing}
              >
                {isComparing ? t('annotations.comparing') : t('annotations.comparePdfs')}
              </button>
            </div>
            <div class="annotation-filters" aria-label={t('annotations.filters')}>
              <select
                class="sidebar-select"
                value={annotationPageFilter}
                aria-label={t('annotations.pageFilter')}
                onchange={event =>
                  (annotationPageFilter = (event.target as HTMLSelectElement).value)}
              >
                <option value="all">{t('annotations.allPages')}</option>
                {#each Array.from({ length: pageCount }, (_, index) => index + 1) as pageNumber (pageNumber)}
                  <option value={String(pageNumber)}
                    >{t('sidebar.pageNumber', { page: pageNumber })}</option
                  >
                {/each}
              </select>
              <select
                class="sidebar-select"
                value={annotationTypeFilter}
                aria-label={t('annotations.typeFilter')}
                onchange={event =>
                  (annotationTypeFilter = (event.target as HTMLSelectElement).value as
                    | 'all'
                    | AnnotationType)}
              >
                <option value="all">{t('annotations.allTypes')}</option>
                {#each Object.keys(ANNOTATION_TYPE_KEYS) as annotationType (annotationType)}
                  <option value={annotationType}>
                    {annotationTypeLabel(annotationType as AnnotationType)}
                  </option>
                {/each}
              </select>
              <select
                class="sidebar-select"
                value={annotationStatusFilter}
                aria-label={t('annotations.statusFilter')}
                onchange={event =>
                  (annotationStatusFilter = (event.target as HTMLSelectElement).value as
                    | 'all'
                    | AnnotationStatus)}
              >
                <option value="all">{t('annotations.allStatuses')}</option>
                {#each ANNOTATION_STATUSES as status (status)}
                  <option value={status}>{annotationStatusLabel(status)}</option>
                {/each}
              </select>
            </div>
            {#if annotationStore.items.length === 0}
              <p class="sidebar-empty">{t('sidebar.noAnnotations')}</p>
            {:else if filteredAnnotationsByPage.length === 0}
              <p class="sidebar-empty">{t('annotations.noMatchingComments')}</p>
            {:else}
              <div class="annotations-list" role="list">
                {#each filteredAnnotationsByPage as group (group.pageIndex)}
                  <div class="annotation-group">
                    <!-- Page header -->
                    <div class="annotation-group-header">
                      <span class="annotation-group-title">
                        {t('sidebar.pageNumber', { page: group.pageNum })}
                      </span>
                      <span class="badge">{group.annotations.length}</span>
                    </div>

                    <!-- Annotation items -->
                    {#each group.annotations as ann (ann.id)}
                      <!-- svelte-ignore a11y_no_static_element_interactions -->
                      <div
                        class="annotation-item"
                        class:annotation-selected={annotationStore.selectedId === ann.id}
                        onclick={() => {
                          annotationStore.selectAnnotation(ann.id)
                          onPageClick(group.pageNum)
                        }}
                        aria-label={t('sidebar.annotationItemLabel', {
                          type: annotationTypeLabel(ann.annotationType),
                          page: group.pageNum,
                        })}
                        role="button"
                        tabindex={0}
                        onkeydown={event => {
                          if (event.key === 'Enter' || event.key === ' ') {
                            event.preventDefault()
                            annotationStore.selectAnnotation(ann.id)
                            onPageClick(group.pageNum)
                          }
                        }}
                      >
                        <!-- Color swatch -->
                        <span
                          class="annotation-color-dot"
                          style="background-color: {safeHexColor(ann.color)};"
                          aria-hidden="true"
                        ></span>

                        <!-- Content preview -->
                        <div class="annotation-item-body">
                          <span class="annotation-type-label">
                            {annotationTypeLabel(ann.annotationType)}
                          </span>
                          <select
                            class="annotation-status-select"
                            disabled={annotationStore.isReplayingHistory}
                            value={ann.status}
                            aria-label={t('annotations.statusFilter')}
                            onclick={event => event.stopPropagation()}
                            onkeydown={stopAnnotationControlKeydown}
                            onchange={event =>
                              handleStatusChange(
                                ann.id,
                                (event.target as HTMLSelectElement).value as AnnotationStatus
                              )}
                          >
                            {#each ANNOTATION_STATUSES as status (status)}
                              <option value={status}>{annotationStatusLabel(status)}</option>
                            {/each}
                          </select>
                          {#if ann.content}
                            <span class="annotation-content-preview">{ann.content}</span>
                          {/if}
                          {#if ann.replies.length > 0}
                            <div class="annotation-replies">
                              {#each ann.replies as reply (reply.id)}
                                <div class="annotation-reply">
                                  <span class="annotation-reply-author">{reply.author}</span>
                                  <span class="annotation-reply-content">{reply.content}</span>
                                </div>
                              {/each}
                            </div>
                          {/if}
                          <div class="annotation-reply-row">
                            <input
                              class="annotation-reply-input"
                              value={replyDrafts[ann.id] ?? ''}
                              placeholder={t('annotations.replyPlaceholder')}
                              onclick={event => event.stopPropagation()}
                              onkeydown={stopAnnotationControlKeydown}
                              oninput={event =>
                                (replyDrafts = {
                                  ...replyDrafts,
                                  [ann.id]: (event.target as HTMLInputElement).value,
                                })}
                            />
                            <button
                              class="annotation-reply-button"
                              disabled={annotationStore.isReplayingHistory ||
                                !(replyDrafts[ann.id] ?? '').trim()}
                              onkeydown={stopAnnotationControlKeydown}
                              onclick={event => {
                                event.stopPropagation()
                                void handleAddReply(ann.id)
                              }}
                            >
                              {t('annotations.reply')}
                            </button>
                          </div>
                          <span class="annotation-timestamp">
                            {formatDate(ann.createdAt)}
                          </span>
                        </div>

                        <!-- Delete button (shown on hover) -->
                        <button
                          class="annotation-delete-btn icon-btn"
                          disabled={annotationStore.isReplayingHistory}
                          onkeydown={stopAnnotationControlKeydown}
                          onclick={async event => {
                            event.stopPropagation()
                            if (annotationStore.isReplayingHistory) return
                            try {
                              await annotationStore.deleteAnnotation(ann.id)
                            } catch (error) {
                              presentSidebarError(
                                error,
                                '[Sidebar] Failed to delete annotation',
                                'errors.database'
                              )
                            }
                          }}
                          aria-label="{t('annotations.delete')}: {ann.annotationType}"
                          tabindex={-1}
                        >
                          <svg
                            width="10"
                            height="10"
                            viewBox="0 0 10 10"
                            fill="none"
                            aria-hidden="true"
                          >
                            <path
                              d="M2 2l6 6M8 2L2 8"
                              stroke="currentColor"
                              stroke-width="1.5"
                              stroke-linecap="round"
                            />
                          </svg>
                        </button>
                      </div>
                    {/each}
                  </div>
                {/each}
              </div>
            {/if}
          {/if}
        </div>
      {/if}
    </div>
  {/if}
</aside>

<!-- Resize handle — sits between sidebar and viewer -->
{#if open}
  <button
    type="button"
    class="resize-handle"
    class:dragging={isResizing}
    onmousedown={startResize}
    aria-label={t('sidebar.resize')}
    title={t('sidebar.dragToResize')}
  ></button>
{/if}

<style>
  /* ── Sidebar shell ──────────────────────────────────────────────────────── */

  .sidebar {
    display: flex;
    flex-direction: column;
    height: 100%;
    overflow: hidden;
    flex-shrink: 0;

    /* Smooth width transition for open/close */
    transition: width var(--duration-normal) var(--ease-out);
    min-width: 0;
  }

  /* ── Sidebar content area ───────────────────────────────────────────────── */

  .sidebar-content {
    flex: 1;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    min-height: 0;
  }

  .tab-panel {
    flex: 1;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    min-height: 0;
  }

  /* ── Empty state ────────────────────────────────────────────────────────── */

  .sidebar-empty {
    font-size: var(--text-sm);
    color: var(--text-tertiary);
    text-align: center;
    padding: var(--space-8) var(--space-6);
    line-height: var(--leading-relaxed);
  }

  /* ── Inner toolbar (for add bookmark button etc.) ───────────────────────── */

  .sidebar-toolbar {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    padding: var(--space-3) var(--space-4);
    border-bottom: var(--border-width) solid var(--border-subtle);
    gap: var(--space-2);
  }

  .annotation-filters {
    display: grid;
    grid-template-columns: 1fr;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-4);
    border-bottom: var(--border-width) solid var(--border-subtle);
  }

  .sidebar-select {
    width: 100%;
    min-height: 30px;
    border: var(--border-width) solid var(--border-default);
    border-radius: var(--border-radius-sm);
    background: var(--surface-primary);
    color: var(--text-primary);
    font-size: var(--text-sm);
    padding: 0 var(--space-2);
  }

  /* ── Outline list ───────────────────────────────────────────────────────── */

  .outline-list {
    overflow-y: auto;
    flex: 1;
    padding: var(--space-2);
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .outline-item {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    width: 100%;
    border: none;
    background: none;
    text-align: left;
    padding-top: var(--space-2);
    padding-right: var(--space-3);
    padding-bottom: var(--space-2);
    border-radius: var(--border-radius-sm);
    color: var(--text-secondary);
    cursor: pointer;
  }

  .outline-item:hover:not(:disabled) {
    background: var(--surface-hover);
    color: var(--text-primary);
  }

  .outline-item:disabled {
    cursor: default;
    opacity: 0.75;
  }

  .outline-title {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--text-sm);
  }

  .outline-page {
    flex-shrink: 0;
    font-size: var(--text-xs);
    color: var(--text-tertiary);
  }

  /* ── Bookmarks list ─────────────────────────────────────────────────────── */

  .bookmarks-list {
    overflow-y: auto;
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    padding: var(--space-2);
  }

  .bookmark-item {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    border-radius: var(--border-radius-sm);
    padding: var(--space-1);
  }

  .bookmark-item:hover {
    background: var(--surface-hover);
  }

  .bookmark-main {
    flex: 1;
    min-width: 0;
    border: none;
    background: none;
    text-align: left;
    display: flex;
    flex-direction: column;
    gap: 2px;
    cursor: pointer;
    padding: var(--space-2) var(--space-2);
    border-radius: var(--border-radius-sm);
  }

  .bookmark-label {
    font-size: var(--text-sm);
    color: var(--text-primary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bookmark-meta {
    font-size: var(--text-xs);
    color: var(--text-tertiary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .bookmark-edit-btn,
  .bookmark-delete-btn {
    opacity: 0;
    transition: opacity var(--duration-fast) var(--ease-out);
  }

  .bookmark-item:hover .bookmark-edit-btn,
  .bookmark-item:hover .bookmark-delete-btn {
    opacity: 1;
  }

  /* ── Forms list ─────────────────────────────────────────────────────────── */

  .forms-list {
    overflow-y: auto;
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-3);
  }

  .form-validation-summary {
    margin: var(--space-3) var(--space-4) 0;
    padding: var(--space-3);
    border: var(--border-width) solid var(--color-danger-500);
    border-radius: var(--border-radius-sm);
    color: var(--text-danger);
    background: var(--color-danger-50);
    font-size: var(--text-sm);
  }

  .form-item {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding-bottom: var(--space-3);
    border-bottom: var(--border-width) solid var(--border-subtle);
  }

  .form-field-jump {
    display: flex;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-2);
    padding: 0;
    border: none;
    background: none;
    color: var(--text-primary);
    text-align: left;
    cursor: pointer;
  }

  .form-field-label {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
    font-size: var(--text-sm);
    font-weight: var(--weight-medium);
  }

  .form-field-page,
  .form-readonly-note,
  .form-field-error {
    font-size: var(--text-xs);
    color: var(--text-tertiary);
  }

  .form-field-error {
    color: var(--text-danger);
  }

  .form-sidebar-input {
    width: 100%;
    min-height: 30px;
    border: var(--border-width) solid var(--border-default);
    border-radius: var(--border-radius-sm);
    padding: var(--space-2);
    background: var(--surface-primary);
    color: var(--text-primary);
    font-size: var(--text-sm);
  }

  textarea.form-sidebar-input {
    min-height: 72px;
    resize: vertical;
  }

  .form-sidebar-input:focus {
    border-color: var(--color-primary-500);
    outline: none;
    box-shadow: 0 0 0 2px rgba(43, 109, 217, 0.16);
  }

  .form-sidebar-input[aria-invalid='true'] {
    border-color: var(--color-danger-500);
  }

  .form-sidebar-check,
  .form-sidebar-options {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }

  .form-sidebar-check {
    flex-direction: row;
    align-items: center;
  }

  .form-sidebar-check input {
    accent-color: var(--color-primary-600);
  }

  /* ── Accessibility inspection ──────────────────────────────────────────── */

  .inspection-panel {
    overflow-y: auto;
    flex: 1;
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    padding: var(--space-3);
  }

  .inspection-section {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
    padding-bottom: var(--space-3);
    border-bottom: var(--border-width) solid var(--border-subtle);
  }

  .inspection-heading {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    font-size: var(--text-sm);
    font-weight: var(--weight-semibold);
    color: var(--text-primary);
  }

  .inspection-subtle {
    font-size: var(--text-xs);
    font-weight: var(--weight-normal);
    color: var(--text-tertiary);
  }

  .inspection-metrics {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: var(--space-2);
  }

  .inspection-metric {
    min-height: 52px;
    display: flex;
    flex-direction: column;
    justify-content: center;
    gap: 2px;
    padding: var(--space-2);
    border: var(--border-width) solid var(--border-subtle);
    border-radius: var(--border-radius-sm);
    background: var(--surface-secondary);
  }

  .inspection-metric span,
  .inspection-row span,
  .tag-tree-row span {
    min-width: 0;
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .inspection-metric span {
    font-size: var(--text-xs);
    color: var(--text-tertiary);
  }

  .inspection-metric strong {
    font-size: var(--text-sm);
    color: var(--text-primary);
  }

  .inspection-list {
    display: flex;
    flex-direction: column;
    gap: var(--space-2);
  }

  .compact-list {
    gap: var(--space-1);
  }

  .inspection-item {
    display: grid;
    grid-template-columns: auto minmax(0, 1fr);
    gap: var(--space-2);
    align-items: start;
    padding: var(--space-2);
    border: var(--border-width) solid var(--border-subtle);
    border-radius: var(--border-radius-sm);
    background: var(--surface-primary);
  }

  .inspection-item-title {
    min-width: 0;
    font-size: var(--text-sm);
    line-height: var(--leading-snug);
    color: var(--text-primary);
  }

  .severity-pill {
    display: inline-flex;
    align-items: center;
    min-height: 20px;
    padding: 0 var(--space-2);
    border-radius: var(--border-radius-sm);
    font-size: var(--text-xs);
    font-weight: var(--weight-semibold);
    color: var(--text-primary);
    background: var(--surface-secondary);
  }

  .severity-error {
    color: var(--text-danger);
    background: var(--color-danger-50);
  }

  .severity-warning {
    color: var(--text-warning);
    background: var(--color-warning-50);
  }

  .severity-info {
    color: var(--text-secondary);
    background: var(--surface-secondary);
  }

  .inspection-row,
  .tag-tree-row {
    min-height: 28px;
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding: var(--space-1) var(--space-2);
    border-radius: var(--border-radius-sm);
    font-size: var(--text-sm);
    color: var(--text-secondary);
  }

  .inspection-row strong {
    flex-shrink: 0;
    font-size: var(--text-xs);
    color: var(--text-primary);
  }

  .tag-tree-row {
    justify-content: flex-start;
  }

  .link-button {
    padding: 0;
    border: none;
    background: none;
    color: var(--color-primary-600);
    font-size: var(--text-xs);
    cursor: pointer;
  }

  .measurement-controls {
    display: grid;
    grid-template-columns: 1fr;
    gap: var(--space-2);
  }

  .compact {
    padding: var(--space-2);
  }

  /* ── Annotations list ───────────────────────────────────────────────────── */

  .annotations-list {
    overflow-y: auto;
    flex: 1;
    padding: var(--space-3) var(--space-2);
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
  }

  .annotation-group {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
  }

  .annotation-group-header {
    display: flex;
    align-items: center;
    justify-content: space-between;
    padding: var(--space-2) var(--space-3);
  }

  .annotation-group-title {
    font-size: var(--text-xs);
    font-weight: var(--weight-semibold);
    color: var(--text-tertiary);
    text-transform: uppercase;
    letter-spacing: var(--tracking-wide);
  }

  .annotation-item {
    display: flex;
    align-items: flex-start;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-3);
    border-radius: var(--border-radius-sm);
    cursor: pointer;
    background: none;
    border: none;
    width: 100%;
    text-align: left;
    transition: background-color var(--duration-fast) var(--ease-out);
    position: relative;
  }

  .annotation-item:hover {
    background-color: var(--surface-hover);
  }

  .annotation-item.annotation-selected {
    background-color: var(--surface-selected);
  }

  .annotation-color-dot {
    width: 10px;
    height: 10px;
    border-radius: 50%;
    flex-shrink: 0;
    margin-top: 3px;
  }

  .annotation-item-body {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    min-width: 0;
    flex: 1;
  }

  .annotation-type-label {
    font-size: var(--text-xs);
    font-weight: var(--weight-medium);
    color: var(--text-primary);
  }

  .annotation-status-select {
    max-width: 140px;
    min-height: 24px;
    border: var(--border-width) solid var(--border-subtle);
    border-radius: var(--border-radius-sm);
    background: var(--surface-primary);
    color: var(--text-secondary);
    font-size: var(--text-xs);
  }

  .annotation-content-preview {
    font-size: var(--text-xs);
    color: var(--text-secondary);
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .annotation-timestamp {
    font-size: var(--text-xs);
    color: var(--text-tertiary);
  }

  .annotation-replies {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    padding-left: var(--space-2);
    border-left: var(--border-width) solid var(--border-subtle);
  }

  .annotation-reply {
    display: flex;
    flex-direction: column;
    gap: 1px;
  }

  .annotation-reply-author {
    font-size: var(--text-xs);
    font-weight: var(--weight-medium);
    color: var(--text-secondary);
  }

  .annotation-reply-content {
    font-size: var(--text-xs);
    color: var(--text-tertiary);
    overflow-wrap: anywhere;
  }

  .annotation-reply-row {
    display: flex;
    gap: var(--space-1);
    align-items: center;
  }

  .annotation-reply-input {
    min-width: 0;
    flex: 1;
    min-height: 26px;
    border: var(--border-width) solid var(--border-subtle);
    border-radius: var(--border-radius-sm);
    background: var(--surface-primary);
    color: var(--text-primary);
    font-size: var(--text-xs);
    padding: 0 var(--space-2);
  }

  .annotation-reply-button {
    min-height: 26px;
    border: var(--border-width) solid var(--border-default);
    border-radius: var(--border-radius-sm);
    background: var(--surface-secondary);
    color: var(--text-secondary);
    font-size: var(--text-xs);
    padding: 0 var(--space-2);
  }

  .annotation-delete-btn {
    width: 20px;
    height: 20px;
    opacity: 0;
    flex-shrink: 0;
    transition: opacity var(--duration-fast) var(--ease-out);
    color: var(--text-danger);
  }

  .annotation-item:hover .annotation-delete-btn {
    opacity: 1;
  }
</style>
