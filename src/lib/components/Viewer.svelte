<!--
  Viewer.svelte — Main PDF page viewer with virtual scrolling and annotation overlay.

  The Viewer renders the visible pages of the open document. It is the largest
  and most performance-critical component in 900PDF.

  Architecture:
    - Virtual scroll: only renders pages that are visible in the viewport
      (plus 1 buffer page above/below). Each page that's off-screen is replaced
      by a placeholder div of the same height to preserve scroll position.
    - Page rendering: each visible page calls the width-constrained PDF preview
      renderer, which returns a base64 PNG. Only visible and explicitly
      requested print pages retain their images.
    - Zoom: the zoomLevel from the document store determines the display size.
      Interactive render payloads stay capped so complex PDFs cannot freeze the
      WebView while decoding large data URLs.
    - Fit-width / fit-page: when these modes are active, the component measures
      its container width and recalculates zoomLevel accordingly, then calls
      documentStore.setZoomWithMode().
    - Annotations: each page has an AnnotationLayer SVG overlay positioned
      absolutely over the page image.
    - Page gaps: a gap between pages shows the page number label.
    - Drag-and-drop: the viewer accepts dropped PDF files (delegated to parent).

-->

<script lang="ts">
  import { onMount, onDestroy, tick, untrack } from 'svelte'
  import { SvelteMap } from 'svelte/reactivity'
  import { toApiError } from '$lib/api/core/errors.js'
  import {
    extractPageTextLayer,
    renderThumbnail,
    getPageDimensions,
    searchDocument,
  } from '$lib/api/pdf/index.js'
  import type { PageDimensions, PageTextLayer, TextBounds } from '$lib/api/pdf/index.js'
  import { annotationStore, documentStore, formStore } from '$lib/stores/app.js'
  import { annotationToolStore } from '$lib/stores/annotations/annotationToolStore.js'
  import { settingsStore } from '$lib/stores/settings/index.js'
  import { searchStore } from '$lib/stores/ui/index.js'
  import { t } from '$lib/i18n/index.js'
  import { throttle } from '$lib/utils/core/timing.js'
  import {
    BASE_DPI,
    PAGE_GAP,
    PDF_POINTS_PER_INCH,
    VIEWER_PADDING,
    getPageDisplayHeight as calculatePageDisplayHeight,
    getPageDisplayWidth as calculatePageDisplayWidth,
    getPageScrollTop,
  } from './viewer/geometry.js'
  import {
    canRenderViewerPage,
    createViewerWorkQueue,
    hasViewerSizeChanged,
    isPageVisibleInViewport,
    resolveFitZoom,
    resolveViewportCurrentPage,
    resolveVisibleViewerPages,
    retainViewerPages,
    type ViewerPageRenderState,
  } from './viewer/runtime.js'
  import { createViewerSearchWorkflow } from './viewer/search-workflow.js'
  import { applyPanDelta } from './viewer/pan.js'
  import { getPrintFormError, preparePrintRaster } from './viewer/print-raster.js'
  import {
    PRINT_CLEANUP_EVENT,
    PRINT_PREPARE_EVENT,
    PRINT_READY_EVENT,
    type PrintFormError,
    type PrintPrepareDetail,
  } from './print-events.js'
  import AnnotationLayer from './viewer/AnnotationLayer.svelte'
  import TextLayer from './viewer/TextLayer.svelte'
  import FormLayer from './viewer/FormLayer.svelte'
  import SearchPanel from './sidebar/SearchPanel.svelte'

  const { readOnlyForms = false }: { readOnlyForms?: boolean } = $props()

  let pageDimensions: Array<PageDimensions | undefined> = $state([])
  const pageRenders = new SvelteMap<number, ViewerPageRenderState>()
  const printRenders = new SvelteMap<number, string>()
  const pageTextLayers = new SvelteMap<number, PageTextLayer | 'error'>()
  const pageRenderErrors = new SvelteMap<number, string>()
  const pageDimensionErrors = new SvelteMap<number, string>()
  let visiblePages = $state.raw<Set<number>>(new Set())
  let workDocId: string | null = null
  let workPageCount = 0
  let documentGeneration = 0
  let renderGeneration = 0
  let backgroundPageIndex = 0
  let navigationPage: number | null = null
  let handledScrollTop: number | null = null
  let pendingPrint: {
    requestId: string
    nextPage: number
    pages: number[]
    onPageRendered?: () => void
  } | null = null
  let scrollEl: HTMLDivElement | null = null
  let viewerWidth = $state(800)
  let viewerHeight = $state(600)
  let printPageSet = $state<Set<number>>(new Set())
  let pageSetByUserScroll: number | null = null
  let searchDocId: string | null = null
  let wasSearchOpen = false

  const docId = $derived(documentStore.activeDocument?.docId ?? null)
  const pageCount = $derived(documentStore.pageCount)

  const isTextSelectionTool = $derived(
    annotationToolStore.activeTool === 'select' || annotationToolStore.activeTool === 'highlight'
  )
  const isTextLayerInteractive = $derived(annotationToolStore.activeTool === 'select')

  const DOM_WINDOW_BUFFER = 3
  const MAX_PREVIEW_WIDTH = 1024
  const MIN_PREVIEW_WIDTH = 32
  const MAX_PREVIEW_PIXELS = 2 * 1024 * 1024
  const BACKGROUND_DIMENSION_DELAY_MS = 32
  const domWindow = $derived.by<Set<number>>(() => {
    const win = new Set<number>(printPageSet)
    for (const index of visiblePages) {
      const first = Math.max(0, index - DOM_WINDOW_BUFFER)
      const last = Math.min(pageCount - 1, index + DOM_WINDOW_BUFFER)
      for (let i = first; i <= last; i += 1) win.add(i)
    }
    return win
  })

  function boundedRasterWidth(dimensions: PageDimensions, preferredWidth: number): number | null {
    const aspectRatio = dimensions.height / dimensions.width
    const widthAtPixelLimit = Math.floor(Math.sqrt(MAX_PREVIEW_PIXELS / aspectRatio))
    const targetWidth = Math.min(
      MAX_PREVIEW_WIDTH,
      widthAtPixelLimit,
      Math.max(MIN_PREVIEW_WIDTH, Math.round(preferredWidth))
    )
    return targetWidth >= MIN_PREVIEW_WIDTH ? targetWidth : null
  }

  function getPrintPageSize(dimensions: PageDimensions): PageDimensions {
    const pointsToPixels = BASE_DPI / PDF_POINTS_PER_INCH
    return { width: dimensions.width * pointsToPixels, height: dimensions.height * pointsToPixels }
  }

  /**
   * Recomputes the zoom level when mode is 'fit-width' or 'fit-page'.
   * Called on container resize and when the document changes.
   */
  function recomputeFitZoom(): void {
    const mode = documentStore.zoomMode
    if (mode !== 'fit-width' && mode !== 'fit-page') return
    if (pageDimensions.length === 0) return

    const newZoom = resolveFitZoom({ mode, pageDimensions, viewerWidth, viewerHeight })
    if (newZoom === null) return

    documentStore.setZoomWithMode(newZoom, mode)
  }

  function toViewerErrorMessage(error: unknown): string {
    return toApiError(error).message
  }

  const searchWorkflow = createViewerSearchWorkflow({
    searchDocument,
    getActiveDocId: () => (searchStore.search.isOpen ? docId : null),
    setSearchResults: (totalMatches, currentMatch) => {
      return searchStore.setSearchResults(totalMatches, currentMatch)
    },
    setSearchError: message => {
      return searchStore.setSearchError(message)
    },
    setPage: page => {
      documentStore.setPage(page)
    },
    toErrorMessage: toViewerErrorMessage,
    logError: error => {
      console.error('[Viewer] Search failed:', toApiError(error))
    },
    logTransitionFailure: result => {
      if (!result.ok) {
        console.warn('[Viewer] Search state transition failed:', result.error)
      }
    },
  })

  const currentSearchPageHighlights = $derived.by<{
    bounds: TextBounds[]
    activeLocalIndex: number
  } | null>(() => {
    const search = searchStore.search
    if (!search.isOpen || search.totalMatches === 0) return null
    const pageIdx = documentStore.currentPage - 1
    const results = searchWorkflow.results
    let offset = 0
    for (const result of results) {
      if (result.pageIndex === pageIdx) {
        return { bounds: result.bounds, activeLocalIndex: search.currentMatch - offset }
      }
      offset += result.bounds.length
    }
    return null
  })

  function isDocumentCurrent(id: string, generation: number): boolean {
    return docId === id && documentGeneration === generation
  }

  function shouldKeepImage(pageIndex: number): boolean {
    return visiblePages.has(pageIndex)
  }

  function hasDimensionResult(pageIndex: number): boolean {
    return pageDimensions[pageIndex] !== undefined || pageDimensionErrors.has(pageIndex)
  }

  async function loadPageDimensions(id: string, pageIndex: number): Promise<void> {
    const generation = documentGeneration
    let scrollBefore: number | undefined
    let heightBefore = 0
    try {
      const dimensions = await getPageDimensions(id, pageIndex)
      if (!isDocumentCurrent(id, generation)) return
      if (!canRenderViewerPage(dimensions)) throw new Error(t('errors.renderFailed'))
      const viewportTop = scrollEl?.scrollTop
      if (viewportTop !== undefined && visiblePages.size > 0) {
        const beforeRenderWindow = pageIndex < Math.min(...visiblePages)
        if (beforeRenderWindow || visiblePages.has(pageIndex)) {
          heightBefore = getPageDisplayHeight(pageIndex)
          // Buffered pages can be fully above the viewport and still need compensation.
          if (
            beforeRenderWindow ||
            getPageScrollTop(pageIndex + 1, getPageDisplayHeight) + heightBefore <= viewportTop
          ) {
            scrollBefore = viewportTop
          }
        }
      }
      pageDimensions[pageIndex] = dimensions
      if (pageIndex === 0) recomputeFitZoom()
    } catch (error) {
      if (!isDocumentCurrent(id, generation)) return
      pageDimensionErrors.set(pageIndex, toViewerErrorMessage(error))
      console.error(`[Viewer] Failed to load dimensions for page ${pageIndex + 1}:`, error)
    }

    await tick()
    if (!isDocumentCurrent(id, generation)) return
    if (navigationPage !== null) {
      alignNavigationPage()
      updateVisiblePages()
      return
    }
    if (scrollEl && scrollBefore !== undefined && scrollEl.scrollTop === scrollBefore) {
      const corrected = scrollBefore + getPageDisplayHeight(pageIndex) - heightBefore
      // An unprocessed user scroll still needs to update the page counter,
      // even if a background measurement shifts the entire viewport.
      if (scrollBefore === handledScrollTop) setViewerScrollTop(corrected)
      else {
        handledScrollTop = null
        scrollEl.scrollTop = corrected
      }
    }
    if (visiblePages.size === 0 || pageIndex <= Math.max(...visiblePages)) updateVisiblePages()
  }

  async function renderPageAt(id: string, pageIndex: number): Promise<void> {
    const generation = renderGeneration
    const isCurrent = () =>
      docId === id && generation === renderGeneration && shouldKeepImage(pageIndex)
    pageRenders.set(pageIndex, 'loading')

    try {
      const dimensions = pageDimensions[pageIndex]
      const pixelRatio = window.devicePixelRatio || 1
      const quality = settingsStore.highQualityRender ? 1.25 : 1
      const targetWidth = canRenderViewerPage(dimensions)
        ? boundedRasterWidth(
            dimensions,
            Math.max(64, getPageDisplayWidth(pageIndex) * pixelRatio * quality)
          )
        : null
      if (targetWidth === null) throw new Error(t('errors.renderFailed'))
      const data = await renderThumbnail(id, pageIndex, targetWidth)
      if (isCurrent()) pageRenders.set(pageIndex, `data:image/png;base64,${data}`)
    } catch (error) {
      if (!isCurrent()) return
      pageRenders.set(pageIndex, 'error')
      pageRenderErrors.set(pageIndex, toViewerErrorMessage(error))
      console.error(`[Viewer] Failed to render page ${pageIndex + 1}:`, error)
    }
  }

  async function loadTextLayerAt(id: string, pageIndex: number): Promise<void> {
    const generation = documentGeneration
    const isCurrent = () =>
      isDocumentCurrent(id, generation) && isTextSelectionTool && visiblePages.has(pageIndex)

    try {
      const textLayer = await extractPageTextLayer(id, pageIndex)
      if (isCurrent()) pageTextLayers.set(pageIndex, textLayer)
    } catch (error) {
      if (!isCurrent()) return
      pageTextLayers.set(pageIndex, 'error')
      console.error(`[Viewer] Failed to load text layer for page ${pageIndex + 1}:`, error)
    }
  }

  function nextPageImageWork(id: string, pageIndex: number): (() => Promise<void>) | undefined {
    if (!hasDimensionResult(pageIndex)) return () => loadPageDimensions(id, pageIndex)
    if (pageDimensions[pageIndex] && !pageRenders.has(pageIndex))
      return () => renderPageAt(id, pageIndex)
  }

  function needsFitPageDimensions(): boolean {
    return documentStore.zoomMode !== 'custom' && !hasDimensionResult(0)
  }

  function nextForegroundWork(): (() => Promise<void>) | undefined {
    const id = workDocId
    if (!id || id !== docId || workPageCount === 0) return

    if (pendingPrint) {
      for (; pendingPrint.nextPage < pendingPrint.pages.length; pendingPrint.nextPage += 1) {
        const pageIndex = pendingPrint.pages[pendingPrint.nextPage]
        if (pageDimensionErrors.has(pageIndex)) return () => finishPrint(false)
        if (!hasDimensionResult(pageIndex)) return () => loadPageDimensions(id, pageIndex)
        if (!printRenders.has(pageIndex)) return () => renderPrintPageAt(id, pageIndex)
      }
      return () => finishPrint(true)
    }

    const currentPageIndex = (navigationPage ?? documentStore.currentPage) - 1
    const orderedVisible = [...visiblePages].sort(
      (a, b) => Math.abs(a - currentPageIndex) - Math.abs(b - currentPageIndex)
    )
    if (navigationPage !== null && !hasDimensionResult(currentPageIndex)) {
      return () => loadPageDimensions(id, currentPageIndex)
    }
    if (needsFitPageDimensions()) return () => loadPageDimensions(id, 0)

    for (const pageIndex of orderedVisible) {
      const work = nextPageImageWork(id, pageIndex)
      if (work) return work
    }
    if (isTextSelectionTool) {
      const next = orderedVisible.find(index => pageDimensions[index] && !pageTextLayers.has(index))
      if (next !== undefined) return () => loadTextLayerAt(id, next)
    }
  }

  function nextBackgroundWork(): (() => Promise<void>) | undefined {
    const id = workDocId
    if (!id || id !== docId) return

    while (backgroundPageIndex < workPageCount && hasDimensionResult(backgroundPageIndex)) {
      backgroundPageIndex += 1
    }
    const pageIndex = backgroundPageIndex
    if (pageIndex < workPageCount) return () => loadPageDimensions(id, pageIndex)
  }

  const workQueue = createViewerWorkQueue(
    nextForegroundWork,
    nextBackgroundWork,
    BACKGROUND_DIMENSION_DELAY_MS
  )

  function releaseOffscreenPages(): void {
    retainViewerPages(pageRenders, visiblePages)
    retainViewerPages(pageRenderErrors, visiblePages)
    retainViewerPages(pageTextLayers, visiblePages)
  }

  function updateVisiblePages(): void {
    if (!scrollEl || !workDocId || workDocId !== docId || workPageCount === 0) return

    visiblePages = resolveVisibleViewerPages({
      pageCount: workPageCount,
      scrollTop: scrollEl.scrollTop,
      viewerHeight,
      getPageHeight: getPageDisplayHeight,
    })
    releaseOffscreenPages()
    workQueue.wake()
  }

  function respondToPrint(requestId: string, ok: boolean, error?: PrintFormError): void {
    window.dispatchEvent(
      new CustomEvent(PRINT_READY_EVENT, {
        detail: { requestId, ok, ...(error ? { error } : {}) },
      })
    )
  }

  async function renderPrintPageAt(id: string, pageIndex: number): Promise<void> {
    const request = pendingPrint
    try {
      const dimensions = pageDimensions[pageIndex]
      // Rasterize at normal page density independently of screen zoom. Keep the
      // same per-page pixel cap and only one in-flight image for long ranges.
      if (!canRenderViewerPage(dimensions)) throw new Error(t('errors.renderFailed'))
      const width = boundedRasterWidth(dimensions, getPrintPageSize(dimensions).width)
      if (width === null) throw new Error(t('errors.renderFailed'))
      const data = await renderThumbnail(id, pageIndex, width)
      if (!request || pendingPrint !== request || docId !== id) return
      const source = `data:image/png;base64,${data}`
      const fields = formStore.fieldsByPage.get(pageIndex)
      const raster = fields?.length
        ? await preparePrintRaster(
            source,
            `data:image/png;base64,${await renderThumbnail(id, pageIndex, width, true)}`,
            dimensions,
            pageIndex,
            fields
          )
        : source
      if (pendingPrint === request && docId === id) {
        printRenders.set(pageIndex, raster)
        request.onPageRendered?.()
      }
    } catch (error) {
      if (pendingPrint !== request || docId !== id) return
      console.error(`[Viewer] Failed to render print page ${pageIndex + 1}:`, error)
      await finishPrint(false)
    }
  }

  async function finishPrint(ok: boolean): Promise<void> {
    const request = pendingPrint
    if (!request) return

    await tick()
    // WebKit can pause frame callbacks when the window is covered. The
    // images are already prepared, so don't block cleanup or the next job.
    await new Promise<void>(resolve => {
      const timer = window.setTimeout(() => {
        cancelAnimationFrame(frame)
        resolve()
      }, 100)
      const frame = requestAnimationFrame(() => {
        window.clearTimeout(timer)
        resolve()
      })
    })
    if (pendingPrint !== request) return

    pendingPrint = null
    respondToPrint(request.requestId, ok)
  }

  function onPreparePrint(event: Event): void {
    const detail = (event as CustomEvent<PrintPrepareDetail>).detail
    if (!detail?.requestId || !Array.isArray(detail.pageIndices)) return

    event.preventDefault()
    const pages = [...new Set(detail.pageIndices)].filter(
      pageIndex => Number.isInteger(pageIndex) && pageIndex >= 0 && pageIndex < workPageCount
    )
    // A late form response must never add a control over an unprepared raster.
    if (
      pages.length === 0 ||
      !workDocId ||
      workDocId !== docId ||
      pendingPrint ||
      formStore.isLoading
    ) {
      respondToPrint(detail.requestId, false)
      return
    }
    const formError = getPrintFormError(pages, formStore.fieldsByPage, formStore.fields)
    if (formError) {
      respondToPrint(detail.requestId, false, formError)
      return
    }
    for (const pageIndex of pages) {
      pageDimensionErrors.delete(pageIndex)
    }
    pendingPrint = {
      requestId: detail.requestId,
      pages,
      nextPage: 0,
      onPageRendered: detail.onPageRendered,
    }
    printRenders.clear()
    printPageSet = new Set(pages)
    workQueue.wake()
  }

  function clearPrintPages(): void {
    const request = pendingPrint
    pendingPrint = null
    printPageSet = new Set()
    printRenders.clear()
    if (request) respondToPrint(request.requestId, false)
  }

  /**
   * Returns the display height of a page in CSS pixels (at current zoom).
   * Falls back to a 1.414:1 aspect ratio (A4) if dimensions aren't loaded.
   */
  function pageHeightAt(pageIndex: number, width: number, zoom: number): number {
    const dim = pageDimensions[pageIndex]
    return calculatePageDisplayHeight(dim, calculatePageDisplayWidth(dim, width, zoom), zoom)
  }

  function getPageDisplayHeight(pageIndex: number): number {
    return pageHeightAt(pageIndex, viewerWidth, documentStore.zoomLevel)
  }

  /**
   * Returns the display width of a page in CSS pixels.
   * Falls back to viewerWidth - padding if dimensions aren't loaded.
   */
  function getPageDisplayWidth(pageIndex: number): number {
    const dim = pageDimensions[pageIndex]
    return calculatePageDisplayWidth(dim, viewerWidth, documentStore.zoomLevel)
  }

  function setViewerScrollTop(top: number): void {
    if (!scrollEl) return
    scrollEl.scrollTop = top
    handledScrollTop = scrollEl.scrollTop
  }

  function alignNavigationPage(): void {
    if (navigationPage === null || !scrollEl) return
    const page = navigationPage
    const scrollTarget = getPageScrollTop(page, getPageDisplayHeight)
    const isAlreadyVisible = isPageVisibleInViewport({
      page,
      scrollTop: scrollEl.scrollTop,
      viewerHeight,
      getPageHeight: getPageDisplayHeight,
      getPageScrollTop,
    })
    if (!isAlreadyVisible) {
      // A direct jump avoids rendering intermediate pages during a long smooth scroll.
      setViewerScrollTop(scrollTarget)
    } else {
      handledScrollTop = scrollEl.scrollTop
    }
    if (hasDimensionResult(page - 1) && !needsFitPageDimensions()) navigationPage = null
  }

  const onScroll = throttle(() => {
    if (!scrollEl || pageCount === 0) return
    if (handledScrollTop === scrollEl.scrollTop) {
      updateVisiblePages()
      return
    }
    handledScrollTop = scrollEl.scrollTop
    navigationPage = null
    updateVisiblePages()

    syncScrolledPage(viewerHeight, getPageDisplayHeight)
  }, 100)

  function syncScrolledPage(height: number, getPageHeight: (index: number) => number): void {
    if (!scrollEl) return
    const nextPage = resolveViewportCurrentPage({
      pageCount,
      scrollTop: scrollEl.scrollTop,
      viewerHeight: height,
      getPageHeight,
    })
    if (nextPage !== documentStore.currentPage) {
      pageSetByUserScroll = nextPage
      documentStore.setPage(nextPage)
    }
  }

  function onViewerWheel(event: WheelEvent): void {
    if (!scrollEl || event.defaultPrevented) return
    if (event.deltaX === 0 && event.deltaY === 0) return

    navigationPage = null
    scrollEl.scrollTop += event.deltaY
    scrollEl.scrollLeft += event.deltaX
    event.preventDefault()
  }

  function isEditableKeyboardTarget(target: EventTarget | null): boolean {
    if (!(target instanceof HTMLElement)) return false
    const tagName = target.tagName.toLowerCase()
    return tagName === 'input' || tagName === 'textarea' || target.isContentEditable
  }

  async function onViewerKeyDown(event: KeyboardEvent): Promise<void> {
    if (isEditableKeyboardTarget(event.target)) return
    if (event.key !== 'Delete' && event.key !== 'Backspace') return
    if (!annotationStore.selectedId) return

    event.preventDefault()
    await annotationStore.deleteSelected()
  }

  let resizeObserver: ResizeObserver | null = null
  let resizeAnimationFrame: number | null = null
  let pendingViewerSize: { width: number; height: number } | null = null

  onMount(() => {
    if (!scrollEl) return

    window.addEventListener(PRINT_PREPARE_EVENT, onPreparePrint)
    window.addEventListener(PRINT_CLEANUP_EVENT, clearPrintPages)

    resizeObserver = new ResizeObserver(entries => {
      const latestEntry = entries[entries.length - 1]
      if (!latestEntry) return

      pendingViewerSize = {
        width: latestEntry.contentRect.width,
        height: latestEntry.contentRect.height,
      }

      if (resizeAnimationFrame !== null) return

      resizeAnimationFrame = requestAnimationFrame(() => {
        resizeAnimationFrame = null

        const nextSize = pendingViewerSize
        pendingViewerSize = null
        if (!nextSize) return
        if (!hasViewerSizeChanged(viewerWidth, viewerHeight, nextSize.width, nextSize.height))
          return

        viewerWidth = nextSize.width
        viewerHeight = nextSize.height
        recomputeFitZoom()
      })
    })

    resizeObserver.observe(scrollEl)

    // Initial render
    updateVisiblePages()
  })

  onDestroy(() => {
    workQueue.stop()
    workDocId = null
    documentGeneration += 1
    renderGeneration += 1
    if (typeof window === 'undefined') return
    searchWorkflow.cancel()
    clearPrintPages()
    window.removeEventListener(PRINT_PREPARE_EVENT, onPreparePrint)
    window.removeEventListener(PRINT_CLEANUP_EVENT, clearPrintPages)
    resizeObserver?.disconnect()
    if (resizeAnimationFrame !== null) {
      cancelAnimationFrame(resizeAnimationFrame)
    }
  })

  $effect(() => {
    const id = docId
    const count = pageCount
    untrack(() => {
      clearPrintPages()
      workDocId = id
      workPageCount = count
      documentGeneration += 1
      renderGeneration += 1
      backgroundPageIndex = 0
      navigationPage = null
      pageSetByUserScroll = null
      handledScrollTop = null
      visiblePages = new Set()
      pageDimensions = []
      pageRenders.clear()
      pageTextLayers.clear()
      pageRenderErrors.clear()
      pageDimensionErrors.clear()
    })
  })

  // Both measured pages and unmeasured spacers can change height. Record the
  // active page's position before the browser clamps the old scroll offset.
  const layout = $derived({
    zoom: documentStore.zoomLevel,
    width: viewerWidth,
    height: viewerHeight,
  })
  let previousLayout: typeof layout | undefined
  let anchor: { page: number; offset: number; height: number } | null = null
  $effect.pre(() => {
    const _layout = layout
    untrack(() => {
      anchor = null
      const old = previousLayout
      if (
        !old ||
        !scrollEl ||
        !docId ||
        pageCount === 0 ||
        docId !== workDocId ||
        navigationPage !== null
      )
        return
      const oldHeight = (index: number) => pageHeightAt(index, old.width, old.zoom)
      // A wheel or drag may have moved the viewport since the last throttled
      // callback. Resolve that page using the geometry that is still on screen.
      if (scrollEl.scrollTop !== handledScrollTop) syncScrolledPage(old.height, oldHeight)
      const page = documentStore.currentPage
      const offset = scrollEl.scrollTop - getPageScrollTop(page, oldHeight)
      anchor = { page, offset, height: oldHeight(page - 1) }
    })
  })

  let lastQuality = false
  $effect(() => {
    const { zoom, height } = layout
    const quality = settingsStore.highQualityRender
    untrack(() => {
      if (zoom !== previousLayout?.zoom || quality !== lastQuality) {
        lastQuality = quality
        renderGeneration += 1
        pageRenders.clear()
        pageRenderErrors.clear()
      }
      previousLayout = layout
      if (navigationPage !== null) {
        alignNavigationPage()
      } else if (anchor && anchor.page === documentStore.currentPage && docId === workDocId) {
        const { page, offset, height: oldHeight } = anchor
        const pageHeight = getPageDisplayHeight(page - 1)
        // Retain the same point inside the page, or the visible space above it.
        const delta =
          offset > 0
            ? Math.min((offset / Math.max(1, oldHeight)) * pageHeight, Math.max(0, pageHeight - 1))
            : Math.max(offset, -height / 2)
        setViewerScrollTop(getPageScrollTop(page, getPageDisplayHeight) + delta)
      }
      anchor = null
      updateVisiblePages()
    })
  })

  $effect(() => {
    const page = documentStore.currentPage
    const activeDocId = docId
    const count = pageCount
    untrack(() => {
      if (!activeDocId || !scrollEl || page <= 0 || page > count || workDocId !== activeDocId)
        return
      if (pageSetByUserScroll === page) {
        pageSetByUserScroll = null
        return
      }

      navigationPage = page
      alignNavigationPage()
      updateVisiblePages()
    })
  })

  $effect(() => {
    const shouldLoadText = isTextSelectionTool
    untrack(() => {
      if (!shouldLoadText) pageTextLayers.clear()
      workQueue.wake()
    })
  })

  $effect(() => {
    const activeDocId = docId
    const searchOpen = searchStore.search.isOpen
    untrack(() => {
      const needsReset = searchDocId !== activeDocId || wasSearchOpen !== searchOpen
      searchDocId = activeDocId
      wasSearchOpen = searchOpen
      if (!needsReset) return

      searchWorkflow.cancel()
      if (!searchOpen || !activeDocId) return

      const { query, caseSensitive } = searchStore.search
      if (!searchStore.setSearchResults(0, 0).ok || !query.trim()) return
      if (searchStore.setSearching(true).ok) {
        void searchWorkflow.runSearch(activeDocId, query, caseSensitive)
      }
    })
  })

  async function handleSearch(query: string, caseSensitive: boolean): Promise<void> {
    if (searchStore.search.isOpen) await searchWorkflow.runSearch(docId, query, caseSensitive)
  }

  function handleSearchClose(): void {
    searchWorkflow.cancel()
    searchStore.closeSearch()
  }

  function handleNextMatch(): void {
    const { totalMatches, currentMatch } = searchStore.search
    searchWorkflow.nextMatch(totalMatches, currentMatch)
  }

  function handlePrevMatch(): void {
    const { totalMatches, currentMatch } = searchStore.search
    searchWorkflow.prevMatch(totalMatches, currentMatch)
  }

  function panViewerBy(deltaX: number, deltaY: number): void {
    if (!scrollEl) return
    navigationPage = null
    applyPanDelta(scrollEl, { x: deltaX, y: deltaY })
  }
