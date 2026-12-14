// @vitest-environment happy-dom

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { mount, tick, unmount } from 'svelte'
import Toolbar from './Toolbar.svelte'
import type { Annotation, AnnotationInput } from '$lib/api/annotations/index.js'
import { flattenPdf, getPageDimensions } from '$lib/api/pdf/index.js'
import { save } from '@tauri-apps/plugin-dialog'
import {
  decodeSignatureAnnotationContent,
  encodeSignatureAnnotationContent,
} from '$lib/signatures/signature-content.js'

const { documentStoreMock, annotationStoreMock } = vi.hoisted(() => ({
  documentStoreMock: {
    hasDocument: true,
    activeDocument: {
      docId: 'doc-1',
      fileName: 'source.pdf',
    },
    pageCount: 3,
    currentPage: 1,
    zoomLevel: 1,
    zoomMode: 'fit-width',
    subscribeActiveDocument: vi.fn((listener: (id: string | null) => void) => {
      listener('doc-1')
      return () => {}
    }),
    prevPage: vi.fn(),
    nextPage: vi.fn(),
    zoomIn: vi.fn(),
    zoomOut: vi.fn(),
  },
  annotationStoreMock: {
    currentDocId: 'doc-1',
    items: [] as Annotation[],
    selectedId: null as string | null,
    createAnnotation: vi.fn<(_: AnnotationInput) => Promise<Annotation>>(),
    createAnnotations: vi.fn(),
    deleteSelected: vi.fn(),
  },
}))

const { pdfApiMocks, openDialogMock, saveDialogMock, shellStoreMock, toastStoreMock } = vi.hoisted(
  () => ({
    pdfApiMocks: {
      applyRedactions: vi.fn(),
      analyzeOcrPages: vi.fn(),
      convertImagesToPdf: vi.fn(),
      convertTextFileToPdf: vi.fn(),
      deletePages: vi.fn(),
      exportOcrSearchablePdf: vi.fn(),
      exportOcrText: vi.fn(),
      exportPageAsImage: vi.fn(),
      exportPagesAsImageBatch: vi.fn(),
      exportPdfToDocx: vi.fn(),
      exportTablesToCsv: vi.fn(),
      exportText: vi.fn(),
      exportTextAsFormat: vi.fn(),
      flattenPdf: vi.fn(),
      getPageDimensions: vi.fn(),
      inspectDocumentMetadata: vi.fn(),
      inspectOcrAvailability: vi.fn(),
      ocrPageText: vi.fn(),
      optimizePdfLossless: vi.fn(),
      rotatePages: vi.fn(),
      scrubDocumentMetadata: vi.fn(),
      searchRedactionTargets: vi.fn(),
      updateDocumentMetadata: vi.fn(),
    },
    openDialogMock: vi.fn(),
    saveDialogMock: vi.fn(),
    shellStoreMock: {
      openModal: vi.fn(),
      toggleSidebar: vi.fn(),
      setLoading: vi.fn(),
      clearLoading: vi.fn(),
    },
    toastStoreMock: {
      toastError: vi.fn(),
      toastSuccess: vi.fn(),
    },
  })
)

const printDocumentMock = vi.hoisted(() =>
  vi.fn<(context: unknown, options: unknown, signal: AbortSignal) => Promise<boolean>>()
)

vi.mock('./toolbar/actions.js', async importOriginal => ({
  ...(await importOriginal<typeof import('./toolbar/actions.js')>()),
  printDocument: printDocumentMock,
}))

vi.mock('@tauri-apps/plugin-dialog', () => ({
  open: openDialogMock,
  save: saveDialogMock,
}))

vi.mock('$lib/api/pdf/index.js', () => pdfApiMocks)

vi.mock('$lib/stores/app.js', () => ({
  documentStore: documentStoreMock,
  annotationStore: annotationStoreMock,
}))

