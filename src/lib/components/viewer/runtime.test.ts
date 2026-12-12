// @vitest-environment happy-dom

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { mount, unmount } from 'svelte'
import { documentStore, formStore } from '$lib/stores/app.js'
import { searchStore } from '$lib/stores/ui/index.js'
import {
  getPageDimensions,
  extractPageTextLayer,
  renderThumbnail,
  searchDocument,
} from '$lib/api/pdf/index.js'
import type { PdfFormField, SearchResult } from '$lib/api/pdf/index.js'
import Viewer from '../Viewer.svelte'
import { PRINT_CLEANUP_EVENT, PRINT_PREPARE_EVENT, PRINT_READY_EVENT } from '../print-events.js'
import { printDocument } from '../toolbar/actions.js'
import { retainViewerPages } from './runtime.js'

vi.mock('svelte/reactivity', () =>
  vi.importActual('/node_modules/svelte/src/reactivity/index-client.js')
)

vi.mock('$lib/stores/app.js', async () => {
  const { SvelteMap } = await import('svelte/reactivity')
  const state = new SvelteMap([
    ['docId', 'doc-1'],
    ['page', 1],
    ['zoom', 1],
  ] as Array<[string, string | number]>)

  return {
    documentStore: {
      get activeDocument() {
        return { docId: state.get('docId') }
      },
      get currentPage() {
        return state.get('page')
      },
      pageCount: 1000,
      zoomMode: 'custom',
      get zoomLevel() {
        return state.get('zoom')
      },
      setZoom(zoom: number) {
        state.set('zoom', zoom)
      },
      setPage(page: number) {
        state.set('page', page)
      },
      setActiveDocument(docId: string) {
        state.set('docId', docId)
        state.set('page', 1)
      },
    },
    annotationStore: { forPage: () => [], selectedId: null },
    formStore: { fields: [], fieldsByPage: new Map(), isLoading: false },
  }
})

vi.mock('$lib/stores/settings/index.js', () => ({ settingsStore: {} }))
vi.mock('$lib/stores/ui/index.js', async () => {
  const { createSearchStore } = await import('$lib/stores/ui/searchStore.svelte.js')
  return { searchStore: createSearchStore() }
})
vi.mock('$lib/api/pdf/index.js', () => ({
  getPageDimensions: vi.fn(),
  extractPageTextLayer: vi.fn(),
  renderThumbnail: vi.fn(),
  searchDocument: vi.fn(),
}))

const LETTER = { width: 612, height: 792 }
const dimensions = vi.mocked(getPageDimensions)
const loadText = vi.mocked(extractPageTextLayer)
const renderImage = vi.mocked(renderThumbnail)
const findText = vi.mocked(searchDocument)

function imageForPage(index: number): HTMLImageElement | null {
  return document.querySelector(`[data-page-index="${index}"] > .page-frame > .page-image`)
}

function printImageForPage(index: number): HTMLImageElement | null {
  return document.querySelector(`[data-page-index="${index}"] > .page-frame > .page-print-image`)
}

function searchInput(): HTMLInputElement {
  return document.querySelector<HTMLInputElement>('.search-input')!
}

function typeSearch(query: string): void {
  const input = searchInput()
  input.value = query
  input.dispatchEvent(new Event('input', { bubbles: true }))
}

function searchHit(pageIndex: number, text = 'needle'): SearchResult {
  return { pageIndex, text, bounds: [{ x: 10, y: 10, width: 15, height: 12 }] }
}

function deferred<T>(): { promise: Promise<T>; resolve: (value: T) => void } {
  let resolve!: (value: T) => void
  const promise = new Promise<T>(fulfill => {
    resolve = fulfill
  })
  return { promise, resolve }
}

function printField(
  name: string,
  fieldType: PdfFormField['fieldType'],
  widget: PdfFormField['widgets'][number]
): PdfFormField {
  return {
    name,
    label: name,
    fieldType,
    value: '',
    readOnly: true,
    required: false,
    multiline: false,
    maxLength: null,
    options: [],
    widgets: [widget],
  }
}