</script>

<div class="viewer-container" aria-label={t('accessibility.pdfViewer')} role="region">
  {#if searchStore.search.isOpen}
    <SearchPanel
      {docId}
      onClose={handleSearchClose}
      onCancelSearch={searchWorkflow.cancel}
      onSearch={handleSearch}
      onNextMatch={handleNextMatch}
      onPrevMatch={handlePrevMatch}
    />
  {/if}

  <!-- svelte-ignore a11y_no_noninteractive_element_interactions -->
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  <div
    class="viewer-scroll"
    bind:this={scrollEl}
    onscroll={onScroll}
    onwheel={onViewerWheel}
    onkeydown={onViewerKeyDown}
    tabindex="0"
    aria-label={t('accessibility.pdfPages')}
    role="document"
  >
    <div class="viewer-content" style="padding: {VIEWER_PADDING}px;">
      {#each Array.from({ length: pageCount }, (_, i) => i) as pageIndex (pageIndex)}
        {@const displayW = getPageDisplayWidth(pageIndex)}
        {@const displayH = getPageDisplayHeight(pageIndex)}
        {#if domWindow.has(pageIndex)}
          {@const isVisible = visiblePages.has(pageIndex)}
          {@const pageRender = pageRenders.get(pageIndex)}
          {@const printRender = printRenders.get(pageIndex)}
          {@const pageTextLayer = pageTextLayers.get(pageIndex)}
          {@const pageError = pageRenderErrors.get(pageIndex) ?? pageDimensionErrors.get(pageIndex)}
          {@const dimensions = pageDimensions[pageIndex]}
          {@const printSize = printRender && dimensions ? getPrintPageSize(dimensions) : null}
          {@const isCurrentPage = documentStore.currentPage === pageIndex + 1}
          {@const pageAnnotations = annotationStore.forPage(pageIndex)}
          {@const pageSearchHighlights =
            documentStore.currentPage - 1 === pageIndex ? currentSearchPageHighlights : null}

          <div
            class="page-wrapper"
            class:print-ready={printSize !== null}
            style="height: {displayH}px; margin-bottom: {PAGE_GAP}px;"
            style:--pdf-print-width={printSize ? `${printSize.width}px` : undefined}
            style:--pdf-print-height={printSize ? `${printSize.height}px` : undefined}
            data-page-index={pageIndex}
            aria-label={t('sidebar.pageNumber', { page: pageIndex + 1 })}
          >
            <div
              class="page-frame screen-page-frame"
              class:page-active={isCurrentPage}
              style="width: {displayW}px; height: {displayH}px;"
            >
              {#if !isVisible || (!pageRender && !pageError)}
                <div
                  class="page-skeleton skeleton"
                  style="width: {displayW}px; height: {displayH}px;"
                  aria-hidden="true"
                ></div>
              {:else if pageRender === 'loading'}
                <div
                  class="page-loading"
                  style="width: {displayW}px; height: {displayH}px;"
                  role="status"
                  aria-label={t('viewer.loadingPage')}
                >
                  <svg
                    class="animate-spin"
                    width="24"
                    height="24"
                    viewBox="0 0 24 24"
                    fill="none"
                    aria-hidden="true"
                  >
                    <circle cx="12" cy="12" r="9" stroke="var(--border-default)" stroke-width="2" />
                    <circle
                      cx="12"
                      cy="12"
                      r="9"
                      stroke="var(--color-primary-500)"
                      stroke-width="2"
                      stroke-linecap="round"
                      stroke-dasharray="20 50"
                    />
                  </svg>
                </div>
              {:else if pageRender === 'error' || pageError}
                <div
                  class="page-error"
                  style="width: {displayW}px; height: {displayH}px;"
                  role="alert"
                  aria-label={t('errors.renderFailed')}
                >
                  <svg width="32" height="32" viewBox="0 0 32 32" fill="none" aria-hidden="true">
                    <circle
                      cx="16"
                      cy="16"
                      r="14"
                      stroke="var(--text-tertiary)"
                      stroke-width="1.5"
                    />
                    <path
                      d="M16 10v8M16 22h.01"
                      stroke="var(--text-danger)"
                      stroke-width="2"
                      stroke-linecap="round"
                    />
                  </svg>
                  <p>{t('errors.renderFailed')}</p>
                  {#if pageError}
                    <span class="page-error-detail">{pageError}</span>
                  {/if}
                </div>
              {:else}
                <img
                  src={pageRender}
                  alt={t('sidebar.pageNumber', { page: pageIndex + 1 })}
                  class="page-image"
                  draggable="false"
                  style="width: {displayW}px; height: {displayH}px;"
                />
                {#if docId && dimensions}
                  <TextLayer
                    {pageIndex}
                    pageWidth={displayW}
                    pageHeight={displayH}
                    pdfWidth={dimensions.width}
                    pdfHeight={dimensions.height}
                    textLayer={pageTextLayer && pageTextLayer !== 'error' ? pageTextLayer : null}
                    interactive={isTextLayerInteractive}
                  />
                  <FormLayer
                    {pageIndex}
                    pageWidth={displayW}
                    pageHeight={displayH}
                    pdfWidth={dimensions.width}
                    pdfHeight={dimensions.height}
                    readOnly={readOnlyForms}
                  />

                  <AnnotationLayer
                    {pageIndex}
                    pageWidth={displayW}
                    pageHeight={displayH}
                    pdfWidth={dimensions.width}
                    pdfHeight={dimensions.height}
                    annotations={pageAnnotations}
                    textLayer={pageTextLayer && pageTextLayer !== 'error' ? pageTextLayer : null}
                    searchHighlights={pageSearchHighlights}
                    onPanBy={panViewerBy}
                  />
                {/if}
              {/if}
            </div>

            {#if printRender && printSize && dimensions}
              <div
                class="page-frame print-page-frame"
                style="width: {printSize.width}px; height: {printSize.height}px;"
              >
                <img src={printRender} alt="" class="page-print-image" draggable="false" />
                <FormLayer
                  {pageIndex}
                  pageWidth={printSize.width}
                  pageHeight={printSize.height}
                  pdfWidth={dimensions.width}
                  pdfHeight={dimensions.height}
                  printOnly
                />
                <AnnotationLayer
                  {pageIndex}
                  pageWidth={printSize.width}
                  pageHeight={printSize.height}
                  pdfWidth={dimensions.width}
                  pdfHeight={dimensions.height}
                  annotations={pageAnnotations}
                  onPanBy={panViewerBy}
                  printOnly
                />
              </div>
            {/if}

            {#if settingsStore.showPageNumbers}
              <div class="page-number-label" aria-hidden="true">
                {pageIndex + 1}
              </div>
            {/if}
          </div>
        {:else}
          <div
            class="page-spacer"
            style="height: {displayH}px; margin-bottom: {PAGE_GAP}px;"
            data-page-index={pageIndex}
            aria-hidden="true"
          ></div>
        {/if}
      {/each}
    </div>
  </div>
</div>

<style>
  .viewer-container {
    flex: 1;
    height: 100%;
    display: flex;
    flex-direction: column;
    overflow: hidden;
    position: relative;
    background-color: var(--surface-viewer);
    min-width: 0;
    min-height: 0;
  }

  .viewer-scroll {
    flex: 1;
    min-height: 0;
    overflow-y: auto;
    overflow-x: auto;
    overscroll-behavior: contain;
    scrollbar-gutter: stable;
    overflow-anchor: none;
  }

  .viewer-content {
    display: flex;
    flex-direction: column;
    align-items: center;
    min-height: 100%;
  }

  .page-wrapper {
    position: relative;
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-2);
    flex-shrink: 0;
  }

  .page-frame {
    position: relative;
    background-color: var(--surface-page);
    box-shadow: var(--shadow-page);
    border-radius: 1px;
    overflow: hidden;
    /* Prevent layout shift while loading */
    flex-shrink: 0;
  }

  .page-frame.page-active {
    box-shadow:
      var(--shadow-page),
      0 0 0 2px var(--color-primary-300);
  }

  .page-image {
    display: block;
    image-rendering: auto;
    user-select: none;
    -webkit-user-select: none;
    /* Crisp rendering at non-1x scales */
    image-rendering: -webkit-optimize-contrast;
  }

  .print-page-frame {
    display: none;
  }

  .page-print-image {
    height: 100%;
    width: 100%;
  }

  .page-skeleton {
    display: block;
  }

  .page-loading {
    display: flex;
    align-items: center;
    justify-content: center;
    background-color: var(--surface-page);
  }

  .page-error {
    display: flex;
    flex-direction: column;
    align-items: center;
    justify-content: center;
    gap: var(--space-4);
    background-color: var(--surface-page);
    color: var(--text-tertiary);
  }

  .page-error p {
    font-size: var(--text-sm);
    text-align: center;
    max-width: 200px;
  }

  .page-error-detail {
    max-width: min(80%, 360px);
    color: var(--text-secondary);
    font-size: var(--text-xs);
    line-height: 1.4;
    text-align: center;
    overflow-wrap: anywhere;
  }

  .page-number-label {
    position: absolute;
    top: 100%;
    left: 50%;
    transform: translateX(-50%);
    margin-top: var(--space-2);
    font-size: var(--text-xs);
    color: var(--text-tertiary);
    line-height: 1;
    user-select: none;
    -webkit-user-select: none;
  }

  .page-spacer {
    flex-shrink: 0;
  }

  @media print {
    .viewer-content {
      padding: 0 !important;
    }

    .page-spacer {
      display: none !important;
    }

    .page-wrapper.print-ready {
      width: calc(var(--pdf-print-width) * var(--print-scale, 1));
      height: calc(var(--pdf-print-height) * var(--print-scale, 1)) !important;
      margin-bottom: 0 !important;
    }

    .print-page-frame {
      display: block;
      margin-inline: 0 !important;
      max-width: none !important;
      max-height: none !important;
    }

    .page-wrapper.print-ready .screen-page-frame {
      display: none;
    }
  }
</style>