vi.mock('$lib/stores/annotations/annotationToolStore.js', () => ({
  ANNOTATION_COLORS: [{ name: 'Red', hex: '#8A1F11' }],
  annotationToolStore: {
    activeTool: 'select',
    activeColor: '#8A1F11',
  },
}))

vi.mock('$lib/stores/ui/index.js', () => ({
  searchStore: {
    search: { isOpen: false },
    openSearch: vi.fn(),
    closeSearch: vi.fn(),
  },
  shellStore: shellStoreMock,
  toastStore: toastStoreMock,
}))

vi.mock('$lib/stores/settings/index.js', () => ({
  settingsStore: {
    effectiveTheme: 'light',
    setTheme: vi.fn(),
  },
}))

vi.mock('$lib/i18n/index.js', () => ({
  t: (key: string) => key,
}))

function flushPromises(): Promise<void> {
  return new Promise(resolve => setTimeout(resolve, 0))
}

function mountToolbar(): object {
  return mount(Toolbar, {
    target: document.body,
    props: {
      onOpenFile: vi.fn(),
      onSaveFile: vi.fn(),
      onCloseFile: vi.fn(),
    },
  })
}

function findButton(label: string): HTMLButtonElement {
  const button = Array.from(document.querySelectorAll('button')).find(item =>
    item.textContent?.includes(label)
  )
  expect(button).toBeDefined()
  return button as HTMLButtonElement
}

function setInputValue(selector: string, value: string): void {
  const input = document.querySelector<HTMLInputElement>(selector)
  expect(input).not.toBeNull()
  input!.value = value
  input!.dispatchEvent(new Event('input', { bubbles: true }))
}

function setSelectValue(selector: string, value: string): void {
  const select = document.querySelector<HTMLSelectElement>(selector)
  expect(select).not.toBeNull()
  select!.value = value
  select!.dispatchEvent(new Event('change', { bubbles: true }))
}

function annotation(overrides: Partial<Annotation>): Annotation {
  return {
    id: 'ann-1',
    docId: 'doc-1',
    pageIndex: 0,
    annotationType: 'Rectangle',
    status: 'open',
    color: '#111111',
    content: null,
    bounds: { x: 72, y: 96, width: 120, height: 48 },
    replies: [],
    createdAt: '2026-07-02T12:00:00Z',
    updatedAt: '2026-07-02T12:00:00Z',
    ...overrides,
  }
}

beforeEach(() => {
  document.body.innerHTML = ''
  localStorage.clear()
  vi.clearAllMocks()
  printDocumentMock.mockReset()

  documentStoreMock.hasDocument = true
  documentStoreMock.activeDocument = {
    docId: 'doc-1',
    fileName: 'source.pdf',
  }
  documentStoreMock.pageCount = 3
  documentStoreMock.currentPage = 1

  annotationStoreMock.currentDocId = 'doc-1'
  annotationStoreMock.items = []
  annotationStoreMock.selectedId = null
  annotationStoreMock.createAnnotation.mockImplementation(async input => {
    const created = annotation({
      id: `created-${annotationStoreMock.items.length + 1}`,
      annotationType: input.annotationType,
      color: input.color ?? '#FFFF00',
      content: input.content ?? null,
      bounds: input.bounds,
      pageIndex: input.pageIndex,
    })
    annotationStoreMock.items = [...annotationStoreMock.items, created]
    annotationStoreMock.selectedId = created.id
    return created
  })

  pdfApiMocks.getPageDimensions.mockResolvedValue({ width: 612, height: 792 })
  pdfApiMocks.flattenPdf.mockResolvedValue({
    outputPath: '/tmp/source_flattened.pdf',
    placementCount: 1,
    annotationCount: 1,
    pageCount: 3,
  })
  saveDialogMock.mockResolvedValue('/tmp/source_flattened.pdf')
})

afterEach(() => {
  document.body.innerHTML = ''
  localStorage.clear()
})