describe('viewer large document resource scheduling', () => {
  let component: ReturnType<typeof mount>

  beforeEach(() => {
    vi.useFakeTimers()
    vi.stubGlobal('requestAnimationFrame', (callback: FrameRequestCallback) =>
      setTimeout(() => callback(Date.now()), 1)
    )
    vi.stubGlobal(
      'ResizeObserver',
      class {
        observe() {}
        disconnect() {}
      }
    )
    documentStore.setActiveDocument('doc-1')
    documentStore.setZoom(1)
    searchStore.closeSearch()
    searchStore.setSearchQuery('')
    if (searchStore.search.caseSensitive) searchStore.toggleCaseSensitive()
    findText.mockReset().mockResolvedValue([])
    dimensions.mockReset().mockResolvedValue(LETTER)
    renderImage.mockReset().mockImplementation(async (id, index) => btoa(`${id}:${index}`))
    formStore.fields = []
    formStore.fieldsByPage.clear()
    loadText.mockReset().mockImplementation(async (_id, index) => ({
      pageIndex: index,
      spans: [{ text: String(index), bounds: { x: 0, y: 0, width: 5, height: 5 } }],
    }))
    component = mount(Viewer, { target: document.body })
  })

  afterEach(async () => {
    await unmount(component)
    vi.useRealTimers()
    vi.unstubAllGlobals()
    document.body.replaceChildren()
  })

  it('renders a far jump before any background dimension timer fires', async () => {
    await vi.advanceTimersByTimeAsync(0)
    expect(imageForPage(0)).not.toBeNull()
    dimensions.mockClear()

    documentStore.setPage(1000)
    await vi.advanceTimersByTimeAsync(0)

    expect(dimensions.mock.calls[0]).toEqual(['doc-1', 999])
    expect(dimensions.mock.calls.length).toBeLessThan(8)
    expect(imageForPage(999)).not.toBeNull()
    expect(imageForPage(0)).toBeNull()
  })

  it('releases offscreen image and text resources when revisiting pages', async () => {
    await vi.advanceTimersByTimeAsync(0)
    expect(renderImage).toHaveBeenCalledWith('doc-1', 0, 816)
    expect(loadText).toHaveBeenCalledWith('doc-1', 0)
    renderImage.mockClear()
    loadText.mockClear()

    documentStore.setPage(60)
    await vi.advanceTimersByTimeAsync(0)
    expect(imageForPage(0)).toBeNull()
    expect(imageForPage(59)).not.toBeNull()

    documentStore.setPage(1)
    await vi.advanceTimersByTimeAsync(0)
    expect(imageForPage(0)).not.toBeNull()
    expect(renderImage).toHaveBeenCalledWith('doc-1', 0, 816)
    expect(loadText).toHaveBeenCalledWith('doc-1', 0)
  })

  it('drops an old tab’s queued work and waits for its one in-flight request', async () => {
    await vi.advanceTimersByTimeAsync(0)
    const background = deferred<typeof LETTER>()
    dimensions.mockImplementation(id =>
      id === 'doc-1' ? background.promise : Promise.resolve(LETTER)
    )
    dimensions.mockClear()
    await vi.advanceTimersByTimeAsync(32)
    expect(dimensions.mock.calls).toEqual([['doc-1', 2]])

    documentStore.setActiveDocument('doc-2')
    await vi.advanceTimersByTimeAsync(0)
    expect(dimensions.mock.calls).toEqual([['doc-1', 2]])
    expect(imageForPage(0)).toBeNull()

    background.resolve({ width: 320, height: 500 })
    await vi.advanceTimersByTimeAsync(64)
    expect(dimensions.mock.calls.filter(([id]) => id === 'doc-1')).toEqual([['doc-1', 2]])
    expect(imageForPage(0)?.getAttribute('src')).toEqual(`data:image/png;base64,${btoa('doc-2:0')}`)
  })

  it('discards a late image result after scrolling away', async () => {
    const heldImage = deferred<string>()
    renderImage.mockImplementationOnce(() => heldImage.promise)
    await vi.advanceTimersByTimeAsync(0)
    expect(renderImage).toHaveBeenCalledWith('doc-1', 0, 816)
    documentStore.setPage(60)
    await vi.advanceTimersByTimeAsync(0)

    heldImage.resolve(btoa('old-image'))
    await vi.advanceTimersByTimeAsync(0)
    expect(imageForPage(0)).toBeNull()
    expect(imageForPage(59)).not.toBeNull()

    documentStore.setPage(1)
    await vi.advanceTimersByTimeAsync(0)
    expect(imageForPage(0)?.getAttribute('src')).toEqual(`data:image/png;base64,${btoa('doc-1:0')}`)
  })

  it('does not prepare a potentially stale print image while form metadata is loading', async () => {
    await vi.advanceTimersByTimeAsync(0)
    formStore.isLoading = true
    const ready = vi.fn()
    window.addEventListener(PRINT_READY_EVENT, ready, { once: true })
    try {
      const requestId = 'pending-fields'
      window.dispatchEvent(
        new CustomEvent(PRINT_PREPARE_EVENT, {
          cancelable: true,
          detail: { requestId, pageIndices: [0] },
        })
      )
      expect(ready).toHaveBeenCalledWith(
        expect.objectContaining({ detail: { requestId, ok: false } })
      )
      expect(printImageForPage(0)).toBeNull()
    } finally {
      formStore.isLoading = false
      window.removeEventListener(PRINT_READY_EVENT, ready)
    }
  })

  it.each(['clipped widget', 'overlapping signature'] as const)(
    'reports a selected page with a %s and permits an unaffected selection',
    async scenario => {
      await vi.advanceTimersByTimeAsync(0)
      const affectedIndex = 400
      const pageNumber = affectedIndex + 1
      const widget = {
        pageIndex: affectedIndex,
        rect: { left: 595, right: 612, top: 650, bottom: 620 },
        rotation: 0 as const,
        exportValue: null,
      }
      const field = printField('Widened print value', 'text', {
        ...widget,
        clipped: scenario === 'clipped widget',
      })
      const signature = printField('Signature', 'signature', {
        ...widget,
        rect: { left: 585, right: 605, top: 640, bottom: 610 },
      })
      formStore.fields = scenario === 'clipped widget' ? [field] : [field, signature]
      formStore.fieldsByPage.set(affectedIndex, [field])

      const toastError = vi.fn()
      const context = { toastStore: { toastError, toastSuccess: vi.fn() }, t: (key: string) => key }
      const print = (pageRanges: { start: number; end: number }[]) =>
        printDocument(context, { pageRanges, fitMode: 'actual-size', scalePercent: 100 })
      const browserPrint = vi.spyOn(window, 'print').mockImplementation(() => undefined)
      try {
        await expect(
          print([
            { start: 5, end: 5 },
            { start: pageNumber, end: pageNumber },
          ])
        ).resolves.toBe(false)
        expect(toastError).toHaveBeenCalledExactlyOnceWith(
          scenario === 'clipped widget' ? 'forms.printClipped' : 'forms.printOverlap'
        )
        expect(browserPrint).not.toHaveBeenCalled()
        expect(printImageForPage(4)).toBeNull()
        expect(printImageForPage(affectedIndex)).toBeNull()

        const safePrint = print([{ start: 5, end: 5 }])
        await vi.advanceTimersByTimeAsync(20)
        await expect(safePrint).resolves.toBe(true)
        expect(browserPrint).toHaveBeenCalledOnce()
        expect(printImageForPage(4)).not.toBeNull()
        expect(printImageForPage(affectedIndex)).toBeNull()
      } finally {
        window.dispatchEvent(new Event('afterprint'))
        browserPrint.mockRestore()
      }
    }
  )

  it('releases the queue and ignores a cancelled print when frame callbacks stop', async () => {
    await vi.advanceTimersByTimeAsync(0)
    vi.stubGlobal('requestAnimationFrame', () => 42)
    const cancelFrame = vi.fn()
    vi.stubGlobal('cancelAnimationFrame', cancelFrame)
    const ready = vi.fn()
    window.addEventListener(PRINT_READY_EVENT, ready)
    const prepare = (requestId: string) =>
      window.dispatchEvent(
        new CustomEvent(PRINT_PREPARE_EVENT, {
          cancelable: true,
          detail: { requestId, pageIndices: [5] },
        })
      )
    try {
      prepare('cancel')
      await vi.advanceTimersByTimeAsync(10)
      expect(printImageForPage(5)).not.toBeNull()
      window.dispatchEvent(new Event(PRINT_CLEANUP_EVENT))
      prepare('retry')
      await vi.advanceTimersByTimeAsync(300)
      expect(ready.mock.calls.map(([event]) => event.detail)).toEqual([
        { requestId: 'cancel', ok: false },
        { requestId: 'retry', ok: true },
      ])
      expect(cancelFrame).toHaveBeenCalledWith(42)
      expect(printImageForPage(5)).not.toBeNull()
    } finally {
      window.removeEventListener(PRINT_READY_EVENT, ready)
      window.dispatchEvent(new Event(PRINT_CLEANUP_EVENT))
    }
  })

  it('pins only requested offscreen print images until print cleanup', async () => {
    await vi.advanceTimersByTimeAsync(0)
    const ready = vi.fn()
    window.addEventListener(PRINT_READY_EVENT, ready, { once: true })
    const requestId = 'print-two-distant-pages'
    window.dispatchEvent(
      new CustomEvent(PRINT_PREPARE_EVENT, {
        cancelable: true,
        detail: { requestId, pageIndices: [400, 999] },
      })
    )
    await vi.advanceTimersByTimeAsync(20)
    expect(ready).toHaveBeenCalledWith(expect.objectContaining({ detail: { requestId, ok: true } }))
    expect(printImageForPage(400)).not.toBeNull()
    expect(printImageForPage(999)).not.toBeNull()
    expect(imageForPage(400)).toBeNull()
    expect(imageForPage(999)).toBeNull()
    expect(document.querySelector('.page-spacer[data-page-index="500"]')).not.toBeNull()

    window.dispatchEvent(new Event(PRINT_CLEANUP_EVENT))
    await vi.advanceTimersByTimeAsync(0)
    expect(printImageForPage(400)).toBeNull()
    expect(printImageForPage(999)).toBeNull()
    expect(imageForPage(0)).not.toBeNull()
  })

  it('keeps preparing while pages are completing, even beyond eight seconds', async () => {
    await vi.advanceTimersByTimeAsync(0)
    const browserPrint = vi.spyOn(window, 'print').mockImplementation(() => undefined)
    const toastError = vi.fn()
    const first = deferred<string>()
    const last = deferred<string>()
    renderImage.mockReturnValueOnce(first.promise).mockReturnValueOnce(last.promise)
    try {
      const printed = printDocument(
        { toastStore: { toastError, toastSuccess: vi.fn() }, t: key => key },
        { pageRanges: [{ start: 8, end: 9 }], fitMode: 'fit-page', scalePercent: 100 }
      )
      await vi.advanceTimersByTimeAsync(5500)
      first.resolve(btoa('first raster'))
      await vi.advanceTimersByTimeAsync(5500)
      expect(printImageForPage(7)).not.toBeNull()
      expect(browserPrint).not.toHaveBeenCalled()
      last.resolve(btoa('last raster'))
      await vi.advanceTimersByTimeAsync(20)
      await expect(printed).resolves.toBe(true)
      expect(browserPrint).toHaveBeenCalledOnce()
      expect(toastError).not.toHaveBeenCalled()
    } finally {
      window.dispatchEvent(new Event('afterprint'))
      browserPrint.mockRestore()
    }
  })

  it.each(['cancel', 'stall'])(
    'cleans up a pending print after %s and ignores a late raster',
    async outcome => {
      await vi.advanceTimersByTimeAsync(0)
      const browserPrint = vi.spyOn(window, 'print').mockImplementation(() => undefined)
      const toastError = vi.fn()
      const late = deferred<string>()
      renderImage.mockResolvedValueOnce(btoa('ready')).mockReturnValueOnce(late.promise)
      const controller = new AbortController()
      try {
        const printed = printDocument(
          { toastStore: { toastError, toastSuccess: vi.fn() }, t: key => key },
          { pageRanges: [{ start: 8, end: 9 }], fitMode: 'fit-page', scalePercent: 100 },
          controller.signal
        )
        await vi.advanceTimersByTimeAsync(100)
        expect(printImageForPage(7)).not.toBeNull()
        if (outcome === 'cancel') controller.abort()
        else await vi.advanceTimersByTimeAsync(8000)
        await expect(printed).resolves.toBe(false)
        late.resolve(btoa('stale'))
        await vi.advanceTimersByTimeAsync(50)
        expect(printImageForPage(7)).toBeNull()
        expect(printImageForPage(8)).toBeNull()
        expect(browserPrint).not.toHaveBeenCalled()
        expect(toastError).toHaveBeenCalledTimes(outcome === 'cancel' ? 0 : 1)
      } finally {
        browserPrint.mockRestore()
      }
    }
  )

  it('releases print frames when the system print handoff throws', async () => {
    await vi.advanceTimersByTimeAsync(0)
    const browserPrint = vi.spyOn(window, 'print').mockImplementation(() => {
      throw new Error('system print failed')
    })
    try {
      const printed = printDocument(
        { toastStore: { toastError: vi.fn(), toastSuccess: vi.fn() }, t: key => key },
        { pageRanges: [{ start: 1, end: 1 }], fitMode: 'fit-page', scalePercent: 100 }
      )
      const rejected = expect(printed).rejects.toThrow('system print failed')
      await vi.advanceTimersByTimeAsync(20)
      await rejected
      expect(printImageForPage(0)).toBeNull()
      expect(document.documentElement.dataset.printFit).toBeUndefined()
      expect(document.querySelector('[data-print-hidden]')).toBeNull()
    } finally {
      browserPrint.mockRestore()
    }
  })

  it('prepares an already visible page for print at normal density when zoomed out', async () => {
    documentStore.setZoom(0.1)
    await vi.advanceTimersByTimeAsync(0)
    expect(renderImage).toHaveBeenCalledWith('doc-1', 0, 82)
    const originalImage = imageForPage(0)
    const originalSrc = originalImage?.getAttribute('src')
    expect(originalSrc).toBeTruthy()

    renderImage.mockClear().mockResolvedValueOnce(btoa('print preview'))
    const browserPrint = vi.spyOn(window, 'print').mockImplementation(() => undefined)
    try {
      const printed = printDocument(
        { toastStore: { toastError: vi.fn(), toastSuccess: vi.fn() }, t: key => key },
        { pageRanges: [{ start: 1, end: 1 }], fitMode: 'actual-size', scalePercent: 100 }
      )
      await vi.advanceTimersByTimeAsync(20)
      await expect(printed).resolves.toBe(true)
      expect(renderImage).toHaveBeenCalledWith('doc-1', 0, 816)
      expect(browserPrint).toHaveBeenCalledOnce()
      expect(printImageForPage(0)?.getAttribute('src')).toBe(
        `data:image/png;base64,${btoa('print preview')}`
      )
      expect(imageForPage(0)).toBe(originalImage)
      expect(imageForPage(0)?.getAttribute('src')).toBe(originalSrc)

      window.dispatchEvent(new Event('afterprint'))
      await vi.advanceTimersByTimeAsync(0)
      expect(printImageForPage(0)).toBeNull()
      expect(imageForPage(0)?.getAttribute('src')).toBe(originalSrc)
    } finally {
      browserPrint.mockRestore()
    }
  })

  it('cancels the old tab’s active search and publishes only the new tab’s results', async () => {
    const oldSearch = deferred<SearchResult[]>()
    findText.mockImplementation((id, query) => {
      if (!query) return Promise.resolve([])
      return id === 'doc-1' ? oldSearch.promise : Promise.resolve([searchHit(2)])
    })
    searchStore.openSearch()
    await vi.advanceTimersByTimeAsync(0)
    typeSearch('needle')
    await vi.advanceTimersByTimeAsync(300)
    expect(searchStore.search.isSearching).toBe(true)

    documentStore.setActiveDocument('doc-2')
    await vi.advanceTimersByTimeAsync(0)
    expect(findText.mock.calls.map(args => args.slice(0, 3))).toEqual([
      ['doc-1', 'needle', false],
      ['doc-1', '', false],
      ['doc-2', 'needle', false],
    ])
    expect(searchStore.search.isSearching).toBe(false)
    expect(searchStore.search.totalMatches).toBe(1)
    expect(documentStore.currentPage).toBe(3)

    oldSearch.resolve([searchHit(8), searchHit(9)])
    await vi.advanceTimersByTimeAsync(0)
    expect(searchStore.search.totalMatches).toBe(1)
    expect(documentStore.currentPage).toBe(3)
  })

  it('does not replay a queued query after switching tabs', async () => {
    searchStore.openSearch()
    await vi.advanceTimersByTimeAsync(0)
    typeSearch('needle')
    documentStore.setActiveDocument('doc-2')
    await vi.advanceTimersByTimeAsync(350)

    expect(findText.mock.calls.map(args => args.slice(0, 3))).toEqual([['doc-2', 'needle', false]])
    expect(searchStore.search.isSearching).toBe(false)
  })

  it('cancels queued and running work when the query is cleared', async () => {
    searchStore.openSearch()
    await vi.advanceTimersByTimeAsync(0)
    typeSearch('queued')
    typeSearch('')
    await vi.advanceTimersByTimeAsync(350)
    expect(findText).not.toHaveBeenCalled()

    const heldSearch = deferred<SearchResult[]>()
    findText.mockImplementationOnce(() => heldSearch.promise)
    typeSearch('needle')
    await vi.advanceTimersByTimeAsync(300)
    typeSearch('')
    heldSearch.resolve([searchHit(4)])
    await vi.advanceTimersByTimeAsync(0)

    expect(findText.mock.calls.map(args => args.slice(0, 3))).toEqual([
      ['doc-1', 'needle', false],
      ['doc-1', '', false],
    ])
    expect(searchStore.search.isSearching).toBe(false)
    expect(searchStore.search.totalMatches).toBe(0)
    expect(documentStore.currentPage).toBe(1)
  })

  it('disposes the queued query when the search panel closes', async () => {
    searchStore.openSearch()
    await vi.advanceTimersByTimeAsync(0)
    typeSearch('queued')
    searchInput().dispatchEvent(new KeyboardEvent('keydown', { key: 'Escape', bubbles: true }))
    await vi.advanceTimersByTimeAsync(350)

    expect(findText).not.toHaveBeenCalled()
    expect(document.querySelector('.search-input')).toBeNull()
    expect(searchStore.search.isSearching).toBe(false)
  })

  it('uses the latest case setting without replaying the pre-toggle query', async () => {
    searchStore.openSearch()
    await vi.advanceTimersByTimeAsync(0)
    typeSearch('Needle')
    document.querySelector<HTMLButtonElement>('.search-option-btn')!.click()
    await vi.advanceTimersByTimeAsync(350)

    expect(findText.mock.calls.map(args => args.slice(0, 3))).toEqual([['doc-1', 'Needle', true]])
    expect(searchStore.search.isSearching).toBe(false)
  })

  it('bounds retained resource entries to the current viewport and explicit pins', () => {
    const resources = new Map(Array.from({ length: 60 }, (_, index) => [index, { page: index }]))
    retainViewerPages(resources, new Set([30, 31, 32]), new Set([59]))
    expect([...resources.keys()]).toEqual([30, 31, 32, 59])

    retainViewerPages(resources, new Set([30, 31, 32]))
    expect([...resources.keys()]).toEqual([30, 31, 32])
  })
})
