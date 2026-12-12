export const BASE_DPI = 96
export const RENDER_BUFFER = 1
export const PAGE_GAP = 24
export const VIEWER_PADDING = 32

export const PDF_POINTS_PER_INCH = 72
const FALLBACK_PAGE_ASPECT_RATIO = 1.414
const VISIBILITY_MARGIN = 200

export interface ViewerPageDimensions {
  width: number
  height: number
}

export type FitZoomMode = 'fit-width' | 'fit-page'

export function getPageDisplayWidth(
  dimensions: ViewerPageDimensions | undefined,
  viewerWidth: number,
  zoomLevel: number
): number {
  if (!dimensions) return Math.max(200, viewerWidth - VIEWER_PADDING * 2)
  const ptToPx = (BASE_DPI * zoomLevel) / PDF_POINTS_PER_INCH
  return Math.round(dimensions.width * ptToPx)
}

export function getPageDisplayHeight(
  dimensions: ViewerPageDimensions | undefined,
  fallbackWidth: number,
  zoomLevel: number
): number {
  if (!dimensions) return Math.round(fallbackWidth * FALLBACK_PAGE_ASPECT_RATIO)
  const ptToPx = (BASE_DPI * zoomLevel) / PDF_POINTS_PER_INCH
  return Math.round(dimensions.height * ptToPx)
}

export function getFitZoom(
  mode: FitZoomMode,
  page: ViewerPageDimensions | undefined,
  viewerWidth: number,
  viewerHeight: number
): number | null {
  if (!page) return null

  const availableWidth = viewerWidth - VIEWER_PADDING * 2
  const availableHeight = viewerHeight - VIEWER_PADDING * 2
  const ptToPx = BASE_DPI / PDF_POINTS_PER_INCH
  const pageNativeWidth = page.width * ptToPx
  const pageNativeHeight = page.height * ptToPx

  if (mode === 'fit-width') {
    return availableWidth / pageNativeWidth
  }

  return Math.min(availableWidth / pageNativeWidth, availableHeight / pageNativeHeight)
}

export function getPageScrollTop(
  pageNumber: number,
  getPageHeight: (pageIndex: number) => number
): number {
  let top = VIEWER_PADDING
  for (let i = 0; i < pageNumber - 1; i++) {
    top += getPageHeight(i) + PAGE_GAP
  }
  return top
}

export interface VisiblePagesInput {
  pageCount: number
  scrollTop: number
  viewerHeight: number
  getPageHeight: (pageIndex: number) => number
}

export function getVisiblePages(input: VisiblePagesInput): Set<number> {
  const { pageCount, scrollTop, viewerHeight, getPageHeight } = input
  const scrollBottom = scrollTop + viewerHeight
  const visiblePages = new Set<number>()

  let accumulatedHeight = VIEWER_PADDING
  for (let pageIndex = 0; pageIndex < pageCount; pageIndex++) {
    const pageHeight = getPageHeight(pageIndex)
    const pageTop = accumulatedHeight
    const pageBottom = accumulatedHeight + pageHeight

    if (
      pageBottom >= scrollTop - VISIBILITY_MARGIN &&
      pageTop <= scrollBottom + VISIBILITY_MARGIN
    ) {
      visiblePages.add(pageIndex)
    }

    accumulatedHeight += pageHeight + PAGE_GAP
  }

  const orderedVisible = Array.from(visiblePages).sort((a, b) => a - b)
  if (orderedVisible.length === 0) return visiblePages

  const minVisible = Math.max(0, orderedVisible[0] - RENDER_BUFFER)
  const maxVisible = Math.min(
    pageCount - 1,
    orderedVisible[orderedVisible.length - 1] + RENDER_BUFFER
  )
  for (let pageIndex = minVisible; pageIndex <= maxVisible; pageIndex++) {
    visiblePages.add(pageIndex)
  }

  return visiblePages
}

export function getViewportCenterPage(input: VisiblePagesInput): number {
  const { pageCount, scrollTop, viewerHeight, getPageHeight } = input
  const viewportCenter = scrollTop + viewerHeight / 2
  let accumulatedHeight = VIEWER_PADDING

  for (let pageIndex = 0; pageIndex < pageCount; pageIndex++) {
    const pageHeight = getPageHeight(pageIndex)
    if (viewportCenter < accumulatedHeight + pageHeight) {
      return pageIndex + 1
    }
    accumulatedHeight += pageHeight + PAGE_GAP
  }

  return pageCount
}