it('uses the image format selector for both the current page and the full batch', async () => {
  const component = mountToolbar()
  saveDialogMock.mockResolvedValueOnce('source_page_1.tiff')
  openDialogMock.mockResolvedValueOnce('pages')
  pdfApiMocks.exportPagesAsImageBatch.mockResolvedValueOnce({ pageCount: 3 })
  await tick()
  setSelectValue('.image-format select', 'tiff')
  await tick()
  findButton('toolbar.export.currentPageImage').click()
  await flushPromises()
  expect(saveDialogMock.mock.calls[0][0].defaultPath).toBe('source_page_1.tiff')
  expect(pdfApiMocks.exportPageAsImage).toHaveBeenCalledWith(
    expect.objectContaining({ pageIndex: 0, format: 'tiff', outputPath: 'source_page_1.tiff' })
  )
  findButton('toolbar.export.imageBatch').click()
  await flushPromises()
  expect(pdfApiMocks.exportPagesAsImageBatch).toHaveBeenCalledWith(
    expect.objectContaining({ pageIndices: null, format: 'tiff', outputDir: 'pages' })
  )
  await unmount(component)
})

describe('Toolbar print preparation', () => {
  const printDialogSelector = '[aria-label="aria.toolbar.printOptions"]'

  async function openPrintDialog(): Promise<HTMLElement> {
    findButton('toolbar.print').click()
    await tick()
    const dialog = document.querySelector<HTMLElement>(printDialogSelector)
    expect(dialog).not.toBeNull()
    return dialog!
  }

  function printButton(dialog: HTMLElement): HTMLButtonElement {
    return dialog.querySelector<HTMLButtonElement>('.modal-footer .primary')!
  }

  function cancelButton(dialog: HTMLElement): HTMLButtonElement {
    return dialog.querySelector<HTMLButtonElement>('.modal-footer button:not(.primary)')!
  }

  it.each<{ label: string; dismiss: (dialog: HTMLElement) => void }>([
    {
      label: 'Escape',
      dismiss: dialog =>
        dialog.dispatchEvent(
          new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })
        ),
    },
    { label: 'Cancel', dismiss: dialog => cancelButton(dialog).click() },
    { label: 'backdrop click', dismiss: dialog => dialog.click() },
    {
      label: 'Close',
      dismiss: dialog =>
        dialog.querySelector<HTMLButtonElement>('[aria-label="actions.close"]')!.click(),
    },
  ])('aborts preparation on $label', async ({ dismiss }) => {
    printDocumentMock.mockImplementationOnce(
      (_context, _options, signal) =>
        new Promise(resolve => signal.addEventListener('abort', () => resolve(false)))
    )
    const component = mountToolbar()
    const dialog = await openPrintDialog()
    printButton(dialog).click()
    await tick()

    expect(printButton(dialog).disabled).toBe(true)
    expect(cancelButton(dialog).disabled).toBe(false)
    const signal = printDocumentMock.mock.calls[0][2]
    expect(signal.aborted).toBe(false)
    dismiss(dialog)
    await tick()

    expect(signal.aborted).toBe(true)
    expect(document.querySelector(printDialogSelector)).toBeNull()
    expect(toastStoreMock.toastError).not.toHaveBeenCalled()
    unmount(component)
  })

  it.each([true, false])(
    'ignores a canceled job returning %s during a newer preparation',
    async didPrint => {
      let finishCanceled!: (didPrint: boolean) => void
      let finishCurrent!: (didPrint: boolean) => void
      printDocumentMock
        .mockReturnValueOnce(
          new Promise(resolve => {
            finishCanceled = resolve
          })
        )
        .mockReturnValueOnce(
          new Promise(resolve => {
            finishCurrent = resolve
          })
        )
      const component = mountToolbar()
      const oldDialog = await openPrintDialog()
      printButton(oldDialog).click()
      await tick()
      cancelButton(oldDialog).click()
      await tick()

      const currentDialog = await openPrintDialog()
      printButton(currentDialog).click()
      await tick()
      const activeSignal = printDocumentMock.mock.calls[1][2]

      finishCanceled(didPrint)
      await flushPromises()
      expect(document.querySelector(printDialogSelector)).toBe(currentDialog)
      expect(printButton(currentDialog).disabled).toBe(true)
      expect(currentDialog.querySelector('[role="alert"]')).toBeNull()
      expect(activeSignal.aborted).toBe(false)
      expect(toastStoreMock.toastError).not.toHaveBeenCalled()

      finishCurrent(true)
      await flushPromises()
      expect(document.querySelector(printDialogSelector)).toBeNull()
      expect(activeSignal.aborted).toBe(false)
      unmount(component)
    }
  )
})

