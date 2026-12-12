import type { PageDimensions } from '$lib/api/pdf/types.js'
import { clamp } from '$lib/utils/core/numbers.js'
import { getFitZoom, getViewportCenterPage, getVisiblePages, type FitZoomMode } from './geometry.js'

export type ViewerPageRenderState = string | 'loading' | 'error'
export type ViewerZoomMode = FitZoomMode | 'custom'

type ViewerWork = () => Promise<void>

/** A single worker prioritizes the latest viewport over its background scan. */
export function createViewerWorkQueue(
  readForeground: () => ViewerWork | undefined,
  readBackground: () => ViewerWork | undefined,
  backgroundDelayMs: number
): { wake: () => void; stop: () => void } {
  let running = false
  let stopped = false
  let timer: ReturnType<typeof setTimeout> | undefined

  function cancelBackgroundTimer(): void {
    clearTimeout(timer)
    timer = undefined
  }

  function start(work: ViewerWork): void {
    running = true
    void work().finally(() => {
      running = false
      wake()
    })
  }

  function wake(): void {
    if (stopped || running) return
    const foreground = readForeground()
    if (foreground) {
      cancelBackgroundTimer()
      start(foreground)
      return
    }

    if (timer !== undefined || !readBackground()) return
    timer = setTimeout(() => {
      timer = undefined
      const work = readForeground() ?? readBackground()
      if (work) start(work)
    }, backgroundDelayMs)
  }

  return {
    wake,
    stop() {
      stopped = true
      cancelBackgroundTimer()
    },
  }
}

/** Release resource values as soon as the viewport no longer needs them. */
export function retainViewerPages<T>(
  pages: Map<number, T>,
  visible: ReadonlySet<number>,
  pinned?: ReadonlySet<number>
): void {
  for (const index of pages.keys()) {
    if (!visible.has(index) && !pinned?.has(index)) pages.delete(index)
  }
}

export function canRenderViewerPage(
  dimensions: PageDimensions | null | undefined
): dimensions is PageDimensions {
  return (
    dimensions != null &&
    Number.isFinite(dimensions.width) &&
    Number.isFinite(dimensions.height) &&
    dimensions.width > 0 &&
    dimensions.height > 0
  )
}

export function hasViewerSizeChanged(
  currentWidth: number,
  currentHeight: number,
  nextWidth: number,
  nextHeight: number
): boolean {
  return Math.abs(currentWidth - nextWidth) >= 1 || Math.abs(currentHeight - nextHeight) >= 1
}

export interface FitZoomRequest {
  readonly mode: ViewerZoomMode
  readonly pageDimensions: readonly (PageDimensions | undefined)[]
  readonly viewerWidth: number
  readonly viewerHeight: number
}

export function resolveFitZoom(request: FitZoomRequest): number | null {
  if (request.mode !== 'fit-width' && request.mode !== 'fit-page') {
    return null
  }

  const firstPage = request.pageDimensions[0]
  if (!firstPage) {
    return null
  }

  const nextZoom = getFitZoom(request.mode, firstPage, request.viewerWidth, request.viewerHeight)
  return nextZoom == null ? null : clamp(nextZoom, 0.1, 10)
}

export interface VisiblePageRequest {
  readonly pageCount: number
  readonly scrollTop: number
  readonly viewerHeight: number
  readonly getPageHeight: (pageIndex: number) => number
}

export function resolveVisibleViewerPages(request: VisiblePageRequest): Set<number> {
  return getVisiblePages(request)
}

export function resolveViewportCurrentPage(request: VisiblePageRequest): number {
  return getViewportCenterPage(request)
}

export interface PageVisibilityRequest {
  readonly page: number
  readonly scrollTop: number
  readonly viewerHeight: number
  readonly getPageHeight: (pageIndex: number) => number
  readonly getPageScrollTop: (page: number, getPageHeight: (pageIndex: number) => number) => number
}

export function isPageVisibleInViewport(request: PageVisibilityRequest): boolean {
  const scrollTargetY = request.getPageScrollTop(request.page, request.getPageHeight)
  return (
    scrollTargetY >= request.scrollTop &&
    scrollTargetY + request.getPageHeight(request.page - 1) <=
      request.scrollTop + request.viewerHeight
  )
}