describe('Toolbar signing workflow', () => {
  it('saves a local text signature and places it as a resizable annotation', async () => {
    const component = mountToolbar()

    findButton('toolbar.insert.signInitials').click()
    await tick()
    setInputValue('#signature-label', 'Sam signature')
    setInputValue('#signature-text', 'Sam User')
    findButton('toolbar.signing.savePreset').click()
    await tick()

    expect(document.body.textContent).toContain('Sam signature')

    const placeButton = Array.from(document.querySelectorAll('button')).find(
      button => button.textContent?.trim() === 'toolbar.signing.place'
    ) as HTMLButtonElement | undefined
    expect(placeButton).toBeDefined()
    placeButton!.click()
    await flushPromises()
    await tick()

    expect(getPageDimensions).toHaveBeenCalledWith('doc-1', 0)
    expect(annotationStoreMock.createAnnotation).toHaveBeenCalledWith(
      expect.objectContaining({
        pageIndex: 0,
        annotationType: 'Stamp',
        color: '#111111',
        bounds: { x: 176, y: 360, width: 260, height: 72 },
      }),
      expect.objectContaining({ expectedDocId: 'doc-1', isCurrent: expect.any(Function) })
    )
    const payload = decodeSignatureAnnotationContent(
      annotationStoreMock.createAnnotation.mock.calls[0][0].content
    )
    expect(payload).toEqual(
      expect.objectContaining({
        kind: 'signature',
        mode: 'text',
        label: 'Sam signature',
        value: 'Sam User',
      })
    )

    unmount(component)
  })

  it('exports selected markup, signatures, headers, page numbers, and Bates through flattenPdf', async () => {
    annotationStoreMock.items = [
      annotation({
        id: 'sig-1',
        annotationType: 'Stamp',
        content: encodeSignatureAnnotationContent({
          kind: 'signature',
          mode: 'text',
          label: 'Signature',
          value: 'Sam User',
          opacity: null,
        }),
      }),
      annotation({ id: 'rect-1', annotationType: 'Rectangle' }),
    ]
    annotationStoreMock.selectedId = 'rect-1'
    const component = mountToolbar()

    findButton('toolbar.insert.signInitials').click()
    await tick()
    setSelectValue('#flatten-scope', 'selected')
    setInputValue('.header-footer-grid input[placeholder="toolbar.signing.headerLeft"]', 'Case 42')
    const batesCheckbox = Array.from(
      document.querySelectorAll<HTMLInputElement>('input[type="checkbox"]')
    ).find(input =>
      input.nextElementSibling?.textContent?.includes('toolbar.signing.batesNumbering')
    )
    expect(batesCheckbox).toBeDefined()
    batesCheckbox!.checked = true
    batesCheckbox!.dispatchEvent(new Event('change', { bubbles: true }))
    await tick()
    setInputValue('input[aria-label="aria.toolbar.batesPrefix"]', 'CASE-')
    setInputValue('input[aria-label="aria.toolbar.batesPages"]', '1,3')

    findButton('toolbar.signing.saveFlattenedCopy').click()
    await flushPromises()
    await tick()

    expect(save).toHaveBeenCalledWith({
      filters: [{ name: 'PDF Document', extensions: ['pdf'] }],
      defaultPath: 'source_flattened.pdf',
    })
    expect(flattenPdf).toHaveBeenCalledWith(
      expect.objectContaining({
        docId: 'doc-1',
        outputPath: '/tmp/source_flattened.pdf',
        placements: [
          expect.objectContaining({
            id: 'sig-1',
            kind: 'signatureText',
            text: 'Sam User',
          }),
        ],
        annotations: [
          expect.objectContaining({
            id: 'rect-1',
            annotationType: 'Rectangle',
          }),
        ],
        headerFooter: expect.objectContaining({
          headerLeft: 'Case 42',
          includePageNumbers: true,
          pageNumberFormat: 'Page {page} of {total}',
        }),
        bates: expect.objectContaining({
          enabled: true,
          prefix: 'CASE-',
          pageIndices: [0, 2],
        }),
      })
    )

    unmount(component)
  })
})

describe('Toolbar overlay tab isolation', () => {
  it('does not place a watermark when the tab changes during dimensions', async () => {
    pdfApiMocks.getPageDimensions.mockImplementationOnce(async () => {
      documentStoreMock.activeDocument = { docId: 'doc-2', fileName: 'other.pdf' }
      annotationStoreMock.currentDocId = 'doc-2'
      return { width: 612, height: 792 }
    })
    const component = mountToolbar()
    findButton('toolbar.insert.signInitials').click()
    await tick()
    findButton('toolbar.signing.placeOnAllPages').click()
    await flushPromises()
    expect(annotationStoreMock.createAnnotations).not.toHaveBeenCalled()
    expect(annotationStoreMock.createAnnotation).not.toHaveBeenCalled()
    unmount(component)
  })

  it('cancels the watermark if the user switches away and back before dimensions return', async () => {
    let notify!: (id: string | null) => void
    documentStoreMock.subscribeActiveDocument.mockImplementationOnce(listener => {
      notify = listener
      listener('doc-1')
      return () => {}
    })
    let resolve!: (value: { width: number; height: number }) => void
    pdfApiMocks.getPageDimensions.mockReturnValueOnce(
      new Promise(done => {
        resolve = done
      })
    )
    const component = mountToolbar()
    findButton('toolbar.insert.signInitials').click()
    await tick()
    findButton('toolbar.signing.placeOnAllPages').click()
    notify('doc-2')
    notify('doc-1')
    resolve({ width: 612, height: 792 })
    await flushPromises()
    expect(annotationStoreMock.createAnnotations).not.toHaveBeenCalled()
    unmount(component)
  })

  it('batches watermark writes with a guard bound to the original tab', async () => {
    const component = mountToolbar()
    findButton('toolbar.insert.signInitials').click()
    await tick()
    findButton('toolbar.signing.placeOnAllPages').click()
    await flushPromises()
    expect(annotationStoreMock.createAnnotations).toHaveBeenCalledTimes(1)
    const [inputs, options] = annotationStoreMock.createAnnotations.mock.calls[0]
    expect(inputs).toHaveLength(3)
    expect(options.expectedDocId).toBe('doc-1')
    expect(options.isCurrent()).toBe(true)
    documentStoreMock.activeDocument = { docId: 'doc-2', fileName: 'other.pdf' }
    expect(options.isCurrent()).toBe(false)
    unmount(component)
  })
})

describe('Toolbar redaction workflow', () => {
  it('discards delayed targets after switching away and back to the original tab', async () => {
    const prompt = vi.spyOn(window, 'prompt').mockReturnValueOnce('email')
    const dispose = vi.fn()
    let notify: ((id: string | null) => void) | undefined
    documentStoreMock.subscribeActiveDocument.mockImplementationOnce(listener => {
      notify = listener
      listener('doc-1')
      return dispose
    })
    const hits = [{ pageIndex: 0, text: 'marker@example.com', bounds: annotation({}).bounds }]
    let resolve!: (value: typeof hits) => void
    pdfApiMocks.searchRedactionTargets.mockReturnValueOnce(
      new Promise(done => {
        resolve = done
      })
    )
    const component = mountToolbar()

    findButton('toolbar.protect.searchAndMark').click()
    documentStoreMock.activeDocument = { docId: 'doc-2', fileName: 'other.pdf' }
    annotationStoreMock.currentDocId = 'doc-2'
    notify?.('doc-2')
    documentStoreMock.activeDocument = { docId: 'doc-1', fileName: 'source.pdf' }
    annotationStoreMock.currentDocId = 'doc-1'
    notify?.('doc-1')
    resolve(hits)
    await flushPromises()

    expect(annotationStoreMock.createAnnotations).not.toHaveBeenCalled()
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    expect(dispose).toHaveBeenCalledOnce()
    expect(shellStoreMock.clearLoading).toHaveBeenCalledWith('redaction-search')
    prompt.mockRestore()
    unmount(component)
  })

  it('discards search targets if another tab is active when the search completes', async () => {
    const prompt = vi.spyOn(window, 'prompt').mockReturnValueOnce('email')
    pdfApiMocks.searchRedactionTargets.mockImplementationOnce(async () => {
      documentStoreMock.activeDocument = { docId: 'doc-2', fileName: 'other.pdf' }
      annotationStoreMock.currentDocId = 'doc-2'
      return [{ pageIndex: 0, text: 'marker@example.com', bounds: annotation({}).bounds }]
    })
    const component = mountToolbar()

    findButton('toolbar.protect.searchAndMark').click()
    await flushPromises()

    expect(pdfApiMocks.searchRedactionTargets).toHaveBeenCalledWith(
      expect.objectContaining({ docId: 'doc-1', kind: 'email' })
    )
    expect(annotationStoreMock.createAnnotations).not.toHaveBeenCalled()
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    expect(shellStoreMock.clearLoading).toHaveBeenCalledWith('redaction-search')
    prompt.mockRestore()
    unmount(component)
  })

  it('applies only the original tab’s marks after the save dialog resolves', async () => {
    const sourceMark = annotation({ annotationType: 'Redaction' })
    const expectedBounds = { ...sourceMark.bounds }
    const otherMark = annotation({ docId: 'doc-2', pageIndex: 1, annotationType: 'Redaction' })
    annotationStoreMock.items = [sourceMark, otherMark]
    saveDialogMock.mockImplementationOnce(async () => {
      documentStoreMock.activeDocument = { docId: 'doc-2', fileName: 'other.pdf' }
      annotationStoreMock.currentDocId = 'doc-2'
      annotationStoreMock.items = [otherMark]
      sourceMark.bounds.x = 0
      return '/tmp/source_redacted.pdf'
    })
    pdfApiMocks.applyRedactions.mockResolvedValueOnce({ rasterizedPageCount: 1 })
    const component = mountToolbar()

    findButton('toolbar.protect.applyRedactions').click()
    await flushPromises()

    expect(pdfApiMocks.applyRedactions).toHaveBeenCalledWith({
      docId: 'doc-1',
      marks: [{ pageIndex: 0, bounds: expectedBounds }],
      outputPath: '/tmp/source_redacted.pdf',
    })
    unmount(component)
  })

  it('explains why a redacted copy cannot overwrite an open PDF', async () => {
    annotationStoreMock.items = [annotation({ annotationType: 'Redaction' })]
    saveDialogMock.mockResolvedValue('/tmp/source.pdf')
    const message = 'Cannot overwrite an open PDF; choose a different output'
    pdfApiMocks.applyRedactions.mockRejectedValueOnce({ kind: 'InvalidInput', message })
    const component = mountToolbar()

    findButton('toolbar.protect.applyRedactions').click()
    await flushPromises()

    expect(pdfApiMocks.applyRedactions).toHaveBeenCalledWith(
      expect.objectContaining({ docId: 'doc-1', outputPath: '/tmp/source.pdf' })
    )
    expect(toastStoreMock.toastError).toHaveBeenCalledWith(message)
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    unmount(component)
  })
})
