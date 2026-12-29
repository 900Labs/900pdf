// @vitest-environment happy-dom

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { mount, tick, unmount } from 'svelte'
import Toolbar from './Toolbar.svelte'
import type { Annotation, AnnotationInput } from '$lib/api/annotations/index.js'
import { flattenPdf, getPageDimensions } from '$lib/api/pdf/index.js'
import { save } from '@tauri-apps/plugin-dialog'
import { listen } from '@tauri-apps/api/event'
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
      applyDirectContentEdits: vi.fn(),
      applyDirectObjectEdits: vi.fn(),
      inspectDirectPageObjects: vi.fn(),
      editDirectPageObject: vi.fn(),
      replaceDirectText: vi.fn(),
      passwordProtectPdf: vi.fn(),
      changePdfPassword: vi.fn(),
      removePdfPassword: vi.fn(),
      analyzeOcrPages: vi.fn(),
      convertImagesToPdf: vi.fn(),
      convertTextFileToPdf: vi.fn(),
      deletePages: vi.fn(),
      exportOcrSearchablePdf: vi.fn(),
      cancelOcrSearchablePdf: vi.fn(),
      exportOcrText: vi.fn(),
      exportPageAsImage: vi.fn(),
      exportPagesAsImageBatch: vi.fn(),
      exportPdfToDocx: vi.fn(),
      checkPdfa: vi.fn(),
      exportPdfa: vi.fn(),
      exportTablesToCsv: vi.fn(),
      previewPdfTables: vi.fn(),
      saveReviewedTables: vi.fn(),
      renderThumbnail: vi.fn(),
      exportText: vi.fn(),
      exportTextAsFormat: vi.fn(),
      flattenPdf: vi.fn(),
      getPageDimensions: vi.fn(),
      inspectDocumentMetadata: vi.fn(),
      inspectOcrAvailability: vi.fn(),
      inspectPdfSignatures: vi.fn(),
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

const ocrEvents = vi.hoisted(() => ({
  handler: null as null | ((event: { payload: unknown }) => void),
  unlisten: vi.fn(),
}))
vi.mock('@tauri-apps/api/event', () => ({
  listen: vi.fn(async (_name, handler) => {
    ocrEvents.handler = handler
    return ocrEvents.unlisten
  }),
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
  t: (key: string, params?: { count?: number }) =>
    [
      'toolbar.export.docxPictures',
      'toolbar.export.csvTablesFound',
      'toolbar.export.csvPagesMissing',
      'toolbar.export.csvPagesMore',
    ].includes(key)
      ? `${key}:${params?.count}`
      : key,
}))

const pendingRedactions = {
  kind: 'InvalidInput',
  message: 'Apply pending redactions and reopen the redacted PDF before creating a copy.',
}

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

it.each([
  {
    label: 'toolbar.export.currentPageImage',
    api: pdfApiMocks.exportPageAsImage,
    picker: saveDialogMock,
    destination: 'copy.png',
  },
  {
    label: 'toolbar.export.imageBatch',
    api: pdfApiMocks.exportPagesAsImageBatch,
    picker: openDialogMock,
    destination: 'pages',
  },
])(
  'explains how to resolve pending redactions for $label',
  async ({ label, api, picker, destination }) => {
    picker.mockResolvedValueOnce(destination)
    api.mockRejectedValueOnce(pendingRedactions)
    const component = mountToolbar()
    findButton(label).click()
    await flushPromises()
    expect(toastStoreMock.toastError).toHaveBeenCalledWith('toolbar.export.pendingRedactions')
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    await unmount(component)
  }
)

it.each([
  { error: pendingRedactions, expected: 'toolbar.export.pendingRedactions' },
  {
    error: { kind: 'InvalidInput', message: 'synthetic private detail' },
    expected: 'toolbar.ocr.errorExportText',
  },
  { error: { ...pendingRedactions, kind: 'FileSystem' }, expected: 'toolbar.ocr.errorExportText' },
])('handles OCR text export refusals with $expected', async ({ error, expected }) => {
  const prompt = vi.spyOn(window, 'prompt').mockReturnValue('')
  const consoleError = vi.spyOn(console, 'error').mockImplementation(() => undefined)
  saveDialogMock.mockResolvedValueOnce('copy.txt')
  pdfApiMocks.exportOcrText.mockRejectedValueOnce(error)
  const component = mountToolbar()
  try {
    findButton('toolbar.ocr.exportText').click()
    await flushPromises()
    expect(toastStoreMock.toastError).toHaveBeenCalledWith(expected)
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    expect(shellStoreMock.clearLoading).toHaveBeenCalledWith('ocr-export-text')
    expect(consoleError).not.toHaveBeenCalled()
  } finally {
    consoleError.mockRestore()
    prompt.mockRestore()
    await unmount(component)
  }
})

it('handles a failed OCR text picker before starting the export', async () => {
  const prompt = vi.spyOn(window, 'prompt').mockReturnValue('')
  saveDialogMock.mockRejectedValueOnce(new Error('synthetic private detail'))
  const component = mountToolbar()
  try {
    findButton('toolbar.ocr.exportText').click()
    await flushPromises()
    expect(toastStoreMock.toastError).toHaveBeenCalledWith('errors.saveDialogFailed')
    expect(pdfApiMocks.exportOcrText).not.toHaveBeenCalled()
  } finally {
    prompt.mockRestore()
    await unmount(component)
  }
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
  it('does not flatten when the source tab changes during the save picker', async () => {
    let notify!: (id: string | null) => void
    let finishPicker!: (value: string | null) => void
    documentStoreMock.subscribeActiveDocument.mockImplementationOnce(listener => {
      notify = listener
      listener('doc-1')
      return () => {}
    })
    saveDialogMock.mockReturnValueOnce(new Promise(resolve => (finishPicker = resolve)))
    annotationStoreMock.items = [annotation({ id: 'original' })]
    const component = mountToolbar()
    findButton('toolbar.insert.signInitials').click()
    await tick()
    findButton('toolbar.signing.saveFlattenedCopy').click()
    await tick()
    expect(findButton('toolbar.signing.flattening').disabled).toBe(true)
    annotationStoreMock.currentDocId = 'doc-2'
    annotationStoreMock.items = [annotation({ id: 'other', docId: 'doc-2' })]
    notify('doc-2')
    annotationStoreMock.currentDocId = 'doc-1'
    notify('doc-1')
    finishPicker('copy.pdf')
    await flushPromises()
    expect(flattenPdf).not.toHaveBeenCalled()
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    await unmount(component)
  })

  it('freezes the source marks and selected scope before the save picker', async () => {
    let finishPicker!: (value: string | null) => void
    saveDialogMock.mockReturnValueOnce(new Promise(resolve => (finishPicker = resolve)))
    const mark = annotation({ id: 'original', bounds: { x: 10, y: 20, width: 30, height: 40 } })
    annotationStoreMock.items = [mark]
    annotationStoreMock.selectedId = mark.id
    const component = mountToolbar()
    findButton('toolbar.insert.signInitials').click()
    await tick()
    setSelectValue('#flatten-scope', 'selected')
    findButton('toolbar.signing.saveFlattenedCopy').click()
    await tick()
    mark.bounds.x = 99
    annotationStoreMock.items = [annotation({ id: 'later' })]
    annotationStoreMock.selectedId = 'later'
    finishPicker('copy.pdf')
    await flushPromises()
    expect(flattenPdf).toHaveBeenCalledWith(
      expect.objectContaining({
        docId: 'doc-1',
        outputPath: 'copy.pdf',
        annotations: [
          expect.objectContaining({
            id: 'original',
            bounds: { x: 10, y: 20, width: 30, height: 40 },
          }),
        ],
      })
    )
    await unmount(component)
  })
})

describe('Toolbar overlay tab isolation', () => {
  it('waits for watermark dimensions and persistence before allowing flatten', async () => {
    let finishDimensions!: (value: { width: number; height: number }) => void
    let finishWrite!: () => void
    documentStoreMock.pageCount = 1
    pdfApiMocks.getPageDimensions.mockReturnValueOnce(
      new Promise(resolve => (finishDimensions = resolve))
    )
    annotationStoreMock.createAnnotations.mockImplementationOnce(
      async (inputs: AnnotationInput[]) => {
        await new Promise<void>(resolve => (finishWrite = resolve))
        annotationStoreMock.items = inputs.map((input, index) =>
          annotation({
            id: `mark-${index}`,
            pageIndex: input.pageIndex,
            annotationType: input.annotationType,
            color: input.color ?? '#555555',
            content: input.content ?? null,
            bounds: input.bounds,
          })
        )
      }
    )
    const component = mountToolbar()
    findButton('toolbar.insert.signInitials').click()
    await tick()
    findButton('toolbar.signing.placeOnAllPages').click()
    await tick()
    const saveButton = findButton('toolbar.signing.saveFlattenedCopy')
    expect(saveButton.disabled).toBe(true)
    saveButton.click()
    expect(saveDialogMock).not.toHaveBeenCalled()
    finishDimensions({ width: 612, height: 792 })
    await flushPromises()
    await tick()
    expect(annotationStoreMock.createAnnotations).toHaveBeenCalledOnce()
    expect(saveButton.disabled).toBe(true)
    finishWrite()
    await flushPromises()
    await tick()
    expect(saveButton.disabled).toBe(false)
    saveButton.click()
    await flushPromises()
    expect(flattenPdf).toHaveBeenCalledWith(
      expect.objectContaining({
        docId: 'doc-1',
        placements: [expect.objectContaining({ kind: 'watermark', pageIndex: 0 })],
      })
    )
    await unmount(component)
  })

  it('keeps flatten disabled until all pending single-page placements finish', async () => {
    let first!: (value: { width: number; height: number }) => void
    let second!: (value: { width: number; height: number }) => void
    pdfApiMocks.getPageDimensions
      .mockReturnValueOnce(new Promise(resolve => (first = resolve)))
      .mockReturnValueOnce(new Promise(resolve => (second = resolve)))
    const component = mountToolbar()
    findButton('toolbar.insert.signInitials').click()
    await tick()
    findButton('toolbar.signing.placeStamp').click()
    findButton('toolbar.signing.placeStamp').click()
    await tick()
    const saveButton = findButton('toolbar.signing.saveFlattenedCopy')
    expect(saveButton.disabled).toBe(true)
    first({ width: 612, height: 792 })
    await flushPromises()
    await tick()
    expect(saveButton.disabled).toBe(true)
    second({ width: 612, height: 792 })
    await flushPromises()
    await tick()
    expect(saveButton.disabled).toBe(false)
    expect(annotationStoreMock.createAnnotation).toHaveBeenCalledTimes(2)
    await unmount(component)
  })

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

describe('Toolbar searchable PDF', () => {
  beforeEach(() => {
    Object.assign(documentStoreMock.activeDocument, { filePath: 'source.pdf' })
    pdfApiMocks.inspectOcrAvailability.mockResolvedValue({
      supported: true,
      languages: ['eng', 'osd', 'fra', 'fra', 'script/Latin'],
    })
    saveDialogMock.mockResolvedValue('copy.pdf')
    pdfApiMocks.cancelOcrSearchablePdf.mockResolvedValue(true)
    pdfApiMocks.exportOcrSearchablePdf.mockResolvedValue({
      supported: true,
      outputPath: 'copy.pdf',
      reason: '',
    })
  })

  async function openDialog() {
    const component = mountToolbar()
    findButton('toolbar.ocr.saveSearchable').click()
    await flushPromises()
    expect(document.querySelector('dialog[open]')).not.toBeNull()
    return component
  }

  it('exports selected pages and installed languages to a separate copy', async () => {
    const component = await openDialog()
    const languages = [
      ...document.querySelectorAll<HTMLInputElement>('dialog .languages input[type=checkbox]'),
    ]
    expect(languages.map(item => item.value)).toEqual(['eng', 'fra'])
    expect(languages[0].checked).toBe(true)
    languages[1].click()
    setInputValue('#ocr-pages', '2-3, 2')
    await tick()
    findButton('toolbar.ocr.saveCopy').click()
    await flushPromises()
    expect(saveDialogMock).toHaveBeenCalledWith(
      expect.objectContaining({ defaultPath: 'source_searchable.pdf' })
    )
    expect(pdfApiMocks.exportOcrSearchablePdf).toHaveBeenCalledWith({
      docId: 'doc-1',
      language: 'eng+fra',
      pageIndices: [1, 2],
      pageSegmentationMode: null,
      outputPath: 'copy.pdf',
      jobId: expect.any(String),
    })
    expect(toastStoreMock.toastSuccess).toHaveBeenCalledWith('toolbar.ocr.savedSearchable')
    expect(document.querySelector('dialog')).toBeNull()
    expect(document.activeElement?.textContent).toBe('toolbar.menu.ocr')
    await unmount(component)
  })

  it('uses the selected primary language first in searchable PDF export', async () => {
    const component = await openDialog()
    const languages = [
      ...document.querySelectorAll<HTMLInputElement>('dialog .languages input[type=checkbox]'),
    ]
    languages[0].click()
    languages[1].click()
    languages[0].click()
    await tick()
    expect(document.querySelector('.ocr-selection bdi')?.textContent).toBe('fra + eng')
    expect(document.querySelector('.ocr-selection bdi')?.getAttribute('dir')).toBe('ltr')
    findButton('toolbar.ocr.saveCopy').click()
    await flushPromises()
    expect(pdfApiMocks.exportOcrSearchablePdf).toHaveBeenCalledWith(
      expect.objectContaining({ language: 'fra+eng' })
    )
    await unmount(component)
  })

  it('keeps mixed-page recognition opt-in, explains its limits and resets after reopening', async () => {
    let finish!: (value: unknown) => void
    pdfApiMocks.exportOcrSearchablePdf.mockReturnValueOnce(
      new Promise(resolve => (finish = resolve))
    )
    const component = await openDialog()
    const mixed = document.querySelector<HTMLInputElement>('#ocr-mixed-pages')!
    expect(mixed.checked).toBe(false)
    expect(mixed.getAttribute('aria-describedby')).toBe('ocr-mixed-pages-help')
    expect(document.querySelector('#ocr-mixed-pages-help')?.textContent).toBe(
      'toolbar.ocr.mixedPagesHelp'
    )
    mixed.click()
    await tick()
    findButton('toolbar.ocr.saveCopy').click()
    await flushPromises()
    expect(pdfApiMocks.exportOcrSearchablePdf).toHaveBeenCalledWith(
      expect.objectContaining({ mixedPages: true })
    )
    expect(mixed.disabled).toBe(true)
    findButton('dialog.cancel').click()
    await flushPromises()
    expect(pdfApiMocks.cancelOcrSearchablePdf).toHaveBeenCalledOnce()
    finish({ supported: true, outputPath: null, reason: 'Canceled', canceled: true })
    await flushPromises()
    expect(document.querySelector('dialog')).toBeNull()
    findButton('toolbar.ocr.saveSearchable').click()
    await flushPromises()
    expect(document.querySelector<HTMLInputElement>('#ocr-mixed-pages')?.checked).toBe(false)
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    await unmount(component)
  })

  it('preserves the option after canceling the picker and omits it when switched off', async () => {
    const component = await openDialog()
    const mixed = document.querySelector<HTMLInputElement>('#ocr-mixed-pages')!
    mixed.click()
    await tick()
    saveDialogMock.mockResolvedValueOnce(null)
    findButton('toolbar.ocr.saveCopy').click()
    await flushPromises()
    expect(mixed.checked).toBe(true)
    expect(pdfApiMocks.exportOcrSearchablePdf).not.toHaveBeenCalled()
    mixed.click()
    await tick()
    findButton('toolbar.ocr.saveCopy').click()
    await flushPromises()
    expect(pdfApiMocks.exportOcrSearchablePdf).toHaveBeenCalledOnce()
    expect(pdfApiMocks.exportOcrSearchablePdf.mock.calls[0][0]).not.toHaveProperty('mixedPages')
    await unmount(component)
  })

  it('locks the selected mode while choosing the destination and uses the original choice', async () => {
    let finishPicker!: (value: string | null) => void
    saveDialogMock.mockReturnValueOnce(new Promise(resolve => (finishPicker = resolve)))
    const component = await openDialog()
    const mixed = document.querySelector<HTMLInputElement>('#ocr-mixed-pages')!
    expect(document.querySelector('label[for="ocr-mixed-pages"]')?.textContent).toContain(
      'toolbar.ocr.mixedPages'
    )
    mixed.click()
    await tick()
    findButton('toolbar.ocr.saveCopy').click()
    await flushPromises()
    expect(mixed.disabled).toBe(true)
    mixed.checked = false
    mixed.dispatchEvent(new Event('change', { bubbles: true }))
    finishPicker('copy.pdf')
    await flushPromises()
    expect(pdfApiMocks.exportOcrSearchablePdf).toHaveBeenCalledWith(
      expect.objectContaining({ mixedPages: true })
    )
    await unmount(component)
  })

  it('defaults to the first installed language when English is missing and reports no work', async () => {
    pdfApiMocks.inspectOcrAvailability.mockResolvedValueOnce({
      supported: true,
      languages: ['fra'],
    })
    pdfApiMocks.exportOcrSearchablePdf.mockResolvedValueOnce({
      supported: true,
      outputPath: null,
      reason: 'Existing text',
    })
    const component = await openDialog()
    findButton('toolbar.ocr.saveCopy').click()
    await flushPromises()
    expect(pdfApiMocks.exportOcrSearchablePdf).toHaveBeenCalledWith(
      expect.objectContaining({ pageIndices: null, language: 'fra' })
    )
    expect(document.querySelector('dialog [role=alert]')?.textContent).toBe('Existing text')
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    await unmount(component)
  })

  it('clears a no-work message when enabling mixed-page recognition', async () => {
    pdfApiMocks.exportOcrSearchablePdf.mockResolvedValueOnce({
      supported: true,
      outputPath: null,
      reason: 'Existing text',
    })
    const component = await openDialog()
    findButton('toolbar.ocr.saveCopy').click()
    await flushPromises()
    expect(document.querySelector('dialog [role=alert]')?.textContent).toBe('Existing text')
    document.querySelector<HTMLInputElement>('#ocr-mixed-pages')!.click()
    await tick()
    expect(document.querySelector('dialog [role=alert]')).toBeNull()
    findButton('toolbar.ocr.saveCopy').click()
    await flushPromises()
    expect(pdfApiMocks.exportOcrSearchablePdf).toHaveBeenLastCalledWith(
      expect.objectContaining({ mixedPages: true })
    )
    await unmount(component)
  })

  it('keeps invalid ranges, missing languages and the original file out of the export', async () => {
    const component = await openDialog()
    const saveCopy = findButton('toolbar.ocr.saveCopy')
    for (const invalid of ['0', '2,4', '1-2-3', '2,,3', '1e0']) {
      setInputValue('#ocr-pages', invalid)
      await tick()
      expect(saveCopy.disabled).toBe(true)
    }
    setInputValue('#ocr-pages', '')
    const english = document.querySelector<HTMLInputElement>('dialog input[value=eng]')!
    english.click()
    await tick()
    expect(saveCopy.disabled).toBe(true)
    english.click()
    await tick()
    saveDialogMock.mockResolvedValueOnce('source.pdf')
    saveCopy.click()
    await flushPromises()
    expect(document.querySelector('dialog [role=alert]')?.textContent).toBe(
      'toolbar.ocr.chooseCopy'
    )
    expect(pdfApiMocks.exportOcrSearchablePdf).not.toHaveBeenCalled()
    await unmount(component)
  })

  it('allows cancellation in the save picker and blocks export after a tab switch and return', async () => {
    const dispose = vi.fn()
    let notify!: (id: string | null) => void
    documentStoreMock.subscribeActiveDocument.mockImplementationOnce(listener => {
      notify = listener
      listener('doc-1')
      return dispose
    })
    saveDialogMock.mockResolvedValueOnce(null).mockImplementationOnce(async () => {
      notify('doc-2')
      notify('doc-1')
      return 'copy.pdf'
    })
    const component = await openDialog()
    const saveCopy = findButton('toolbar.ocr.saveCopy')
    document.querySelector<HTMLInputElement>('#ocr-mixed-pages')!.click()
    await tick()
    saveCopy.click()
    await flushPromises()
    expect(saveCopy.disabled).toBe(false)
    expect(document.querySelector<HTMLInputElement>('#ocr-mixed-pages')?.checked).toBe(true)
    saveCopy.click()
    await flushPromises()
    expect(pdfApiMocks.exportOcrSearchablePdf).not.toHaveBeenCalled()
    expect(dispose).toHaveBeenCalledOnce()
    expect(toastStoreMock.toastError).toHaveBeenCalledWith('toolbar.ocr.sourceChanged')
    expect(document.querySelector('dialog')).toBeNull()
    await unmount(component)
  })

  it('can cancel while checking the engine without opening the save picker', async () => {
    let finish!: (value: unknown) => void
    pdfApiMocks.inspectOcrAvailability.mockReturnValueOnce(
      new Promise(resolve => (finish = resolve))
    )
    const component = await openDialog()
    expect(document.querySelector('dialog [role=status]')?.textContent).toContain(
      'toolbar.ocr.checkingLanguages'
    )
    findButton('dialog.cancel').click()
    finish({ supported: true, languages: ['eng'] })
    await flushPromises()
    expect(document.querySelector('dialog')).toBeNull()
    expect(saveDialogMock).not.toHaveBeenCalled()
    expect(pdfApiMocks.exportOcrSearchablePdf).not.toHaveBeenCalled()
    await unmount(component)
  })

  it('reports missing language packs without starting a job', async () => {
    pdfApiMocks.inspectOcrAvailability.mockResolvedValueOnce({
      supported: true,
      languages: ['osd'],
    })
    const component = await openDialog()
    expect(document.querySelector('dialog [role=alert]')?.textContent).toBe(
      'toolbar.ocr.noLanguages'
    )
    expect(findButton('toolbar.ocr.saveCopy').disabled).toBe(true)
    expect(saveDialogMock).not.toHaveBeenCalled()
    await unmount(component)
  })

  it('filters progress by job and cancels without reporting a late success', async () => {
    let finish!: (value: unknown) => void
    pdfApiMocks.exportOcrSearchablePdf.mockReturnValueOnce(
      new Promise(resolve => (finish = resolve))
    )
    const component = await openDialog()
    findButton('toolbar.ocr.saveCopy').click()
    await flushPromises()
    const jobId = pdfApiMocks.exportOcrSearchablePdf.mock.calls[0][0].jobId
    ocrEvents.handler?.({ payload: { jobId: 'other', completedPages: 2, totalPages: 3 } })
    await tick()
    expect(document.querySelector('progress[value]')).toBeNull()
    ocrEvents.handler?.({ payload: { jobId, completedPages: 1, totalPages: 3 } })
    await tick()
    expect(document.querySelector('progress')?.getAttribute('value')).toBe('1')
    findButton('dialog.cancel').click()
    await flushPromises()
    expect(pdfApiMocks.cancelOcrSearchablePdf).toHaveBeenCalledWith(jobId)
    expect(findButton('dialog.cancel').disabled).toBe(true)
    finish({ supported: true, outputPath: null, reason: 'Canceled', canceled: true })
    await flushPromises()
    expect(document.querySelector('dialog')).toBeNull()
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    expect(ocrEvents.unlisten).toHaveBeenCalled()
    await unmount(component)
  })

  it('cancels a job on source change and ignores its late result', async () => {
    let notify!: (id: string | null) => void
    documentStoreMock.subscribeActiveDocument.mockImplementationOnce(listener => {
      notify = listener
      listener('doc-1')
      return () => {}
    })
    let finish!: (value: unknown) => void
    pdfApiMocks.exportOcrSearchablePdf.mockReturnValueOnce(
      new Promise(resolve => (finish = resolve))
    )
    const component = await openDialog()
    findButton('toolbar.ocr.saveCopy').click()
    await flushPromises()
    const jobId = pdfApiMocks.exportOcrSearchablePdf.mock.calls[0][0].jobId
    notify('doc-2')
    await flushPromises()
    expect(pdfApiMocks.cancelOcrSearchablePdf).toHaveBeenCalledWith(jobId)
    finish({ supported: true, outputPath: 'copy.pdf', reason: '' })
    await flushPromises()
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    await unmount(component)
  })

  it('generates a UUID using getRandomValues when randomUUID is unavailable', async () => {
    const getRandomValues = crypto.getRandomValues.bind(crypto)
    vi.stubGlobal('crypto', { getRandomValues })
    try {
      const component = await openDialog()
      findButton('toolbar.ocr.saveCopy').click()
      await flushPromises()
      expect(pdfApiMocks.exportOcrSearchablePdf.mock.calls[0][0].jobId).toMatch(
        /^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/
      )
      await unmount(component)
    } finally {
      vi.unstubAllGlobals()
    }
  })

  it('does not start an export when canceled while registering progress', async () => {
    let registered!: (unlisten: () => void) => void
    const cleanup = vi.fn()
    vi.mocked(listen).mockImplementationOnce(() => new Promise(resolve => (registered = resolve)))
    const component = await openDialog()
    findButton('toolbar.ocr.saveCopy').click()
    await flushPromises()
    findButton('dialog.cancel').click()
    registered(cleanup)
    await flushPromises()
    expect(pdfApiMocks.exportOcrSearchablePdf).not.toHaveBeenCalled()
    expect(pdfApiMocks.cancelOcrSearchablePdf).not.toHaveBeenCalled()
    expect(cleanup).toHaveBeenCalledOnce()
    await unmount(component)
  })

  it('allows another cancellation attempt when the native request is not accepted', async () => {
    let finish!: (value: unknown) => void
    pdfApiMocks.exportOcrSearchablePdf.mockReturnValueOnce(
      new Promise(resolve => (finish = resolve))
    )
    pdfApiMocks.cancelOcrSearchablePdf.mockResolvedValueOnce(false)
    const component = await openDialog()
    findButton('toolbar.ocr.saveCopy').click()
    await flushPromises()
    findButton('dialog.cancel').click()
    await flushPromises()
    expect(findButton('dialog.cancel').disabled).toBe(false)
    expect(document.querySelector('dialog [role=alert]')?.textContent).toBe(
      'toolbar.ocr.cancelFailed'
    )
    findButton('dialog.cancel').click()
    await flushPromises()
    expect(pdfApiMocks.cancelOcrSearchablePdf).toHaveBeenCalledTimes(2)
    finish({ supported: true, outputPath: null, reason: 'Canceled', canceled: true })
    await flushPromises()
    await unmount(component)
  })

  it('prevents duplicate jobs, shows progress and allows retry after an error', async () => {
    let fail!: (cause: Error) => void
    pdfApiMocks.exportOcrSearchablePdf.mockReturnValueOnce(
      new Promise((_, reject) => {
        fail = reject
      })
    )
    const component = await openDialog()
    const saveCopy = findButton('toolbar.ocr.saveCopy')
    saveCopy.click()
    saveCopy.click()
    await flushPromises()
    expect(pdfApiMocks.exportOcrSearchablePdf).toHaveBeenCalledOnce()
    expect(saveCopy.disabled).toBe(true)
    expect(findButton('dialog.cancel').disabled).toBe(false)
    expect(document.querySelector('dialog [role=status]')?.textContent).toContain(
      'toolbar.ocr.savingSearchable'
    )
    fail(new Error('OCR failed'))
    await flushPromises()
    expect(document.querySelector('dialog [role=alert]')?.textContent).toBe('OCR failed')
    expect(saveCopy.disabled).toBe(false)
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    await unmount(component)
  })
})

describe('Toolbar PDF/A-2b', () => {
  const noCopy = { outputPath: null, pageCount: 3, findings: [] }

  beforeEach(() => {
    Object.assign(documentStoreMock.activeDocument, { filePath: 'source.pdf' })
    pdfApiMocks.inspectOcrAvailability
      .mockReset()
      .mockResolvedValue({ supported: true, languages: ['eng', 'swe'], reason: '' })
    pdfApiMocks.checkPdfa.mockReset().mockResolvedValue({
      ...noCopy,
      status: 'nonCompliant',
      findings: ['6.1.3-1'],
    })
    pdfApiMocks.exportPdfa.mockReset().mockResolvedValue({
      ...noCopy,
      status: 'compliant',
      outputPath: 'copy.pdf',
    })
    saveDialogMock.mockResolvedValue('copy.pdf')
  })

  async function editor() {
    const component = mountToolbar()
    findButton('toolbar.pdfa.title').click()
    await flushPromises()
    expect(document.querySelector('dialog[open]')).not.toBeNull()
    return component
  }

  async function selectOcr(code = 'eng') {
    await flushPromises()
    const input = document.querySelector<HTMLInputElement>(
      `.language-section input[aria-label="${code}"]`
    )
    expect(input).not.toBeNull()
    input!.click()
    await tick()
  }

  it('requires explicit installed languages and renewed consent for each change', async () => {
    const component = await editor()
    document.querySelector<HTMLInputElement>('#pdfa-searchable')!.click()
    await flushPromises()
    const ack = document.querySelector<HTMLInputElement>('#pdfa-acknowledge')!
    expect(ack.disabled).toBe(true)
    expect(findButton('toolbar.pdfa.createSearchable').disabled).toBe(true)
    await selectOcr('swe')
    expect(ack.disabled).toBe(false)
    ack.click()
    await tick()
    await selectOcr('eng')
    expect(ack.checked).toBe(false)
    expect(document.querySelector('.language-section [role=status] bdi')?.textContent).toBe(
      'swe + eng'
    )
    expect(document.querySelector('.language-section [role=status] bdi')?.getAttribute('dir')).toBe(
      'ltr'
    )
    ack.click()
    await tick()
    findButton('toolbar.pdfa.createSearchable').click()
    await flushPromises()
    expect(pdfApiMocks.exportPdfa).toHaveBeenCalledWith({
      docId: 'doc-1',
      outputPath: 'copy.pdf',
      searchable: true,
      language: 'swe+eng',
    })
    await unmount(component)
  })

  it('moves a removed and reselected language to the end and renews consent', async () => {
    const component = await editor()
    document.querySelector<HTMLInputElement>('#pdfa-searchable')!.click()
    await selectOcr('swe')
    await selectOcr('eng')
    const ack = document.querySelector<HTMLInputElement>('#pdfa-acknowledge')!
    ack.click()
    await tick()
    await selectOcr('swe')
    expect(ack.checked).toBe(false)
    await selectOcr('swe')
    expect(document.querySelector('.language-section [role=status] bdi')?.textContent).toBe(
      'eng + swe'
    )
    ack.click()
    await tick()
    findButton('toolbar.pdfa.createSearchable').click()
    await flushPromises()
    expect(pdfApiMocks.exportPdfa).toHaveBeenCalledWith({
      docId: 'doc-1',
      outputPath: 'copy.pdf',
      searchable: true,
      language: 'eng+swe',
    })
    await unmount(component)
  })

  it('reveals installed languages after loading without moving focus', async () => {
    let finish!: (value: unknown) => void
    pdfApiMocks.inspectOcrAvailability.mockReturnValueOnce(
      new Promise(resolve => (finish = resolve))
    )
    const component = await editor()
    const radio = document.querySelector<HTMLInputElement>('#pdfa-searchable')!
    radio.focus()
    radio.click()
    await tick()
    const section = document.querySelector<HTMLElement>('.language-section')!
    const scroll = vi.fn()
    section.scrollIntoView = scroll
    finish({ supported: true, languages: ['eng', 'swe'], reason: '' })
    await flushPromises()
    expect(scroll).toHaveBeenCalledWith({ block: 'start' })
    expect(document.activeElement).toBe(radio)
    await selectOcr('swe')
    const label = document.querySelector<HTMLElement>('label[for="pdfa-acknowledge"]')!
    const revealConsent = vi.fn()
    label.scrollIntoView = revealConsent
    const consent = document.querySelector<HTMLInputElement>('#pdfa-acknowledge')!
    consent.focus()
    expect(revealConsent).toHaveBeenCalledWith({ block: 'nearest' })
    expect(document.activeElement).toBe(consent)
    await unmount(component)
  })

  it('does not silently replace a removed language on refresh', async () => {
    const component = await editor()
    document.querySelector<HTMLInputElement>('#pdfa-searchable')!.click()
    await selectOcr('swe')
    const ack = document.querySelector<HTMLInputElement>('#pdfa-acknowledge')!
    ack.click()
    await tick()
    let finish!: (value: unknown) => void
    pdfApiMocks.inspectOcrAvailability.mockReturnValueOnce(
      new Promise(resolve => (finish = resolve))
    )
    findButton('toolbar.pdfa.refreshLanguages').click()
    await tick()
    expect(ack.disabled).toBe(true)
    expect(ack.checked).toBe(false)
    finish({ supported: true, languages: ['eng'], reason: '' })
    await flushPromises()
    expect(document.querySelector('.language-section')?.textContent).toContain(
      'toolbar.pdfa.languagesChanged'
    )
    expect(
      document.querySelector<HTMLInputElement>('.language-section input[aria-label="eng"]')?.checked
    ).toBe(false)
    expect(ack.disabled).toBe(true)
    expect(pdfApiMocks.exportPdfa).not.toHaveBeenCalled()
    await unmount(component)
  })

  it('requires a new language choice and consent when OCR reports a missing pack', async () => {
    const component = await editor()
    document.querySelector<HTMLInputElement>('#pdfa-searchable')!.click()
    await selectOcr('swe')
    document.querySelector<HTMLInputElement>('#pdfa-acknowledge')!.click()
    await tick()
    pdfApiMocks.exportPdfa.mockResolvedValueOnce({ ...noCopy, status: 'ocrUnavailable' })
    pdfApiMocks.inspectOcrAvailability.mockResolvedValueOnce({
      supported: true,
      languages: ['eng'],
      reason: '',
    })
    findButton('toolbar.pdfa.createSearchable').click()
    await flushPromises()
    expect(document.querySelector('.language-section')?.textContent).toContain(
      'toolbar.pdfa.languagesChanged'
    )
    expect(
      document.querySelector<HTMLInputElement>('.language-section input[aria-label="eng"]')?.checked
    ).toBe(false)
    expect(document.querySelector<HTMLInputElement>('#pdfa-acknowledge')?.disabled).toBe(true)
    expect(findButton('toolbar.pdfa.createSearchable').disabled).toBe(true)
    expect(pdfApiMocks.exportPdfa).toHaveBeenCalledTimes(1)
    await unmount(component)
  })

  it('allows the image option when no OCR languages are installed', async () => {
    pdfApiMocks.inspectOcrAvailability.mockResolvedValue({
      supported: true,
      languages: ['osd'],
      reason: '',
    })
    const component = await editor()
    document.querySelector<HTMLInputElement>('#pdfa-searchable')!.click()
    await flushPromises()
    expect(document.querySelector('.language-section')?.textContent).toContain(
      'toolbar.ocr.noLanguages'
    )
    expect(document.querySelector<HTMLInputElement>('#pdfa-acknowledge')?.disabled).toBe(true)
    document.querySelector<HTMLInputElement>('#pdfa-image')!.click()
    await tick()
    document.querySelector<HTMLInputElement>('#pdfa-acknowledge')!.click()
    await tick()
    findButton('toolbar.pdfa.create').click()
    await flushPromises()
    expect(pdfApiMocks.exportPdfa).toHaveBeenCalledWith({ docId: 'doc-1', outputPath: 'copy.pdf' })
    await unmount(component)
  })

  it('bounds a long language list and prevents case-duplicate selections', async () => {
    pdfApiMocks.inspectOcrAvailability.mockResolvedValue({
      supported: true,
      languages: ['eng', 'ENG', 'OSD', ...Array.from({ length: 120 }, (_, i) => `pack_${i}`)],
      reason: '',
    })
    const component = await editor()
    document.querySelector<HTMLInputElement>('#pdfa-searchable')!.click()
    await selectOcr('eng')
    expect(document.querySelectorAll('.language-section .languages input')).toHaveLength(122)
    expect(
      document.querySelector<HTMLInputElement>('.language-section input[aria-label="ENG"]')
        ?.disabled
    ).toBe(true)
    expect(document.querySelector('.language-section input[aria-label="OSD"]')).toBeNull()
    await unmount(component)
  })

  it('ignores a language listing after a tab switch', async () => {
    let notify!: (id: string | null) => void
    documentStoreMock.subscribeActiveDocument.mockImplementationOnce(listener => {
      notify = listener
      listener('doc-1')
      return () => {}
    })
    let finish!: (value: unknown) => void
    pdfApiMocks.inspectOcrAvailability.mockReturnValueOnce(
      new Promise(resolve => (finish = resolve))
    )
    const component = await editor()
    document.querySelector<HTMLInputElement>('#pdfa-searchable')!.click()
    await tick()
    notify('doc-2')
    notify('doc-1')
    finish({ supported: true, languages: ['swe'], reason: '' })
    await flushPromises()
    expect(document.querySelector('dialog')).toBeNull()
    expect(pdfApiMocks.exportPdfa).not.toHaveBeenCalled()
    expect(toastStoreMock.toastError).toHaveBeenCalledWith('toolbar.pdfa.sourceChanged')
    await unmount(component)
  })

  it('warns that a searchable copy may have been saved after a tab switch in flight', async () => {
    let notify!: (id: string | null) => void
    documentStoreMock.subscribeActiveDocument.mockImplementationOnce(listener => {
      notify = listener
      listener('doc-1')
      return () => {}
    })
    let finish!: (value: unknown) => void
    pdfApiMocks.exportPdfa.mockReturnValueOnce(new Promise(resolve => (finish = resolve)))
    const component = await editor()
    document.querySelector<HTMLInputElement>('#pdfa-searchable')!.click()
    await selectOcr('swe')
    document.querySelector<HTMLInputElement>('#pdfa-acknowledge')!.click()
    await tick()
    findButton('toolbar.pdfa.createSearchable').click()
    await flushPromises()
    notify('doc-2')
    expect(toastStoreMock.toastError).toHaveBeenCalledWith('toolbar.pdfa.copyUnknown')
    finish({ ...noCopy, status: 'compliant', outputPath: 'copy.pdf' })
    await flushPromises()
    expect(document.querySelector('dialog')).toBeNull()
    await unmount(component)
  })

  it('checks the saved source and requires explicit acknowledgment before exporting', async () => {
    const component = await editor()
    expect(pdfApiMocks.checkPdfa).toHaveBeenCalledWith({ docId: 'doc-1' })
    expect(document.querySelector('dialog')?.textContent).toContain('6.1.3-1')
    const create = findButton('toolbar.pdfa.create')
    expect(create.disabled).toBe(true)
    document.querySelector<HTMLInputElement>('#pdfa-acknowledge')!.click()
    await tick()
    create.click()
    await flushPromises()
    expect(pdfApiMocks.exportPdfa).toHaveBeenCalledWith({ docId: 'doc-1', outputPath: 'copy.pdf' })
    expect(document.querySelector('dialog')?.textContent).toContain('toolbar.pdfa.saved')
    expect(document.querySelector('dialog')?.textContent).not.toContain('toolbar.pdfa.nonCompliant')
    expect(document.querySelector('dialog')?.textContent).not.toContain('6.1.3-1')
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    await unmount(component)
  })

  it('requires renewed acknowledgement when switching OCR mode and exports only on explicit opt-in', async () => {
    const component = await editor()
    const searchable = document.querySelector<HTMLInputElement>('#pdfa-searchable')!
    const acknowledged = document.querySelector<HTMLInputElement>('#pdfa-acknowledge')!
    expect(searchable.checked).toBe(false)
    expect(searchable.getAttribute('aria-describedby')).toBe('pdfa-searchable-help')
    expect(document.querySelector('label[for="pdfa-searchable"]')?.textContent).toContain(
      'toolbar.pdfa.searchable'
    )
    expect(document.querySelector('#pdfa-searchable-help')?.textContent).toBe(
      'toolbar.pdfa.searchableHelp'
    )
    acknowledged.click()
    await tick()
    expect(findButton('toolbar.pdfa.create').disabled).toBe(false)
    searchable.click()
    await tick()
    expect(acknowledged.checked).toBe(false)
    expect(document.querySelector('.warning')?.textContent).toContain(
      'toolbar.pdfa.warningSearchable'
    )
    expect(findButton('toolbar.pdfa.createSearchable').disabled).toBe(true)
    await selectOcr()
    acknowledged.click()
    await tick()
    findButton('toolbar.pdfa.createSearchable').click()
    await flushPromises()
    expect(pdfApiMocks.exportPdfa).toHaveBeenCalledWith({
      docId: 'doc-1',
      outputPath: 'copy.pdf',
      searchable: true,
      language: 'eng',
    })
    expect(document.querySelector('dialog')?.textContent).toContain('toolbar.pdfa.saved')
    await unmount(component)
  })

  it('allows a compliant source to opt in to OCR without offering an image-only copy', async () => {
    pdfApiMocks.checkPdfa.mockResolvedValue({ ...noCopy, status: 'compliant' })
    const component = await editor()
    const searchable = document.querySelector<HTMLInputElement>('#pdfa-searchable')!
    expect(searchable.checked).toBe(false)
    expect(document.querySelector('#pdfa-acknowledge')).toBeNull()
    expect(document.querySelector('dialog')?.textContent).not.toContain('toolbar.pdfa.warning')
    expect(
      [...document.querySelectorAll('dialog button')].some(
        button => button.textContent?.trim() === 'toolbar.pdfa.create'
      )
    ).toBe(false)
    searchable.click()
    await tick()
    let acknowledged = document.querySelector<HTMLInputElement>('#pdfa-acknowledge')!
    expect(acknowledged.checked).toBe(false)
    expect(findButton('toolbar.pdfa.createSearchable').disabled).toBe(true)
    await selectOcr()
    acknowledged.click()
    await tick()
    document.querySelector<HTMLInputElement>('#pdfa-preserve')!.click()
    await tick()
    expect(document.querySelector<HTMLInputElement>('#pdfa-acknowledge')?.checked).toBe(false)
    expect(
      [...document.querySelectorAll('dialog button')].some(
        button => button.textContent?.trim() === 'toolbar.pdfa.create'
      )
    ).toBe(false)
    searchable.click()
    await flushPromises()
    acknowledged = document.querySelector<HTMLInputElement>('#pdfa-acknowledge')!
    expect(acknowledged.checked).toBe(false)
    acknowledged.click()
    await tick()
    findButton('toolbar.pdfa.createSearchable').click()
    await flushPromises()
    expect(pdfApiMocks.exportPdfa).toHaveBeenCalledWith({
      docId: 'doc-1',
      outputPath: 'copy.pdf',
      searchable: true,
      language: 'eng',
    })
    await unmount(component)
  })

  it('requires renewed consent after checking a compliant source again', async () => {
    pdfApiMocks.checkPdfa.mockResolvedValue({ ...noCopy, status: 'compliant' })
    const component = await editor()
    document.querySelector<HTMLInputElement>('#pdfa-searchable')!.click()
    await selectOcr()
    document.querySelector<HTMLInputElement>('#pdfa-acknowledge')!.click()
    await tick()
    expect(findButton('toolbar.pdfa.createSearchable').disabled).toBe(false)
    findButton('toolbar.pdfa.checkAgain').click()
    await flushPromises()
    expect(document.querySelector<HTMLInputElement>('#pdfa-searchable')?.checked).toBe(true)
    expect(document.querySelector<HTMLInputElement>('#pdfa-acknowledge')?.checked).toBe(false)
    expect(findButton('toolbar.pdfa.createSearchable').disabled).toBe(true)
    expect(pdfApiMocks.exportPdfa).not.toHaveBeenCalled()
    await unmount(component)
  })

  it('reveals consent after choosing a different mode without moving keyboard focus', async () => {
    const component = await editor()
    const scroll = vi.fn()
    const original = HTMLElement.prototype.scrollIntoView
    HTMLElement.prototype.scrollIntoView = scroll
    const preserve = document.querySelector<HTMLInputElement>('#pdfa-preserve')!
    preserve.focus()
    preserve.click()
    await flushPromises()
    expect(scroll).toHaveBeenCalledWith({ block: 'nearest' })
    expect(document.activeElement).toBe(preserve)
    expect(document.querySelector<HTMLInputElement>('#pdfa-acknowledge')?.checked).toBe(false)
    HTMLElement.prototype.scrollIntoView = original
    await unmount(component)
  })

  it.each(['nonCompliant', 'compliant'])(
    'offers original text preservation for %s sources',
    async status => {
      pdfApiMocks.checkPdfa.mockResolvedValue({ ...noCopy, status })
      const component = await editor()
      document.querySelector<HTMLInputElement>('#pdfa-preserve')!.click()
      await tick()
      expect(document.querySelector('#pdfa-preserve-help')?.textContent).toBe(
        'toolbar.pdfa.preserveHelp'
      )
      expect(findButton('toolbar.pdfa.createPreserve').disabled).toBe(true)
      document.querySelector<HTMLInputElement>('#pdfa-acknowledge')!.click()
      await tick()
      findButton('toolbar.pdfa.createPreserve').click()
      await flushPromises()
      expect(pdfApiMocks.exportPdfa).toHaveBeenCalledWith({
        docId: 'doc-1',
        outputPath: 'copy.pdf',
        preserveText: true,
      })
      expect(pdfApiMocks.exportPdfa.mock.calls[0][0]).not.toHaveProperty('searchable')
      await unmount(component)
    }
  )

  it('offers alternatives after preservation is unavailable and requires new consent', async () => {
    pdfApiMocks.checkPdfa.mockResolvedValue({ ...noCopy, status: 'compliant' })
    pdfApiMocks.exportPdfa.mockResolvedValueOnce({ ...noCopy, status: 'preserveUnavailable' })
    const component = await editor()
    document.querySelector<HTMLInputElement>('#pdfa-preserve')!.click()
    await tick()
    document.querySelector<HTMLInputElement>('#pdfa-acknowledge')!.click()
    await tick()
    findButton('toolbar.pdfa.createPreserve').click()
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toContain(
      'toolbar.pdfa.preserveUnavailable'
    )
    expect(document.activeElement).toBe(document.querySelector('[role=alert]'))
    expect(document.querySelector<HTMLInputElement>('#pdfa-acknowledge')?.checked).toBe(false)
    expect(pdfApiMocks.exportPdfa).toHaveBeenCalledTimes(1)
    document.querySelector<HTMLInputElement>('#pdfa-image')!.click()
    await tick()
    expect(document.querySelector('[role=alert]')).toBeNull()
    expect(findButton('toolbar.pdfa.create').disabled).toBe(true)
    document.querySelector<HTMLInputElement>('#pdfa-acknowledge')!.click()
    await tick()
    findButton('toolbar.pdfa.create').click()
    await flushPromises()
    expect(pdfApiMocks.exportPdfa).toHaveBeenLastCalledWith({
      docId: 'doc-1',
      outputPath: 'copy.pdf',
    })
    await unmount(component)
  })

  it('clears acknowledgement and returns to image-only output when OCR is deselected', async () => {
    const component = await editor()
    const searchable = document.querySelector<HTMLInputElement>('#pdfa-searchable')!
    const acknowledged = document.querySelector<HTMLInputElement>('#pdfa-acknowledge')!
    searchable.click()
    await tick()
    acknowledged.click()
    await tick()
    document.querySelector<HTMLInputElement>('#pdfa-image')!.click()
    await tick()
    expect(acknowledged.checked).toBe(false)
    expect(document.querySelector('.warning')?.textContent).toContain('toolbar.pdfa.warning')
    expect(findButton('toolbar.pdfa.create').disabled).toBe(true)
    acknowledged.click()
    await tick()
    findButton('toolbar.pdfa.create').click()
    await flushPromises()
    expect(pdfApiMocks.exportPdfa).toHaveBeenCalledWith({ docId: 'doc-1', outputPath: 'copy.pdf' })
    expect(pdfApiMocks.exportPdfa.mock.calls[0][0]).not.toHaveProperty('searchable')
    await unmount(component)
  })

  it.each(['noText', 'ocrUnavailable'])(
    'shows %s without claiming a copy and clears it on a mode change',
    async status => {
      pdfApiMocks.exportPdfa.mockResolvedValueOnce({ ...noCopy, status })
      const component = await editor()
      const searchable = document.querySelector<HTMLInputElement>('#pdfa-searchable')!
      const acknowledged = document.querySelector<HTMLInputElement>('#pdfa-acknowledge')!
      searchable.click()
      await selectOcr()
      acknowledged.click()
      await tick()
      findButton('toolbar.pdfa.createSearchable').click()
      await flushPromises()
      expect(document.querySelector('[role=alert]')?.textContent).toContain(
        'toolbar.pdfa.' + status
      )
      expect(document.activeElement).toBe(document.querySelector('[role=alert]'))
      expect(document.querySelector('[role=alert]')?.textContent).toContain('toolbar.pdfa.noCopy')
      expect(document.querySelector('dialog')?.textContent).not.toContain('toolbar.pdfa.saved')
      document.querySelector<HTMLInputElement>('#pdfa-image')!.click()
      await tick()
      expect(document.querySelector('[role=alert]')).toBeNull()
      expect(acknowledged.checked).toBe(false)
      await unmount(component)
    }
  )

  it.each(['noText', 'ocrUnavailable'])(
    'rejects export-only status %s from a source check',
    async status => {
      pdfApiMocks.checkPdfa.mockResolvedValueOnce({ ...noCopy, status })
      const component = await editor()
      expect(document.querySelector('dialog')?.textContent).toContain('toolbar.pdfa.failed')
      expect(document.querySelector('#pdfa-searchable')).toBeNull()
      await unmount(component)
    }
  )

  it('locks OCR mode and acknowledgement during the picker and keeps the selected request', async () => {
    let finishPicker!: (value: string | null) => void
    saveDialogMock.mockReturnValueOnce(new Promise(resolve => (finishPicker = resolve)))
    const component = await editor()
    const searchable = document.querySelector<HTMLInputElement>('#pdfa-searchable')!
    const acknowledged = document.querySelector<HTMLInputElement>('#pdfa-acknowledge')!
    searchable.click()
    await selectOcr()
    acknowledged.click()
    await tick()
    findButton('toolbar.pdfa.createSearchable').click()
    await flushPromises()
    expect(searchable.disabled).toBe(true)
    expect(acknowledged.disabled).toBe(true)
    searchable.click()
    expect(searchable.checked).toBe(true)
    finishPicker('copy.pdf')
    await flushPromises()
    expect(pdfApiMocks.exportPdfa).toHaveBeenCalledWith({
      docId: 'doc-1',
      outputPath: 'copy.pdf',
      searchable: true,
      language: 'eng',
    })
    await unmount(component)
  })

  it('does not start searchable PDF/A export after a source switch in the picker', async () => {
    let notify!: (id: string | null) => void
    documentStoreMock.subscribeActiveDocument.mockImplementationOnce(listener => {
      notify = listener
      listener('doc-1')
      return () => {}
    })
    saveDialogMock.mockImplementationOnce(async () => {
      notify('doc-2')
      notify('doc-1')
      return 'copy.pdf'
    })
    const component = await editor()
    document.querySelector<HTMLInputElement>('#pdfa-searchable')!.click()
    await selectOcr()
    document.querySelector<HTMLInputElement>('#pdfa-acknowledge')!.click()
    await tick()
    findButton('toolbar.pdfa.createSearchable').click()
    await flushPromises()
    expect(pdfApiMocks.exportPdfa).not.toHaveBeenCalled()
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    expect(document.querySelector('dialog')).toBeNull()
    await unmount(component)
  })

  it.each(['compliant', 'unavailable', 'failed', 'unsupported'])(
    'does not offer conversion when the source status is %s',
    async status => {
      pdfApiMocks.checkPdfa.mockResolvedValueOnce({ ...noCopy, status })
      const component = await editor()
      expect(document.querySelector('dialog')?.textContent).toContain('toolbar.pdfa.' + status)
      expect(
        [...document.querySelectorAll('dialog button')].some(
          button => button.textContent?.trim() === 'toolbar.pdfa.create'
        )
      ).toBe(false)
      expect(saveDialogMock).not.toHaveBeenCalled()
      await unmount(component)
    }
  )

  it.each(['nonCompliant', 'unavailable', 'failed', 'unsupported'])(
    'reports %s conversion as no copy saved',
    async status => {
      pdfApiMocks.exportPdfa.mockResolvedValueOnce({
        ...noCopy,
        status,
        findings: status === 'nonCompliant' ? ['6.2.3-1'] : [],
      })
      const component = await editor()
      document.querySelector<HTMLInputElement>('#pdfa-acknowledge')!.click()
      await tick()
      findButton('toolbar.pdfa.create').click()
      await flushPromises()
      expect(document.querySelector('[role=alert]')?.textContent).toContain('toolbar.pdfa.noCopy')
      expect(document.querySelector('dialog')?.textContent).not.toContain('toolbar.pdfa.saved')
      await unmount(component)
    }
  )

  it('allows picker cancellation and refuses the source or a non-PDF destination', async () => {
    const component = await editor()
    document.querySelector<HTMLInputElement>('#pdfa-acknowledge')!.click()
    await tick()
    const create = findButton('toolbar.pdfa.create')
    saveDialogMock
      .mockResolvedValueOnce(null)
      .mockResolvedValueOnce('source.pdf')
      .mockResolvedValueOnce('copy.txt')
    create.click()
    await flushPromises()
    expect(create.disabled).toBe(false)
    create.click()
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toBe('toolbar.pdfa.newFile')
    expect(document.activeElement).toBe(document.querySelector('[role=alert]'))
    create.click()
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toBe('toolbar.pdfa.newFile')
    expect(pdfApiMocks.exportPdfa).not.toHaveBeenCalled()
    await unmount(component)
  })

  it('rejects malformed or mismatched success and hides raw errors', async () => {
    const component = await editor()
    document.querySelector<HTMLInputElement>('#pdfa-acknowledge')!.click()
    await tick()
    pdfApiMocks.exportPdfa
      .mockResolvedValueOnce({ ...noCopy, status: 'compliant', outputPath: 'other.pdf' })
      .mockRejectedValueOnce(new Error('private detail'))
    findButton('toolbar.pdfa.create').click()
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toContain(
      'toolbar.pdfa.copyUnknown'
    )
    expect(document.querySelector('dialog')?.textContent).not.toContain('toolbar.pdfa.saved')
    findButton('toolbar.pdfa.create').click()
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toContain(
      'toolbar.pdfa.copyUnknown'
    )
    expect(document.body.textContent).not.toContain('private detail')
    await unmount(component)
  })

  it('ignores a late source check after a tab change and prevents concurrent checks', async () => {
    let notify!: (id: string | null) => void
    documentStoreMock.subscribeActiveDocument.mockImplementationOnce(listener => {
      notify = listener
      listener('doc-1')
      return () => {}
    })
    let finish!: (value: unknown) => void
    pdfApiMocks.checkPdfa.mockReturnValueOnce(new Promise(resolve => (finish = resolve)))
    const component = mountToolbar()
    findButton('toolbar.pdfa.title').click()
    await flushPromises()
    expect(pdfApiMocks.checkPdfa).toHaveBeenCalledOnce()
    expect(findButton('toolbar.pdfa.checkAgain').disabled).toBe(true)
    notify('doc-2')
    notify('doc-1')
    await flushPromises()
    expect(document.querySelector('dialog')).toBeNull()
    expect(findButton('toolbar.pdfa.title').disabled).toBe(true)
    finish({ ...noCopy, status: 'compliant' })
    await flushPromises()
    expect(toastStoreMock.toastError).toHaveBeenCalledWith('toolbar.pdfa.sourceChanged')
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    expect(findButton('toolbar.pdfa.title').disabled).toBe(false)
    await unmount(component)
  })

  it('shows up to 12 clause-test identifiers and rejects malformed findings', async () => {
    const findings = Array.from({ length: 12 }, (_, i) => `6.1.3-${i + 1}`)
    pdfApiMocks.checkPdfa.mockResolvedValueOnce({ ...noCopy, status: 'nonCompliant', findings })
    const component = await editor()
    expect(document.querySelectorAll('dialog li')).toHaveLength(12)
    pdfApiMocks.checkPdfa.mockResolvedValueOnce({
      ...noCopy,
      status: 'nonCompliant',
      findings: ['unsafe detail'],
    })
    findButton('toolbar.pdfa.checkAgain').click()
    await flushPromises()
    expect(document.querySelector('dialog')?.textContent).toContain('toolbar.pdfa.failed')
    expect(document.querySelector('dialog')?.textContent).not.toContain('unsafe detail')
    await unmount(component)
  })

  it('labels known rule categories without changing the exact IDs', async () => {
    pdfApiMocks.checkPdfa.mockResolvedValueOnce({
      ...noCopy,
      status: 'nonCompliant',
      findings: ['6.1.3-1', '6.2.11-2', '6.6.1-3', '6.9.1-4'],
    })
    const component = await editor()
    const items = [...document.querySelectorAll('dialog li')].map(item => item.textContent ?? '')
    expect(items[0]).toContain('6.1.3-1')
    expect(items[0]).toContain('toolbar.pdfa.ruleStructure')
    expect(items[1]).toContain('toolbar.pdfa.ruleGraphics')
    expect(items[2]).toContain('toolbar.pdfa.ruleMetadata')
    expect(items[3]).toContain('6.9.1-4')
    expect(items[3]).not.toContain('toolbar.pdfa.rule')
    await unmount(component)
  })

  it.each(['6.1.3-0', '6.1.3-01', `${'1'.repeat(30)}.1-1`])(
    'rejects invalid rule ID %s',
    async finding => {
      pdfApiMocks.checkPdfa.mockResolvedValueOnce({
        ...noCopy,
        status: 'nonCompliant',
        findings: [finding],
      })
      const component = await editor()
      expect(document.querySelector('dialog')?.textContent).toContain('toolbar.pdfa.failed')
      expect(document.querySelector('dialog')?.textContent).not.toContain(finding)
      expect(document.querySelector('dialog input[type=checkbox]')).toBeNull()
      await unmount(component)
    }
  )

  it.each([0, 257])('rejects a conformance result outside the page limit: %s', async pageCount => {
    documentStoreMock.pageCount = pageCount
    pdfApiMocks.checkPdfa.mockResolvedValueOnce({ ...noCopy, status: 'nonCompliant', pageCount })
    const component = await editor()
    expect(document.querySelector('dialog')?.textContent).toContain('toolbar.pdfa.failed')
    expect(document.querySelector('dialog input[type=checkbox]')).toBeNull()
    await unmount(component)
  })

  it('blocks duplicate copies and ignores a late export after a tab change', async () => {
    let notify!: (id: string | null) => void
    documentStoreMock.subscribeActiveDocument.mockImplementationOnce(listener => {
      notify = listener
      listener('doc-1')
      return () => {}
    })
    let finish!: (value: unknown) => void
    pdfApiMocks.exportPdfa.mockReturnValueOnce(new Promise(resolve => (finish = resolve)))
    const component = await editor()
    document.querySelector<HTMLInputElement>('#pdfa-acknowledge')!.click()
    await tick()
    const create = findButton('toolbar.pdfa.create')
    create.click()
    create.click()
    await flushPromises()
    expect(saveDialogMock).toHaveBeenCalledOnce()
    expect(pdfApiMocks.exportPdfa).toHaveBeenCalledOnce()
    notify('doc-2')
    notify('doc-1')
    await flushPromises()
    expect(document.querySelector('dialog')).toBeNull()
    expect(findButton('toolbar.pdfa.title').disabled).toBe(true)
    finish({ ...noCopy, status: 'compliant', outputPath: 'copy.pdf' })
    await flushPromises()
    expect(document.querySelector('dialog')).toBeNull()
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    expect(findButton('toolbar.pdfa.title').disabled).toBe(false)
    await unmount(component)
  })

  it('can dismiss a pending check without accepting its late result', async () => {
    let finish!: (value: unknown) => void
    pdfApiMocks.checkPdfa.mockReturnValueOnce(new Promise(resolve => (finish = resolve)))
    const component = mountToolbar()
    findButton('toolbar.pdfa.title').click()
    await flushPromises()
    findButton('dialog.cancel').click()
    await tick()
    expect(document.querySelector('dialog')).toBeNull()
    expect(findButton('toolbar.pdfa.title').disabled).toBe(true)
    finish({ ...noCopy, status: 'compliant' })
    await flushPromises()
    expect(findButton('toolbar.pdfa.title').disabled).toBe(false)
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    await unmount(component)
  })

  it('does not export if the source tab changes during the picker', async () => {
    let notify!: (id: string | null) => void
    documentStoreMock.subscribeActiveDocument.mockImplementationOnce(listener => {
      notify = listener
      listener('doc-1')
      return () => {}
    })
    saveDialogMock.mockImplementationOnce(async () => {
      notify('doc-2')
      notify('doc-1')
      return 'copy.pdf'
    })
    const component = await editor()
    document.querySelector<HTMLInputElement>('#pdfa-acknowledge')!.click()
    await tick()
    findButton('toolbar.pdfa.create').click()
    await flushPromises()
    expect(pdfApiMocks.exportPdfa).not.toHaveBeenCalled()
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    await unmount(component)
  })
})

describe('Toolbar table review', () => {
  const preview = {
    sourceRevision: '12345678-9abc-4def-8123-456789abcdef',
    pageCount: 3,
    rows: [{ page: 1, table: 1, row: 1, cells: ['A', '12,50'], uncertain: [false, true] }],
    pagesWithoutTables: [2, 3],
  }
  beforeEach(() => {
    Object.assign(documentStoreMock.activeDocument, { filePath: 'source.pdf' })
    pdfApiMocks.previewPdfTables.mockResolvedValue(preview)
    pdfApiMocks.saveReviewedTables.mockResolvedValue(undefined)
    pdfApiMocks.renderThumbnail.mockResolvedValue('image')
    pdfApiMocks.inspectOcrAvailability.mockResolvedValue({
      supported: true,
      languages: ['eng', 'swe'],
    })
    pdfApiMocks.cancelOcrSearchablePdf.mockResolvedValue(true)
    saveDialogMock.mockResolvedValue('copy.csv')
  })
  async function editor() {
    const component = mountToolbar()
    findButton('toolbar.tableReview.title').click()
    await flushPromises()
    return component
  }
  it('reviews a page next to its source, flags uncertainty, and saves the exact preview', async () => {
    const component = await editor()
    expect(findButton('toolbar.tableReview.save').disabled).toBe(true)
    findButton('toolbar.tableReview.preview').click()
    await flushPromises()
    expect(pdfApiMocks.previewPdfTables).toHaveBeenCalledWith({
      docId: 'doc-1',
      jobId: expect.any(String),
    })
    expect(document.querySelector('img')?.getAttribute('alt')).toBe('toolbar.tableReview.source')
    expect(document.body.textContent).toContain('12,50')
    expect(document.body.textContent).toContain('toolbar.tableReview.uncertain')
    document.querySelector<HTMLButtonElement>('[aria-label="toolbar.nextPage"]')!.click()
    await flushPromises()
    expect(document.body.textContent).toContain('toolbar.tableReview.noTables')
    expect(pdfApiMocks.renderThumbnail).toHaveBeenLastCalledWith('doc-1', 1, 1024)
    const pageInput = document.querySelector<HTMLInputElement>('#review-page')!
    pageInput.value = '3'
    pageInput.dispatchEvent(new Event('change', { bubbles: true }))
    await flushPromises()
    expect(pdfApiMocks.renderThumbnail).toHaveBeenLastCalledWith('doc-1', 2, 1024)
    pageInput.value = '9'
    pageInput.dispatchEvent(new Event('change', { bubbles: true }))
    expect(pageInput.value).toBe('3')
    findButton('toolbar.zoomIn').click()
    await tick()
    expect(document.querySelector('img')?.classList.contains('zoomed')).toBe(true)
    findButton('toolbar.tableReview.save').click()
    await flushPromises()
    expect(pdfApiMocks.saveReviewedTables).toHaveBeenCalledWith({
      docId: 'doc-1',
      jobId: expect.any(String),
      expected: preview,
      outputPath: 'copy.csv',
    })
    expect(document.body.textContent).toContain('toolbar.tableReview.saved')
    await unmount(component)
  })
  it.each([256, 257])(
    'keeps CSV available with %i tables and respects the Excel limit',
    async count => {
      const rows = Array.from({ length: count }, (_, index) => ({
        page: Math.floor(index / 128) + 1,
        table: (index % 128) + 1,
        row: 1,
        cells: ['A', '1'],
        uncertain: [false, false],
      }))
      pdfApiMocks.previewPdfTables.mockResolvedValueOnce({
        sourceRevision: '12345678-9abc-4def-8123-456789abcdef',
        pageCount: 3,
        rows,
        pagesWithoutTables: count === 256 ? [3] : [],
      })
      const component = await editor()
      findButton('toolbar.tableReview.preview').click()
      await flushPromises()
      expect(findButton('toolbar.tableReview.save').disabled).toBe(false)
      const excel = findButton('toolbar.tableReview.excelSave')
      expect(excel.disabled).toBe(count > 256)
      expect(excel.getAttribute('aria-describedby')).toBe('review-excel-help')
      expect(document.querySelector('#review-excel-help')?.textContent).toBe(
        'toolbar.tableReview.excelHelp'
      )
      if (count > 256) {
        excel.click()
        expect(saveDialogMock).not.toHaveBeenCalled()
        expect(pdfApiMocks.saveReviewedTables).not.toHaveBeenCalled()
      }
      await unmount(component)
    }
  )

  it('saves the reviewed preview as an Excel workbook with an explicit format', async () => {
    saveDialogMock.mockResolvedValueOnce('copy.xlsx')
    const component = await editor()
    expect(findButton('toolbar.tableReview.excelSave').disabled).toBe(true)
    findButton('toolbar.tableReview.preview').click()
    await flushPromises()
    expect(document.body.textContent).toContain('toolbar.tableReview.excelHelp')
    expect(document.body.textContent).not.toContain('toolbar.tableReview.excelNewFile')
    findButton('toolbar.tableReview.excelSave').click()
    await flushPromises()
    expect(saveDialogMock).toHaveBeenCalledWith(
      expect.objectContaining({
        title: 'toolbar.tableReview.excelSave',
        filters: [{ name: 'Excel', extensions: ['xlsx'] }],
        defaultPath: 'source.xlsx',
      })
    )
    expect(pdfApiMocks.saveReviewedTables).toHaveBeenCalledWith({
      docId: 'doc-1',
      jobId: expect.any(String),
      expected: preview,
      outputPath: 'copy.xlsx',
      format: 'xlsx',
    })
    expect(document.body.textContent).toContain('toolbar.tableReview.excelSaved')
    await unmount(component)
  })
  it('rejects an incorrect Excel extension and resets permissions after cancellation', async () => {
    saveDialogMock.mockResolvedValueOnce('copy.csv')
    const component = await editor()
    document.querySelector<HTMLInputElement>('dialog input[type=checkbox]')!.click()
    await tick()
    findButton('toolbar.tableReview.preview').click()
    await flushPromises()
    findButton('toolbar.tableReview.excelSave').click()
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toBe(
      'toolbar.tableReview.excelNewFile'
    )
    expect(pdfApiMocks.saveReviewedTables).not.toHaveBeenCalled()
    expect(document.querySelector<HTMLInputElement>('dialog input[type=checkbox]')?.checked).toBe(
      false
    )
    expect(findButton('toolbar.tableReview.excelSave').disabled).toBe(true)
    await unmount(component)
  })
  it('discards the preview and resets hidden consent when the Excel picker is canceled', async () => {
    saveDialogMock.mockResolvedValueOnce(null)
    const component = await editor()
    document.querySelector<HTMLInputElement>('dialog input[type=checkbox]')!.click()
    await tick()
    findButton('toolbar.tableReview.preview').click()
    await flushPromises()
    findButton('toolbar.tableReview.excelSave').click()
    await flushPromises()
    expect(pdfApiMocks.saveReviewedTables).not.toHaveBeenCalled()
    expect(document.querySelector<HTMLInputElement>('dialog input[type=checkbox]')?.checked).toBe(
      false
    )
    expect(findButton('toolbar.tableReview.excelSave').disabled).toBe(true)
    await unmount(component)
  })

  it('reports an Excel save refusal without exposing native details', async () => {
    saveDialogMock.mockResolvedValueOnce('copy.xlsx')
    pdfApiMocks.saveReviewedTables.mockRejectedValueOnce({
      kind: 'InvalidInput',
      message: 'private detail',
    })
    const component = await editor()
    findButton('toolbar.tableReview.preview').click()
    await flushPromises()
    findButton('toolbar.tableReview.excelSave').click()
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toBe(
      'toolbar.tableReview.excelSaveRefused'
    )
    expect(document.body.textContent).not.toContain('private detail')
    expect(findButton('toolbar.tableReview.excelSave').disabled).toBe(true)
    await unmount(component)
  })

  it('bounds tall page previews and refuses unsafe dimensions', async () => {
    pdfApiMocks.getPageDimensions.mockResolvedValueOnce({ width: 100, height: 4000 })
    const component = await editor()
    findButton('toolbar.tableReview.preview').click()
    await flushPromises()
    expect(pdfApiMocks.renderThumbnail).toHaveBeenLastCalledWith('doc-1', 0, 51)
    pdfApiMocks.getPageDimensions.mockResolvedValueOnce({ width: 100, height: 6401 })
    document.querySelector<HTMLButtonElement>('[aria-label="toolbar.nextPage"]')!.click()
    await flushPromises()
    expect(pdfApiMocks.renderThumbnail).toHaveBeenLastCalledWith('doc-1', 1, 32)
    pdfApiMocks.getPageDimensions.mockResolvedValueOnce({ width: 1, height: 10000 })
    document.querySelector<HTMLButtonElement>('[aria-label="toolbar.nextPage"]')!.click()
    await flushPromises()
    expect(pdfApiMocks.renderThumbnail).toHaveBeenCalledTimes(2)
    expect(document.body.textContent).toContain('toolbar.tableReview.imageFailed')
    await unmount(component)
  })
  it('requires explicit languages and keeps mixed OCR independent of hidden inclusion', async () => {
    const component = await editor()
    const boxes = document.querySelectorAll<HTMLInputElement>('dialog input[type=checkbox]')
    boxes[1].click()
    await flushPromises()
    expect(findButton('toolbar.tableReview.preview').disabled).toBe(true)
    document.querySelector<HTMLInputElement>('input[aria-label="swe"]')!.click()
    document.querySelector<HTMLInputElement>('input[aria-label="eng"]')!.click()
    document.querySelectorAll<HTMLInputElement>('dialog input[type=checkbox]')[2].click()
    await tick()
    findButton('toolbar.tableReview.preview').click()
    await flushPromises()
    expect(pdfApiMocks.previewPdfTables).toHaveBeenCalledWith({
      docId: 'doc-1',
      jobId: expect.any(String),
      ocrLanguage: 'swe+eng',
      recognizeMixedPages: true,
    })
    await unmount(component)
  })
  it('requires a new language choice when refresh loses a selected pack', async () => {
    const component = await editor()
    document.querySelectorAll<HTMLInputElement>('dialog input[type=checkbox]')[1].click()
    await flushPromises()
    document.querySelector<HTMLInputElement>('input[aria-label="swe"]')!.click()
    document.querySelector<HTMLInputElement>('input[aria-label="eng"]')!.click()
    await tick()
    pdfApiMocks.inspectOcrAvailability.mockResolvedValueOnce({
      supported: true,
      languages: ['eng'],
    })
    findButton('toolbar.pdfa.refreshLanguages').click()
    await flushPromises()
    expect(document.querySelector<HTMLInputElement>('input[aria-label="eng"]')?.checked).toBe(false)
    expect(findButton('toolbar.tableReview.preview').disabled).toBe(true)
    await unmount(component)
  })
  it('keeps review panes keyboard reachable and resets row scroll across pages', async () => {
    const rows = Array.from({ length: 51 }, (_, index) => ({
      page: 1,
      table: 1,
      row: index + 1,
      cells: [`row ${index}`, '-12,50'],
      uncertain: [false, true],
    }))
    pdfApiMocks.previewPdfTables.mockResolvedValueOnce({
      sourceRevision: '12345678-9abc-4def-8123-456789abcdef',
      pageCount: 3,
      rows,
      pagesWithoutTables: [2, 3],
    })
    const component = await editor()
    findButton('toolbar.tableReview.preview').click()
    await flushPromises()
    const pane = document.querySelector<HTMLElement>(
      '[aria-label="toolbar.tableReview.extractedRows"]'
    )!
    expect(pane.tabIndex).toBe(0)
    expect(pane.dir).toBe('ltr')
    expect(pane.querySelector('table')?.dir).toBe('ltr')
    expect(pane.querySelector('td bdi')?.getAttribute('dir')).toBe('auto')
    expect(
      document.querySelector<HTMLElement>('[role=region][aria-label="toolbar.tableReview.source"]')
        ?.tabIndex
    ).toBe(0)
    pane.scrollTop = 500
    pane.scrollLeft = 100
    findButton('toolbar.tableReview.nextRows').click()
    await tick()
    expect(pane.scrollTop).toBe(0)
    expect(pane.scrollLeft).toBe(0)
    expect(pane.textContent).toContain('row 50')
    pane.scrollTop = 500
    pane.scrollLeft = 100
    document.querySelector<HTMLButtonElement>('[aria-label="toolbar.nextPage"]')!.click()
    await flushPromises()
    expect(pane.scrollTop).toBe(0)
    expect(pane.scrollLeft).toBe(0)
    await unmount(component)
  })
  it('cancels a preview and clears opt-ins before retry', async () => {
    let reject!: (reason: unknown) => void
    pdfApiMocks.previewPdfTables.mockReturnValueOnce(new Promise((_, fail) => (reject = fail)))
    const component = await editor()
    document.querySelector<HTMLInputElement>('dialog input[type=checkbox]')!.click()
    await tick()
    findButton('toolbar.tableReview.preview').click()
    await flushPromises()
    const jobId = pdfApiMocks.previewPdfTables.mock.calls.at(-1)![0].jobId
    findButton('dialog.cancel').click()
    await flushPromises()
    expect(pdfApiMocks.cancelOcrSearchablePdf).toHaveBeenCalledWith(jobId)
    reject({ kind: 'InvalidInput', message: 'Table review canceled.' })
    await flushPromises()
    expect(document.querySelector<HTMLInputElement>('dialog input[type=checkbox]')?.checked).toBe(
      false
    )
    expect(findButton('toolbar.tableReview.save').disabled).toBe(true)
    await unmount(component)
  })
  it.each(['preview', 'save'])('explains pending redactions on table %s', async step => {
    const api = step === 'preview' ? pdfApiMocks.previewPdfTables : pdfApiMocks.saveReviewedTables
    api.mockRejectedValueOnce(pendingRedactions)
    const component = await editor()
    findButton('toolbar.tableReview.preview').click()
    await flushPromises()
    if (step === 'save') {
      findButton('toolbar.tableReview.save').click()
      await flushPromises()
    }
    expect(document.querySelector('[role=alert]')?.textContent).toBe(
      'toolbar.export.pendingRedactions'
    )
    expect(findButton('toolbar.tableReview.save').disabled).toBe(true)
    await unmount(component)
  })
  it('reports a refused save safely and discards the old preview', async () => {
    pdfApiMocks.saveReviewedTables.mockRejectedValueOnce({
      kind: 'InvalidInput',
      message: 'private detail',
    })
    const component = await editor()
    findButton('toolbar.tableReview.preview').click()
    await flushPromises()
    findButton('toolbar.tableReview.save').click()
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toBe(
      'toolbar.tableReview.saveRefused'
    )
    expect(document.body.textContent).not.toContain('private detail')
    expect(findButton('toolbar.tableReview.save').disabled).toBe(true)
    await unmount(component)
  })
  it('asks for a fresh review when the native preview no longer matches', async () => {
    pdfApiMocks.saveReviewedTables.mockRejectedValueOnce({
      kind: 'InvalidInput',
      message:
        'The saved preview would differ from the current tables. Review the tables again before saving.',
    })
    const component = await editor()
    findButton('toolbar.tableReview.preview').click()
    await flushPromises()
    findButton('toolbar.tableReview.save').click()
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toBe('toolbar.tableReview.changed')
    expect(findButton('toolbar.tableReview.save').disabled).toBe(true)
    await unmount(component)
  })
  it('does not save after the source tab changes during the picker', async () => {
    let notify!: (id: string | null) => void
    documentStoreMock.subscribeActiveDocument.mockImplementationOnce(listener => {
      notify = listener
      listener('doc-1')
      return () => {}
    })
    saveDialogMock.mockImplementationOnce(async () => {
      notify('doc-2')
      notify('doc-1')
      return 'copy.csv'
    })
    const component = await editor()
    findButton('toolbar.tableReview.preview').click()
    await flushPromises()
    findButton('toolbar.tableReview.save').click()
    await flushPromises()
    expect(pdfApiMocks.saveReviewedTables).not.toHaveBeenCalled()
    expect(document.querySelector('dialog')).toBeNull()
    await unmount(component)
  })
  it('does not save empty results and resets consent after picker cancellation', async () => {
    const component = await editor()
    const hidden = document.querySelector<HTMLInputElement>('dialog input[type=checkbox]')!
    hidden.click()
    await tick()
    findButton('toolbar.tableReview.preview').click()
    await flushPromises()
    saveDialogMock.mockResolvedValueOnce(null)
    findButton('toolbar.tableReview.save').click()
    await flushPromises()
    expect(hidden.checked).toBe(false)
    expect(pdfApiMocks.saveReviewedTables).not.toHaveBeenCalled()
    pdfApiMocks.previewPdfTables.mockResolvedValueOnce({
      sourceRevision: '12345678-9abc-4def-8123-456789abcdef',
      pageCount: 3,
      rows: [],
      pagesWithoutTables: [1, 2, 3],
    })
    findButton('toolbar.tableReview.preview').click()
    await flushPromises()
    expect(findButton('toolbar.tableReview.save').disabled).toBe(true)
    expect(findButton('toolbar.tableReview.excelSave').disabled).toBe(true)
    expect(document.body.textContent).toContain('toolbar.tableReview.empty')
    await unmount(component)
  })
})

describe('Toolbar Word export', () => {
  beforeEach(() => {
    Object.assign(documentStoreMock.activeDocument, { filePath: 'source.pdf' })
    saveDialogMock.mockResolvedValue('copy.docx')
    pdfApiMocks.inspectOcrAvailability.mockResolvedValue({
      supported: true,
      languages: ['eng', 'swe'],
    })
    pdfApiMocks.cancelOcrSearchablePdf.mockResolvedValue(true)
    pdfApiMocks.exportPdfToDocx.mockResolvedValue({
      supported: true,
      outputPath: 'copy.docx',
      reason: '',
      pageCount: 3,
      pagesWithoutText: 0,
      pictureCount: 0,
      ocrPageCount: 0,
    })
  })

  async function editor() {
    const component = mountToolbar()
    findButton('toolbar.export.docx').click()
    await tick()
    expect(document.querySelector('dialog[open]')).not.toBeNull()
    expect(document.querySelector('#word-export-summary')?.textContent).toBe(
      'toolbar.export.docxSummary'
    )
    return component
  }

  async function enableWordOcr() {
    document.querySelector<HTMLInputElement>('#docx-ocr')!.click()
    await flushPromises()
  }

  it('requires explicit installed languages and preserves click order in OCR export', async () => {
    const component = await editor()
    await enableWordOcr()
    const saveCopy = findButton('toolbar.export.docxSave')
    expect(saveCopy.disabled).toBe(true)
    const eng = document.querySelector<HTMLInputElement>('input[aria-label="eng"]')!
    const swe = document.querySelector<HTMLInputElement>('input[aria-label="swe"]')!
    swe.click()
    eng.click()
    await tick()
    expect(document.querySelector('bdi[dir=ltr]')?.textContent).toBe('swe + eng')
    pdfApiMocks.exportPdfToDocx.mockResolvedValueOnce({
      supported: true,
      outputPath: 'copy.docx',
      reason: '',
      pageCount: 3,
      pagesWithoutText: 0,
      pictureCount: 0,
      ocrPageCount: 2,
    })
    saveCopy.click()
    await flushPromises()
    expect(pdfApiMocks.exportPdfToDocx).toHaveBeenCalledWith({
      docId: 'doc-1',
      outputPath: 'copy.docx',
      ocrLanguage: 'swe+eng',
      jobId: expect.any(String),
    })
    expect(document.body.textContent).toContain('toolbar.export.docxOcrPages')
    expect(document.body.textContent).toContain('toolbar.export.docxOcrAccuracy')
    await unmount(component)
  })

  it('does not start an export when canceled while registering progress', async () => {
    let finish!: (value: () => void) => void
    const cleanup = vi.fn()
    vi.mocked(listen).mockReturnValueOnce(new Promise(resolve => (finish = resolve)))
    const component = await editor()
    await enableWordOcr()
    document.querySelector<HTMLInputElement>('input[aria-label="eng"]')!.click()
    await tick()
    findButton('toolbar.export.docxSave').click()
    await flushPromises()
    findButton('dialog.cancel').click()
    await flushPromises()
    expect(pdfApiMocks.exportPdfToDocx).not.toHaveBeenCalled()
    finish(cleanup)
    await flushPromises()
    expect(cleanup).toHaveBeenCalledOnce()
    await unmount(component)
  })

  it('resets hidden consent after cancellation and retains selected languages for retry', async () => {
    let reject!: (reason: unknown) => void
    pdfApiMocks.exportPdfToDocx.mockReturnValueOnce(new Promise((_, fail) => (reject = fail)))
    const component = await editor()
    document.querySelector<HTMLInputElement>('#docx-include-hidden')!.click()
    await enableWordOcr()
    document.querySelector<HTMLInputElement>('input[aria-label="swe"]')!.click()
    document.querySelector<HTMLInputElement>('#docx-mixed-pages')!.click()
    await tick()
    findButton('toolbar.export.docxSave').click()
    await flushPromises()
    findButton('dialog.cancel').click()
    await flushPromises()
    expect(pdfApiMocks.cancelOcrSearchablePdf).toHaveBeenCalledOnce()
    reject({ kind: 'InvalidInput', message: 'Word export canceled.' })
    await flushPromises()
    expect(document.querySelector<HTMLInputElement>('#docx-include-hidden')?.checked).toBe(false)
    expect(document.querySelector<HTMLInputElement>('#docx-mixed-pages')?.checked).toBe(false)
    expect(document.querySelector<HTMLInputElement>('input[aria-label="swe"]')?.checked).toBe(true)
    expect(document.querySelector('[role=alert]')?.textContent).toBe(
      'toolbar.export.docxOcrCanceled'
    )
    await unmount(component)
  })

  it('never falls back to English when no language packs are installed', async () => {
    pdfApiMocks.inspectOcrAvailability.mockResolvedValueOnce({ supported: true, languages: [] })
    const component = await editor()
    await enableWordOcr()
    expect(findButton('toolbar.export.docxSave').disabled).toBe(true)
    expect(document.body.textContent).toContain('toolbar.ocr.noLanguages')
    expect(pdfApiMocks.exportPdfToDocx).not.toHaveBeenCalled()
    await unmount(component)
  })

  it('reports a late cancellation without remaining stuck and ignores unrelated progress', async () => {
    let reject!: (reason: unknown) => void
    pdfApiMocks.exportPdfToDocx.mockReturnValueOnce(new Promise((_, fail) => (reject = fail)))
    pdfApiMocks.cancelOcrSearchablePdf.mockResolvedValueOnce(false)
    const component = await editor()
    await enableWordOcr()
    document.querySelector<HTMLInputElement>('input[aria-label="eng"]')!.click()
    await tick()
    findButton('toolbar.export.docxSave').click()
    await flushPromises()
    const request = pdfApiMocks.exportPdfToDocx.mock.calls.at(-1)![0]
    ocrEvents.handler?.({ payload: { jobId: 'other', completedPages: 3, totalPages: 3 } })
    await tick()
    expect(document.body.textContent).not.toContain('3 / 3')
    ocrEvents.handler?.({ payload: { jobId: request.jobId, completedPages: 1, totalPages: 3 } })
    await tick()
    expect(document.body.textContent).toContain('1 / 3')
    findButton('dialog.cancel').click()
    await flushPromises()
    expect(document.body.textContent).toContain('toolbar.ocr.cancelFailed')
    expect(findButton('dialog.cancel').disabled).toBe(false)
    reject({ kind: 'InvalidInput', message: 'Word export canceled.' })
    await flushPromises()
    await unmount(component)
  })

  it('clears a rejected cancel warning when the export later succeeds and focuses the result', async () => {
    let finish!: (value: unknown) => void
    pdfApiMocks.exportPdfToDocx.mockReturnValueOnce(new Promise(resolve => (finish = resolve)))
    pdfApiMocks.cancelOcrSearchablePdf.mockResolvedValueOnce(false)
    const component = await editor()
    await enableWordOcr()
    document.querySelector<HTMLInputElement>('input[aria-label="eng"]')!.click()
    await tick()
    findButton('toolbar.export.docxSave').click()
    await flushPromises()
    expect(document.activeElement?.getAttribute('role')).toBe('status')
    findButton('dialog.cancel').click()
    await flushPromises()
    expect(document.body.textContent).toContain('toolbar.ocr.cancelFailed')
    finish({
      supported: true,
      outputPath: 'copy.docx',
      reason: '',
      pageCount: 3,
      pagesWithoutText: 0,
      pictureCount: 0,
      ocrPageCount: 1,
    })
    await flushPromises()
    expect(document.body.textContent).not.toContain('toolbar.ocr.cancelFailed')
    expect(document.activeElement?.id).toBe('word-export-summary')
    await unmount(component)
  })

  it('reports an invalid runtime response as an uncertain copy', async () => {
    pdfApiMocks.exportPdfToDocx.mockRejectedValueOnce({
      kind: 'InvalidInput',
      message: 'invalid response',
      details: { kind: 'response_payload_invalid', command: 'export_pdf_to_docx' },
    })
    const component = await editor()
    findButton('toolbar.export.docxSave').click()
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toBe('toolbar.pdfa.copyUnknown')
    await unmount(component)
  })

  it('reports an invalid response as uncertain even while cancellation is pending', async () => {
    let reject!: (reason: unknown) => void
    pdfApiMocks.exportPdfToDocx.mockReturnValueOnce(new Promise((_, fail) => (reject = fail)))
    pdfApiMocks.cancelOcrSearchablePdf.mockReturnValueOnce(new Promise(() => {}))
    const component = await editor()
    await enableWordOcr()
    document.querySelector<HTMLInputElement>('input[aria-label="eng"]')!.click()
    await tick()
    findButton('toolbar.export.docxSave').click()
    await flushPromises()
    findButton('dialog.cancel').click()
    reject({
      kind: 'InvalidInput',
      message: 'invalid response',
      details: { kind: 'response_payload_invalid', command: 'export_pdf_to_docx' },
    })
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toBe('toolbar.pdfa.copyUnknown')
    await unmount(component)
  })

  it('clears consent and language choice when selected OCR packs disappear', async () => {
    pdfApiMocks.exportPdfToDocx.mockRejectedValueOnce({
      kind: 'InvalidInput',
      message: 'Word OCR language unavailable.',
    })
    const component = await editor()
    document.querySelector<HTMLInputElement>('#docx-include-hidden')!.click()
    await enableWordOcr()
    document.querySelector<HTMLInputElement>('input[aria-label="eng"]')!.click()
    await tick()
    findButton('toolbar.export.docxSave').click()
    await flushPromises()
    expect(document.querySelector<HTMLInputElement>('#docx-include-hidden')?.checked).toBe(false)
    expect(document.querySelector<HTMLInputElement>('input[aria-label="eng"]')?.checked).toBe(false)
    expect(document.body.textContent).toContain('toolbar.export.docxOcrUnavailable')
    expect(findButton('toolbar.export.docxSave').disabled).toBe(true)
    await unmount(component)
  })

  it('cancels the OCR job on a tab switch and ignores its late result', async () => {
    let notify!: (id: string | null) => void
    documentStoreMock.subscribeActiveDocument.mockImplementationOnce(listener => {
      notify = listener
      listener('doc-1')
      return () => {}
    })
    let finish!: (value: unknown) => void
    pdfApiMocks.exportPdfToDocx.mockReturnValueOnce(new Promise(resolve => (finish = resolve)))
    const component = await editor()
    await enableWordOcr()
    document.querySelector<HTMLInputElement>('input[aria-label="eng"]')!.click()
    await tick()
    findButton('toolbar.export.docxSave').click()
    await flushPromises()
    const jobId = pdfApiMocks.exportPdfToDocx.mock.calls.at(-1)![0].jobId
    notify('doc-2')
    await flushPromises()
    expect(pdfApiMocks.cancelOcrSearchablePdf).toHaveBeenCalledWith(jobId)
    expect(toastStoreMock.toastError).toHaveBeenCalledWith('toolbar.pdfa.copyUnknown')
    finish({
      supported: true,
      outputPath: 'copy.docx',
      reason: '',
      pageCount: 3,
      pagesWithoutText: 0,
      pictureCount: 0,
      ocrPageCount: 1,
    })
    await flushPromises()
    expect(document.querySelector('dialog')).toBeNull()
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    await unmount(component)
  })

  it('opts into mixed OCR independently of invisible text and resets after a canceled picker', async () => {
    const component = await editor()
    expect(document.querySelector('#docx-mixed-pages')).toBeNull()
    await enableWordOcr()
    const mixed = document.querySelector<HTMLInputElement>('#docx-mixed-pages')!
    const hidden = document.querySelector<HTMLInputElement>('#docx-include-hidden')!
    expect(mixed.checked).toBe(false)
    document.querySelector<HTMLInputElement>('input[aria-label="eng"]')!.click()
    mixed.click()
    await tick()
    saveDialogMock.mockResolvedValueOnce(null)
    findButton('toolbar.export.docxSave').click()
    await flushPromises()
    expect(mixed.checked).toBe(false)
    expect(hidden.checked).toBe(false)
    expect(pdfApiMocks.exportPdfToDocx).not.toHaveBeenCalled()
    mixed.click()
    await tick()
    findButton('toolbar.export.docxSave').click()
    await flushPromises()
    expect(pdfApiMocks.exportPdfToDocx).toHaveBeenCalledWith({
      docId: 'doc-1',
      outputPath: 'copy.docx',
      ocrLanguage: 'eng',
      jobId: expect.any(String),
      recognizeMixedPages: true,
    })
    await unmount(component)
  })

  it('clears mixed-page permission on OCR deselection and unsuccessful export', async () => {
    pdfApiMocks.exportPdfToDocx.mockRejectedValueOnce(new Error('failure'))
    const component = await editor()
    await enableWordOcr()
    document.querySelector<HTMLInputElement>('#docx-mixed-pages')!.click()
    document.querySelector<HTMLInputElement>('#docx-ocr')!.click()
    await tick()
    await enableWordOcr()
    const mixed = document.querySelector<HTMLInputElement>('#docx-mixed-pages')!
    expect(mixed.checked).toBe(false)
    document.querySelector<HTMLInputElement>('input[aria-label="eng"]')!.click()
    mixed.click()
    document.querySelector<HTMLInputElement>('#docx-include-hidden')!.click()
    await tick()
    findButton('toolbar.export.docxSave').click()
    await flushPromises()
    expect(pdfApiMocks.exportPdfToDocx).toHaveBeenCalledWith(
      expect.objectContaining({ includeHiddenText: true, recognizeMixedPages: true })
    )
    expect(mixed.checked).toBe(false)
    expect(document.querySelector<HTMLInputElement>('#docx-include-hidden')?.checked).toBe(false)
    await unmount(component)
  })

  it('saves a new Word file and reports success only for the chosen output', async () => {
    const component = await editor()
    expect(document.querySelector<HTMLInputElement>('#docx-include-hidden')?.checked).toBe(false)
    findButton('toolbar.export.docxSave').click()
    await flushPromises()
    expect(saveDialogMock).toHaveBeenCalledWith(
      expect.objectContaining({
        defaultPath: 'source.docx',
        filters: [{ name: 'toolbar.export.docx', extensions: ['docx'] }],
      })
    )
    expect(pdfApiMocks.exportPdfToDocx).toHaveBeenCalledWith({
      docId: 'doc-1',
      outputPath: 'copy.docx',
    })
    expect(document.querySelector('[role=status]')?.textContent).toContain(
      'toolbar.export.docxSaved'
    )
    expect(document.querySelector('[role=status]')?.textContent).toContain(
      'toolbar.export.docxPictures:0'
    )
    expect(document.querySelector('dialog')).not.toBeNull()
    expect(document.querySelector('[role=alert]')).toBeNull()
    await unmount(component)
  })

  it('retains the partial-coverage warning until dismissed', async () => {
    pdfApiMocks.exportPdfToDocx.mockResolvedValueOnce({
      supported: true,
      outputPath: 'copy.docx',
      reason: '',
      pageCount: 3,
      pagesWithoutText: 1,
      pictureCount: 2,
      ocrPageCount: 0,
    })
    const component = await editor()
    findButton('toolbar.export.docxSave').click()
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toBe(
      'toolbar.export.docxMissingText'
    )
    expect(document.querySelector('[role=status]')?.textContent).toContain(
      'toolbar.export.docxSaved'
    )
    expect(document.querySelector('[role=status]')?.textContent).toContain(
      'toolbar.export.docxPictures:2'
    )
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    findButton('actions.close').click()
    await tick()
    expect(document.querySelector('dialog')).toBeNull()
    await unmount(component)
  })

  it('only includes hidden text when explicitly selected and resets after closing', async () => {
    const component = await editor()
    const checkbox = document.querySelector<HTMLInputElement>('#docx-include-hidden')!
    expect(checkbox.checked).toBe(false)
    expect(checkbox.getAttribute('aria-describedby')).toBe('docx-include-hidden-help')
    checkbox.click()
    await tick()
    findButton('toolbar.export.docxSave').click()
    await flushPromises()
    expect(pdfApiMocks.exportPdfToDocx).toHaveBeenCalledWith({
      docId: 'doc-1',
      outputPath: 'copy.docx',
      includeHiddenText: true,
    })
    findButton('actions.close').click()
    await tick()
    findButton('toolbar.export.docx').click()
    await tick()
    expect(document.querySelector<HTMLInputElement>('#docx-include-hidden')?.checked).toBe(false)
    await unmount(component)
  })

  it('resets the option after picker cancellation and failed attempts', async () => {
    const component = await editor()
    const checkbox = document.querySelector<HTMLInputElement>('#docx-include-hidden')!
    saveDialogMock.mockResolvedValueOnce(null)
    checkbox.click()
    await tick()
    findButton('toolbar.export.docxSave').click()
    await flushPromises()
    expect(checkbox.checked).toBe(false)
    expect(pdfApiMocks.exportPdfToDocx).not.toHaveBeenCalled()
    checkbox.click()
    await tick()
    pdfApiMocks.exportPdfToDocx.mockResolvedValueOnce({
      supported: false,
      outputPath: null,
      reason: '',
      pageCount: 3,
      pagesWithoutText: 3,
      pictureCount: 0,
      ocrPageCount: 0,
    })
    findButton('toolbar.export.docxSave').click()
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toBe(
      'toolbar.export.docxWordNoTextIncluded'
    )
    expect(checkbox.checked).toBe(false)
    checkbox.click()
    await tick()
    expect(document.querySelector('[role=alert]')).toBeNull()
    await unmount(component)
  })

  it('snapshots the chosen hidden-text policy while the picker is pending', async () => {
    let finish!: (value: string | null) => void
    saveDialogMock.mockReturnValueOnce(new Promise(resolve => (finish = resolve)))
    const component = await editor()
    const checkbox = document.querySelector<HTMLInputElement>('#docx-include-hidden')!
    checkbox.click()
    await tick()
    findButton('toolbar.export.docxSave').click()
    await tick()
    expect(checkbox.disabled).toBe(true)
    checkbox.checked = false
    checkbox.dispatchEvent(new Event('change', { bubbles: true }))
    finish('copy.docx')
    await flushPromises()
    expect(pdfApiMocks.exportPdfToDocx).toHaveBeenCalledWith({
      docId: 'doc-1',
      outputPath: 'copy.docx',
      includeHiddenText: true,
    })
    await unmount(component)
  })

  it.each([-1, 1.5, Number.MAX_SAFE_INTEGER + 1])(
    'rejects invalid picture count %s',
    async pictureCount => {
      pdfApiMocks.exportPdfToDocx.mockResolvedValueOnce({
        supported: true,
        outputPath: 'copy.docx',
        reason: '',
        pageCount: 3,
        pagesWithoutText: 0,
        pictureCount,
        ocrPageCount: 0,
      })
      const component = await editor()
      findButton('toolbar.export.docxSave').click()
      await flushPromises()
      expect(document.querySelector('[role=alert]')?.textContent).toBe('toolbar.pdfa.copyUnknown')
      expect(document.querySelector('[role=status]')).toBeNull()
      await unmount(component)
    }
  )

  it.each([
    { pageCount: 2, pagesWithoutText: 2, pictureCount: 0 },
    { pageCount: 3, pagesWithoutText: 3, pictureCount: 1 },
  ])('does not present malformed no-text results as OCR advice', async result => {
    pdfApiMocks.exportPdfToDocx.mockResolvedValueOnce({
      supported: false,
      outputPath: null,
      reason: '',
      ocrPageCount: 0,
      ...result,
    })
    const component = await editor()
    findButton('toolbar.export.docxSave').click()
    await flushPromises()
    const alert = document.querySelector<HTMLElement>('[role=alert]')!
    expect(alert.textContent).toBe('toolbar.pdfa.copyUnknown')
    expect(document.activeElement).toBe(alert)
    await unmount(component)
  })

  it('handles picker cancellation, bad extensions, no selectable text, and mismatched output safely', async () => {
    const component = await editor()
    saveDialogMock.mockResolvedValueOnce(null).mockResolvedValueOnce('copy.txt')
    const saveCopy = findButton('toolbar.export.docxSave')
    saveCopy.click()
    await flushPromises()
    expect(saveCopy.disabled).toBe(false)
    saveCopy.click()
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toBe('toolbar.export.docxNewFile')
    expect(pdfApiMocks.exportPdfToDocx).not.toHaveBeenCalled()
    pdfApiMocks.exportPdfToDocx.mockResolvedValueOnce({
      supported: false,
      outputPath: null,
      reason: 'native detail',
      pageCount: 3,
      pagesWithoutText: 3,
      pictureCount: 0,
      ocrPageCount: 0,
    })
    saveCopy.click()
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toBe(
      'toolbar.export.docxWordNoTextExcluded'
    )
    pdfApiMocks.exportPdfToDocx.mockResolvedValueOnce({
      supported: true,
      outputPath: 'other.docx',
      reason: '',
      pageCount: 3,
      pagesWithoutText: 0,
      pictureCount: 0,
      ocrPageCount: 0,
    })
    saveCopy.click()
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toBe('toolbar.pdfa.copyUnknown')
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    await unmount(component)
  })

  it('prevents concurrent saves and ignores a late result after a tab switch', async () => {
    let notify!: (id: string | null) => void
    documentStoreMock.subscribeActiveDocument.mockImplementationOnce(listener => {
      notify = listener
      listener('doc-1')
      return () => {}
    })
    let finish!: (value: unknown) => void
    pdfApiMocks.exportPdfToDocx.mockReturnValueOnce(new Promise(resolve => (finish = resolve)))
    const component = await editor()
    document.querySelector<HTMLInputElement>('#docx-include-hidden')!.click()
    await tick()
    const saveCopy = findButton('toolbar.export.docxSave')
    saveCopy.click()
    saveCopy.click()
    await flushPromises()
    expect(pdfApiMocks.exportPdfToDocx).toHaveBeenCalledOnce()
    expect(saveCopy.disabled).toBe(true)
    notify('doc-2')
    notify('doc-1')
    await flushPromises()
    expect(document.querySelector('dialog')).toBeNull()
    expect(toastStoreMock.toastError).toHaveBeenCalledWith('toolbar.pdfa.copyUnknown')
    expect(findButton('toolbar.export.docx').disabled).toBe(true)
    finish({
      supported: true,
      outputPath: 'copy.docx',
      reason: '',
      pageCount: 3,
      pagesWithoutText: 0,
      pictureCount: 0,
      ocrPageCount: 0,
    })
    await flushPromises()
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    expect(findButton('toolbar.export.docx').disabled).toBe(false)
    findButton('toolbar.export.docx').click()
    await tick()
    expect(document.querySelector<HTMLInputElement>('#docx-include-hidden')?.checked).toBe(false)
    await unmount(component)
  })

  it('only opens one save picker and permits retry after cancel', async () => {
    let finish!: (value: string | null) => void
    saveDialogMock.mockReturnValueOnce(new Promise(resolve => (finish = resolve)))
    const component = await editor()
    const saveCopy = findButton('toolbar.export.docxSave')
    saveCopy.click()
    saveCopy.click()
    await flushPromises()
    expect(saveDialogMock).toHaveBeenCalledOnce()
    expect(pdfApiMocks.exportPdfToDocx).not.toHaveBeenCalled()
    finish(null)
    await flushPromises()
    expect(saveCopy.disabled).toBe(false)
    await unmount(component)
  })

  it('explains how to resolve pending redactions before Word export', async () => {
    pdfApiMocks.exportPdfToDocx.mockRejectedValueOnce(pendingRedactions)
    const component = await editor()
    findButton('toolbar.export.docxSave').click()
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toBe(
      'toolbar.export.pendingRedactions'
    )
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    await unmount(component)
  })

  it('rejects a changed source identity during the picker and keeps native errors private', async () => {
    const component = await editor()
    saveDialogMock.mockImplementationOnce(async () => {
      Object.assign(documentStoreMock.activeDocument, { filePath: 'changed.pdf' })
      return 'copy.docx'
    })
    findButton('toolbar.export.docxSave').click()
    await flushPromises()
    expect(pdfApiMocks.exportPdfToDocx).not.toHaveBeenCalled()
    expect(toastStoreMock.toastError).toHaveBeenCalledWith('toolbar.export.docxSourceChanged')
    await unmount(component)

    Object.assign(documentStoreMock.activeDocument, { filePath: 'source.pdf' })
    const next = await editor()
    pdfApiMocks.exportPdfToDocx.mockRejectedValueOnce(new Error('private detail'))
    findButton('toolbar.export.docxSave').click()
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toBe('toolbar.export.docxFailed')
    expect(document.body.textContent).not.toContain('private detail')
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    await unmount(next)
  })

  it('does not export if the tab switches away and back while choosing a path', async () => {
    let notify!: (id: string | null) => void
    documentStoreMock.subscribeActiveDocument.mockImplementationOnce(listener => {
      notify = listener
      listener('doc-1')
      return () => {}
    })
    saveDialogMock.mockImplementationOnce(async () => {
      notify('doc-2')
      notify('doc-1')
      return 'copy.docx'
    })
    const component = await editor()
    findButton('toolbar.export.docxSave').click()
    await flushPromises()
    expect(pdfApiMocks.exportPdfToDocx).not.toHaveBeenCalled()
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    expect(toastStoreMock.toastError).toHaveBeenCalledWith('toolbar.export.docxSourceChanged')
    await unmount(component)
  })
})

describe('Toolbar password copies', () => {
  const outputPath = 'copy.pdf'
  const userPassword = crypto.randomUUID()
  const ownerPassword = crypto.randomUUID()
  const currentOwnerPassword = crypto.randomUUID()

  async function openDialog(mode: 'protect' | 'change' | 'remove') {
    Object.assign(documentStoreMock.activeDocument, {
      filePath: 'source.pdf',
      isEncrypted: mode !== 'protect',
    })
    saveDialogMock.mockResolvedValue(outputPath)
    const result = { supported: true, outputPath }
    pdfApiMocks.passwordProtectPdf.mockResolvedValue(result)
    pdfApiMocks.changePdfPassword.mockResolvedValue(result)
    pdfApiMocks.removePdfPassword.mockResolvedValue(result)
    const component = mountToolbar()
    const labels = {
      protect: 'security.passwordProtect',
      change: 'security.changePassword',
      remove: 'security.removePassword',
    }
    findButton(labels[mode]).click()
    await tick()
    expect(document.querySelector('dialog[open]')).not.toBeNull()
    return component
  }

  function enterPasswords() {
    setInputValue('#copy-open', userPassword)
    setInputValue('#copy-owner', ownerPassword)
  }

  it.each(['protect', 'change'] as const)(
    'sends distinct passwords and explicit permissions in %s mode',
    async mode => {
      const component = await openDialog(mode)
      const fields = [...document.querySelectorAll<HTMLInputElement>('dialog input[type=password]')]
      expect(fields).toHaveLength(mode === 'protect' ? 2 : 3)
      const action = findButton('security.saveCopy')
      expect(action.disabled).toBe(true)
      enterPasswords()
      await tick()
      if (mode === 'change') {
        expect(action.disabled).toBe(true)
        setInputValue('#copy-current', currentOwnerPassword)
      }
      const permissions = [
        ...document.querySelectorAll<HTMLInputElement>('dialog input[type=checkbox]'),
      ]
      expect(permissions).toHaveLength(3)
      expect(permissions.every(field => !field.checked)).toBe(true)
      permissions[0].click()
      permissions[2].click()
      await tick()
      action.click()
      await flushPromises()
      expect(saveDialogMock).toHaveBeenCalledWith(
        expect.objectContaining({ defaultPath: 'source_protected.pdf' })
      )
      const request = {
        docId: 'doc-1',
        outputPath,
        options: {
          userPassword,
          ownerPassword,
          allowPrinting: true,
          allowCopying: false,
          allowModification: true,
        },
      }
      if (mode === 'protect') {
        expect(pdfApiMocks.passwordProtectPdf).toHaveBeenCalledWith(request)
        expect(pdfApiMocks.changePdfPassword).not.toHaveBeenCalled()
      } else {
        expect(pdfApiMocks.changePdfPassword).toHaveBeenCalledWith({
          ...request,
          currentOwnerPassword,
        })
        expect(pdfApiMocks.passwordProtectPdf).not.toHaveBeenCalled()
      }
      expect(toastStoreMock.toastSuccess).toHaveBeenCalledWith('security.protectedSaved')
      expect(document.activeElement?.textContent).toBe('toolbar.menu.protect')
      expect(document.querySelector('dialog')).toBeNull()
      expect(fields.every(field => !field.value)).toBe(true)
      expect(localStorage.length).toBe(0)
      await unmount(component)
    }
  )

  it('removes protection only with the current owner password', async () => {
    const component = await openDialog('remove')
    expect(document.querySelectorAll('dialog input')).toHaveLength(1)
    const action = findButton('security.saveCopy')
    expect(action.disabled).toBe(true)
    setInputValue('#copy-current', currentOwnerPassword)
    await tick()
    action.click()
    await flushPromises()
    expect(saveDialogMock).toHaveBeenCalledWith(
      expect.objectContaining({ defaultPath: 'source_unprotected.pdf' })
    )
    expect(pdfApiMocks.removePdfPassword).toHaveBeenCalledWith({
      docId: 'doc-1',
      ownerPassword: currentOwnerPassword,
      outputPath,
    })
    expect(toastStoreMock.toastSuccess).toHaveBeenCalledWith('security.unprotectedSaved')
    await unmount(component)
  })

  it('rejects invalid and identical passwords before choosing a destination and wipes on cancel', async () => {
    const component = await openDialog('protect')
    const action = findButton('security.saveCopy')
    const field = document.querySelector<HTMLInputElement>('#copy-open')!
    setInputValue('#copy-open', userPassword)
    for (const invalid of ['', '  ', userPassword, 'é'.repeat(64), 'x\u0001', 'Ａ']) {
      setInputValue('#copy-owner', invalid)
      await tick()
      expect(action.disabled).toBe(true)
    }
    setInputValue('#copy-owner', 'é'.repeat(63) + 'x')
    await tick()
    expect(action.disabled).toBe(false)
    findButton('dialog.cancel').click()
    await tick()
    expect(field.value).toBe('')
    expect(saveDialogMock).not.toHaveBeenCalled()
    expect(document.querySelector('dialog')).toBeNull()
    await unmount(component)
  })

  it('does not export on picker cancellation, source overwrite, or a switch away and back', async () => {
    const dispose = vi.fn()
    let notify!: (id: string | null) => void
    documentStoreMock.subscribeActiveDocument.mockImplementationOnce(listener => {
      notify = listener
      listener('doc-1')
      return dispose
    })
    const component = await openDialog('protect')
    const action = findButton('security.saveCopy')
    const field = document.querySelector<HTMLInputElement>('#copy-owner')!
    enterPasswords()
    await tick()
    saveDialogMock
      .mockResolvedValueOnce(null)
      .mockResolvedValueOnce('source.pdf')
      .mockImplementationOnce(async () => {
        notify('doc-2')
        notify('doc-1')
        return outputPath
      })
    action.click()
    await flushPromises()
    expect(action.disabled).toBe(false)
    action.click()
    await flushPromises()
    expect(document.querySelector('dialog [role=alert]')?.textContent).toBe('security.chooseCopy')
    action.click()
    await flushPromises()
    expect(dispose).toHaveBeenCalledOnce()
    expect(field.value).toBe('')
    expect(pdfApiMocks.passwordProtectPdf).not.toHaveBeenCalled()
    expect(toastStoreMock.toastError).toHaveBeenCalledWith('security.sourceChanged')
    expect(document.querySelector('dialog')).toBeNull()
    await unmount(component)
  })

  it('clears fields at dispatch, blocks duplicate writes and never displays native error details', async () => {
    const component = await openDialog('change')
    enterPasswords()
    setInputValue('#copy-current', currentOwnerPassword)
    let reject!: (error: unknown) => void
    pdfApiMocks.changePdfPassword.mockReturnValueOnce(
      new Promise((_, fail) => {
        reject = fail
      })
    )
    const action = findButton('security.saveCopy')
    await tick()
    action.click()
    action.click()
    await flushPromises()
    expect(pdfApiMocks.changePdfPassword).toHaveBeenCalledOnce()
    expect(action.disabled).toBe(true)
    expect(document.querySelector('dialog [role=status]')?.textContent).toBe('security.saving')
    for (const field of document.querySelectorAll<HTMLInputElement>(
      'dialog input[type=password]'
    )) {
      expect(field.value).toBe('')
    }
    reject({ code: 'Unauthorized', message: currentOwnerPassword })
    await flushPromises()
    expect(document.querySelector('dialog [role=alert]')?.textContent).toBe(
      'security.ownerRejected'
    )
    expect(document.body.textContent).not.toContain(currentOwnerPassword)
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    expect(toastStoreMock.toastError).not.toHaveBeenCalled()
    await unmount(component)
  })
})

describe('Toolbar direct insertions', () => {
  const controls = {
    text: 'toolbar.insert.textBox',
    image: 'toolbar.insert.image',
    link: 'toolbar.insert.link',
    rectangle: 'toolbar.tools.rectangle',
    oval: 'toolbar.annotate.oval',
    line: 'toolbar.insert.line',
  } as const

  async function editor(kind: keyof typeof controls, width: number, height: number) {
    Object.assign(documentStoreMock.activeDocument, { filePath: 'source.pdf' })
    documentStoreMock.currentPage = 2
    pdfApiMocks.getPageDimensions.mockResolvedValueOnce({ width, height })
    pdfApiMocks.applyDirectContentEdits.mockResolvedValue({
      outputPath: 'edited.pdf',
      addedContentObjectCount: kind === 'link' ? 0 : 1,
      addedLinkAnnotationCount: kind === 'link' ? 1 : 0,
    })
    saveDialogMock.mockResolvedValue('edited.pdf')
    const component = mountToolbar()
    const button = [
      ...document.querySelectorAll<HTMLButtonElement>('button.menu-action[aria-haspopup="dialog"]'),
    ].find(item => item.textContent?.trim() === controls[kind])
    expect(button).toBeDefined()
    button!.click()
    await flushPromises()
    expect(document.querySelector('dialog[open]')).not.toBeNull()
    expect(pdfApiMocks.getPageDimensions).toHaveBeenCalledWith('doc-1', 1)
    return component
  }

  const cases = (['text', 'image', 'link', 'rectangle', 'oval', 'line'] as const).flatMap(kind => [
    { kind, rotation: 90, width: 240, height: 360 },
    { kind, rotation: 180, width: 360, height: 240 },
    { kind, rotation: 270, width: 240, height: 360 },
  ])

  it.each(cases)(
    'submits $kind at entered displayed coordinates for $rotation degree pages',
    async ({ kind, width, height }) => {
      const component = await editor(kind, width, height)
      if (kind === 'text') setInputValue('#edit-text', 'Example')
      if (kind === 'image') {
        openDialogMock.mockResolvedValueOnce('fixtures/example.png')
        findButton('toolbar.insert.chooseImage').click()
        await flushPromises()
        expect(document.querySelector('dialog')?.textContent).toContain('example.png')
        expect(document.querySelector('dialog')?.textContent).not.toContain('fixtures/')
      }
      if (kind === 'link') setInputValue('#insert-link-url', 'https://example.test/page')
      setInputValue('.bounds label:nth-child(1) input', '17')
      setInputValue('.bounds label:nth-child(2) input', '19')
      setInputValue('.bounds label:nth-child(3) input', '65')
      setInputValue('.bounds label:nth-child(4) input', '34')
      await tick()
      const saveCopy = findButton('security.saveCopy')
      expect(saveCopy.disabled).toBe(false)
      saveCopy.click()
      await flushPromises()
      const request = pdfApiMocks.applyDirectContentEdits.mock.calls[0][0]
      expect(request).toMatchObject({ docId: 'doc-1', outputPath: 'edited.pdf', linkDeletions: [] })
      const addition = request.additions[0]
      expect(addition).toMatchObject({
        pageIndex: 1,
        bounds: { x: 17, y: 19, width: 65, height: 34 },
      })
      if (kind === 'text') expect(addition).toMatchObject({ kind: 'textBox', text: 'Example' })
      else if (kind === 'image')
        expect(addition).toMatchObject({ kind: 'image', imagePath: 'fixtures/example.png' })
      else if (kind === 'link')
        expect(addition).toMatchObject({ kind: 'link', url: 'https://example.test/page' })
      else
        expect(addition).toMatchObject({ kind: 'shape', shape: kind === 'oval' ? 'ellipse' : kind })
      expect(toastStoreMock.toastSuccess).toHaveBeenCalledWith('toolbar.insert.saved')
      await unmount(component)
    }
  )

  it.each([
    { kind: 'text', expected: [72, 72, 240, 48] },
    { kind: 'image', expected: [72, 72, 180, 120] },
    { kind: 'link', expected: [72, 72, 240, 36] },
    { kind: 'rectangle', expected: [72, 144, 180, 96] },
    { kind: 'oval', expected: [72, 144, 180, 96] },
    { kind: 'line', expected: [72, 144, 180, 72] },
  ] as const)('preserves the familiar large-page default for $kind', async ({ kind, expected }) => {
    const component = await editor(kind, 480, 720)
    expect(
      [...document.querySelectorAll<HTMLInputElement>('.bounds input')].map(input =>
        Number(input.value)
      )
    ).toEqual(expected)
    await unmount(component)
  })

  it.each(['text', 'image', 'link', 'rectangle', 'oval', 'line'] as const)(
    'fits the default %s box inside a small visible page',
    async kind => {
      const component = await editor(kind, 120, 90)
      const values = [...document.querySelectorAll<HTMLInputElement>('.bounds input')].map(input =>
        Number(input.value)
      )
      const [x, y, width, height] = values
      expect(x).toBeGreaterThanOrEqual(0)
      expect(y).toBeGreaterThanOrEqual(0)
      expect(width).toBeGreaterThan(0)
      expect(height).toBeGreaterThan(0)
      expect(x + width).toBeLessThanOrEqual(120)
      expect(y + height).toBeLessThanOrEqual(90)
      if (kind === 'rectangle' || kind === 'oval' || kind === 'line') {
        expect(x).toBeGreaterThanOrEqual(1)
        expect(y).toBeGreaterThanOrEqual(1)
        expect(x + width).toBeLessThanOrEqual(119)
        expect(y + height).toBeLessThanOrEqual(89)
      }
      await unmount(component)
    }
  )

  it('rejects invalid URLs and boxes outside the visible page', async () => {
    const component = await editor('link', 240, 360)
    const saveCopy = findButton('security.saveCopy')
    for (const invalid of [
      '',
      'javascript:example',
      'https://',
      'https://example.test/a b',
      'mailto:invalid',
      'https://example.test/a\u0000b',
      'https://example.test/a\u202eb',
    ]) {
      setInputValue('#insert-link-url', invalid)
      await tick()
      expect(saveCopy.disabled).toBe(true)
    }
    setInputValue('#insert-link-url', 'mailto:hello@example.test')
    setInputValue('.bounds label:nth-child(1) input', '201')
    setInputValue('.bounds label:nth-child(3) input', '40')
    await tick()
    expect(saveCopy.disabled).toBe(true)
    setInputValue('.bounds label:nth-child(1) input', '200')
    await tick()
    expect(saveCopy.disabled).toBe(false)
    saveCopy.click()
    await flushPromises()
    expect(pdfApiMocks.applyDirectContentEdits.mock.calls[0][0].additions[0]).toMatchObject({
      kind: 'link',
      url: 'mailto:hello@example.test',
      bounds: { x: 200, width: 40 },
    })
    await unmount(component)
  })

  it('rejects multiline URL paste without changing the existing address', async () => {
    const component = await editor('link', 240, 360)
    setInputValue('#insert-link-url', 'https://example.test')
    await tick()
    const input = document.querySelector<HTMLInputElement>('#insert-link-url')!
    const event = new Event('paste', { bubbles: true, cancelable: true })
    Object.defineProperty(event, 'clipboardData', {
      value: { getData: () => 'https://one.test\nhttps://two.test' },
    })
    input.dispatchEvent(event)
    await tick()
    expect(event.defaultPrevented).toBe(true)
    expect(input.value).toBe('https://example.test')
    expect(document.querySelector('dialog [role=alert]')?.textContent).toBe(
      'toolbar.insert.linkUrlHelp'
    )
    await unmount(component)
  })

  it('warns about clipping while permitting intentional shape placement at a page edge', async () => {
    const component = await editor('rectangle', 240, 360)
    expect(document.querySelector('#insert-shape-help')?.textContent).toBe(
      'toolbar.insert.shapeStrokeHelp'
    )
    const input = document.querySelector<HTMLInputElement>('.bounds input')!
    expect(input.getAttribute('aria-describedby')).toBe('insert-shape-help')
    setInputValue('.bounds label:nth-child(1) input', '0')
    setInputValue('.bounds label:nth-child(2) input', '0')
    await tick()
    const saveCopy = findButton('security.saveCopy')
    expect(saveCopy.disabled).toBe(false)
    saveCopy.click()
    await flushPromises()
    expect(pdfApiMocks.applyDirectContentEdits.mock.calls[0][0].additions[0]).toMatchObject({
      kind: 'shape',
      bounds: { x: 0, y: 0 },
    })
    await unmount(component)
  })

  it('refuses to overwrite a selected image and lets the user retry', async () => {
    const component = await editor('image', 240, 360)
    openDialogMock.mockResolvedValueOnce('fixtures/example.png')
    findButton('toolbar.insert.chooseImage').click()
    await flushPromises()
    saveDialogMock.mockResolvedValueOnce('fixtures/example.png')
    findButton('security.saveCopy').click()
    await flushPromises()
    expect(document.querySelector('dialog [role=alert]')?.textContent).toBe('security.chooseCopy')
    expect(pdfApiMocks.applyDirectContentEdits).not.toHaveBeenCalled()
    findButton('security.saveCopy').click()
    await flushPromises()
    expect(pdfApiMocks.applyDirectContentEdits).toHaveBeenCalledOnce()
    await unmount(component)
  })

  it('does not insert an image after the source tab changes during its picker', async () => {
    let notify!: (id: string | null) => void
    documentStoreMock.subscribeActiveDocument.mockImplementationOnce(listener => {
      notify = listener
      listener('doc-1')
      return () => {}
    })
    openDialogMock.mockImplementationOnce(async () => {
      notify('doc-2')
      notify('doc-1')
      return 'fixtures/example.png'
    })
    const component = await editor('image', 240, 360)
    findButton('toolbar.insert.chooseImage').click()
    await flushPromises()
    expect(document.querySelector('dialog')).toBeNull()
    expect(toastStoreMock.toastError).toHaveBeenCalledWith('toolbar.insert.changed')
    expect(pdfApiMocks.applyDirectContentEdits).not.toHaveBeenCalled()
    await unmount(component)
  })

  it('locks the selected position while the output picker is open', async () => {
    let finishPicker!: (value: string | null) => void
    const component = await editor('rectangle', 240, 360)
    setInputValue('.bounds label:nth-child(1) input', '13')
    await tick()
    saveDialogMock.mockReturnValueOnce(new Promise(resolve => (finishPicker = resolve)))
    findButton('security.saveCopy').click()
    await flushPromises()
    const x = document.querySelector<HTMLInputElement>('.bounds label:nth-child(1) input')!
    expect(x.closest('fieldset')?.disabled).toBe(true)
    x.value = '60'
    x.dispatchEvent(new Event('input', { bubbles: true }))
    finishPicker('edited.pdf')
    await flushPromises()
    expect(pdfApiMocks.applyDirectContentEdits.mock.calls[0][0].additions[0]).toMatchObject({
      kind: 'shape',
      bounds: { x: 13 },
    })
    await unmount(component)
  })

  it('does not insert after the source page changes during the output picker', async () => {
    const component = await editor('rectangle', 240, 360)
    saveDialogMock.mockImplementationOnce(async () => {
      documentStoreMock.currentPage = 3
      return 'edited.pdf'
    })
    findButton('security.saveCopy').click()
    await flushPromises()
    expect(document.querySelector('dialog')).toBeNull()
    expect(toastStoreMock.toastError).toHaveBeenCalledWith('toolbar.insert.changed')
    expect(pdfApiMocks.applyDirectContentEdits).not.toHaveBeenCalled()
    await unmount(component)
  })

  it.each([0, -1, Number.NaN])(
    'blocks insertion when display geometry is invalid: %s',
    async width => {
      const component = await editor('image', width, 360)
      expect(document.querySelector('dialog [role=alert]')?.textContent).toBe(
        'toolbar.insert.loadFailed'
      )
      expect(findButton('security.saveCopy').disabled).toBe(true)
      expect(pdfApiMocks.applyDirectContentEdits).not.toHaveBeenCalled()
      await unmount(component)
    }
  )

  it('refuses a shape default that cannot fit its stroke within the page', async () => {
    const component = await editor('rectangle', 2, 20)
    expect(document.querySelector('dialog [role=alert]')?.textContent).toBe(
      'toolbar.insert.boundsError'
    )
    expect(findButton('security.saveCopy').disabled).toBe(true)
    expect(pdfApiMocks.applyDirectContentEdits).not.toHaveBeenCalled()
    await unmount(component)
  })
})

describe('Toolbar page editor', () => {
  const outputPath = 'edited.pdf'
  const bounds = { x: 12, y: 30, width: 130, height: 24 }
  const saved = { supported: true, reason: '', outputPath }
  const item = {
    pageIndex: 1,
    bounds,
    label: null,
    target: null,
    fontName: null,
    fontSize: null,
    color: null,
  }

  async function editor(menu: 'textBox' | 'replaceText' | 'inspectObjects') {
    Object.assign(documentStoreMock.activeDocument, { filePath: 'source.pdf' })
    documentStoreMock.currentPage = 2
    saveDialogMock.mockResolvedValue(outputPath)
    pdfApiMocks.applyDirectContentEdits.mockResolvedValue({
      outputPath,
      addedContentObjectCount: 1,
    })
    pdfApiMocks.applyDirectObjectEdits.mockResolvedValue(saved)
    pdfApiMocks.editDirectPageObject.mockResolvedValue(saved)
    pdfApiMocks.replaceDirectText.mockResolvedValue(saved)
    pdfApiMocks.inspectDirectPageObjects.mockResolvedValue({
      pageIndex: 1,
      pageWidth: 612,
      pageHeight: 792,
      warnings: [],
      objects: [
        { ...item, kind: 'link' },
        { ...item, kind: 'shape', objectId: 'shape-1' },
        { ...item, kind: 'image', objectId: 'image-1' },
        { ...item, kind: 'text', objectId: 'text-1', label: 'Original' },
      ],
    })
    const component = mountToolbar()
    findButton('toolbar.insert.' + menu).click()
    await flushPromises()
    expect(document.querySelector('dialog[open]')).not.toBeNull()
    return { component, save: findButton('security.saveCopy') }
  }

  it('saves ASCII text in the original direct-edit format', async () => {
    const { component, save } = await editor('textBox')
    expect(save.disabled).toBe(true)
    setInputValue('#edit-text', 'Reviewed')
    await tick()
    save.click()
    await flushPromises()
    expect(pdfApiMocks.applyDirectContentEdits).toHaveBeenCalledWith({
      docId: 'doc-1',
      outputPath,
      linkDeletions: [],
      additions: [
        {
          kind: 'textBox',
          text: 'Reviewed',
          pageIndex: 1,
          style: { color: '#111111', fontSize: 14 },
          bounds: { x: 72, y: 72, width: 240, height: 48 },
        },
      ],
    })
    expect(document.activeElement?.textContent).toBe('toolbar.menu.insert')
    await unmount(component)
  })

  it('confirms before discarding a typed text-box draft on native close', async () => {
    const { component } = await editor('textBox')
    setInputValue('#edit-text', 'Draft')
    await tick()
    window.dispatchEvent(new Event('900pdf:close-page-editor'))
    await tick()
    expect(document.querySelector('[role=alertdialog]')).not.toBeNull()
    findButton('toolbar.insert.keepEditing').click()
    await tick()
    expect(document.querySelector<HTMLInputElement>('#edit-text')?.value).toBe('Draft')
    await unmount(component)
  })

  it('requires an explicitly chosen TrueType font for Unicode and rejects out-of-page boxes', async () => {
    const { component, save } = await editor('textBox')
    setInputValue('#edit-text', 'Résumé')
    await tick()
    expect(save.disabled).toBe(true)
    openDialogMock
      .mockResolvedValueOnce(null)
      .mockResolvedValueOnce('other.otf')
      .mockResolvedValueOnce('fixture.ttf')
    const choose = findButton('toolbar.insert.chooseFont')
    choose.click()
    await flushPromises()
    expect(save.disabled).toBe(true)
    choose.click()
    await flushPromises()
    expect(save.disabled).toBe(true)
    choose.click()
    await flushPromises()
    expect(openDialogMock).toHaveBeenCalledWith(
      expect.objectContaining({
        filters: [{ name: 'TrueType', extensions: ['ttf'] }],
      })
    )
    setInputValue('.bounds input', '601')
    await tick()
    expect(save.disabled).toBe(true)
    setInputValue('.bounds input', '54')
    setInputValue('#font-size', '18')
    await tick()
    save.click()
    await flushPromises()
    expect(pdfApiMocks.applyDirectContentEdits).toHaveBeenCalledWith({
      docId: 'doc-1',
      outputPath,
      linkDeletions: [],
      additions: [
        {
          kind: 'textBox',
          pageIndex: 1,
          text: 'Résumé',
          bounds: { x: 54, y: 72, width: 240, height: 48 },
          style: { color: '#111111', fontSize: 18, fontPath: 'fixture.ttf' },
        },
      ],
    })
    expect(toastStoreMock.toastSuccess).toHaveBeenCalledWith('toolbar.insert.saved')
    await unmount(component)
  })

  it('preserves long pasted text but blocks a write over the native UTF-8 byte limit', async () => {
    const { component, save } = await editor('textBox')
    openDialogMock.mockResolvedValueOnce('fixture.ttf')
    findButton('toolbar.insert.chooseFont').click()
    await flushPromises()
    const content = 'é'.repeat(4097)
    setInputValue('#edit-text', content)
    await tick()
    expect(document.querySelector<HTMLInputElement>('#edit-text')?.value).toBe(content)
    expect(document.querySelector('[role=alert]')?.textContent).toContain('8194 / 8192')
    expect(save.disabled).toBe(true)
    setInputValue('#edit-text', 'Short')
    setInputValue('#font-size', '60')
    await tick()
    expect(save.disabled).toBe(true)
    setInputValue('#font-size', '12')
    await tick()
    expect(save.disabled).toBe(false)
    expect(saveDialogMock).not.toHaveBeenCalled()
    await unmount(component)
  })

  it('replaces only the selected complete text run and handles refusal without reporting success', async () => {
    const { component, save } = await editor('replaceText')
    expect(pdfApiMocks.inspectDirectPageObjects).toHaveBeenCalledWith({
      docId: 'doc-1',
      pageIndex: 1,
    })
    expect(document.querySelector<HTMLInputElement>('#replacement')?.value).toBe('Original')
    expect(save.disabled).toBe(true)
    setInputValue('#replacement', 'Étude')
    await tick()
    expect(save.disabled).toBe(true)
    setInputValue('#replacement', 'Updated')
    await tick()
    pdfApiMocks.applyDirectObjectEdits.mockResolvedValueOnce({
      outputPath: null,
      supported: false,
      reason: 'Unsupported run',
    })
    save.click()
    await flushPromises()
    expect(pdfApiMocks.applyDirectObjectEdits).toHaveBeenCalledWith({
      docId: 'doc-1',
      outputPath,
      edits: [
        {
          pageIndex: 1,
          objectId: 'text-1',
          action: 'replace',
          searchText: 'Original',
          replacementText: 'Updated',
        },
      ],
    })
    expect(document.querySelector('[role=alert]')?.textContent).toBe('Unsupported run')
    expect(document.activeElement).toBe(document.querySelector('[role=alert]'))
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    save.click()
    await flushPromises()
    expect(toastStoreMock.toastSuccess).toHaveBeenCalledOnce()
    await unmount(component)
  })

  it.each([5, 241])(
    'disables font choice at known unsupported source size %s while preserving ASCII replacement',
    async fontSize => {
      pdfApiMocks.inspectDirectPageObjects.mockResolvedValueOnce({
        pageIndex: 1,
        pageWidth: 612,
        pageHeight: 792,
        warnings: [],
        objects: [{ ...item, kind: 'text', objectId: 'text-1', label: 'Original', fontSize }],
      })
      const { component, save } = await editor('replaceText')
      expect(findButton('toolbar.insert.chooseFont').disabled).toBe(true)
      setInputValue('#replacement', 'Étude')
      await tick()
      expect(save.disabled).toBe(true)
      setInputValue('#replacement', 'Updated')
      await tick()
      expect(save.disabled).toBe(false)
      save.click()
      await flushPromises()
      expect(pdfApiMocks.applyDirectObjectEdits).toHaveBeenCalledWith({
        docId: 'doc-1',
        outputPath,
        edits: [
          {
            pageIndex: 1,
            objectId: 'text-1',
            action: 'replace',
            searchText: 'Original',
            replacementText: 'Updated',
          },
        ],
      })
      await unmount(component)
    }
  )

  it.each([6, 240, null])(
    'allows font selection for supported or unknown source size %s',
    async fontSize => {
      pdfApiMocks.inspectDirectPageObjects.mockResolvedValueOnce({
        pageIndex: 1,
        pageWidth: 612,
        pageHeight: 792,
        warnings: [],
        objects: [{ ...item, kind: 'text', objectId: 'text-1', label: 'Original', fontSize }],
      })
      const { component } = await editor('replaceText')
      expect(findButton('toolbar.insert.chooseFont').disabled).toBe(false)
      await unmount(component)
    }
  )

  it('requires an embeddable TrueType selection for Unicode and keeps only its basename visible', async () => {
    const { component, save } = await editor('replaceText')
    setInputValue('#replacement', 'Étude')
    await tick()
    expect(save.disabled).toBe(true)
    expect(document.querySelector('#replacement')?.getAttribute('aria-describedby')).toBe(
      'replacement-font-help'
    )
    openDialogMock
      .mockResolvedValueOnce(null)
      .mockResolvedValueOnce('fonts/other.otf')
      .mockResolvedValueOnce('fonts/alpha.ttf')
      .mockResolvedValueOnce(null)
    findButton('toolbar.insert.chooseFont').click()
    await flushPromises()
    expect(save.disabled).toBe(true)
    findButton('toolbar.insert.chooseFont').click()
    await flushPromises()
    expect(save.disabled).toBe(true)
    findButton('toolbar.insert.chooseFont').click()
    await flushPromises()
    expect(save.disabled).toBe(false)
    expect(document.querySelector('.font-row bdi')?.textContent).toBe('alpha.ttf')
    expect(document.querySelector('dialog')?.textContent).not.toContain('fonts/')
    findButton('toolbar.insert.chooseFont').click()
    await flushPromises()
    expect(document.querySelector('.font-row bdi')?.textContent).toBe('alpha.ttf')
    saveDialogMock.mockResolvedValueOnce('fonts/alpha.ttf')
    save.click()
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toBe('security.chooseCopy')
    expect(document.activeElement).toBe(document.querySelector('[role=alert]'))
    expect(pdfApiMocks.applyDirectObjectEdits).not.toHaveBeenCalled()
    save.click()
    await flushPromises()
    expect(pdfApiMocks.applyDirectObjectEdits).toHaveBeenCalledWith({
      docId: 'doc-1',
      outputPath,
      edits: [
        {
          pageIndex: 1,
          objectId: 'text-1',
          action: 'replace',
          searchText: 'Original',
          replacementText: 'Étude',
          fontPath: 'fonts/alpha.ttf',
        },
      ],
    })
    await unmount(component)
  })

  it('focuses a failed font-picker alert without stealing focus during later typing', async () => {
    const { component } = await editor('replaceText')
    openDialogMock.mockRejectedValueOnce(new Error('private detail'))
    findButton('toolbar.insert.chooseFont').click()
    await flushPromises()
    const alert = document.querySelector<HTMLElement>('dialog [role=alert]')!
    expect(alert.textContent).toBe('toolbar.insert.replacementFontHelp')
    expect(document.activeElement).toBe(alert)
    expect(document.body.textContent).not.toContain('private detail')
    const input = document.querySelector<HTMLInputElement>('#replacement')!
    input.focus()
    setInputValue('#replacement', 'Updated')
    await tick()
    expect(document.querySelector('dialog [role=alert]')).toBeNull()
    expect(document.activeElement).toBe(input)
    await unmount(component)
  })

  it('rejects line breaks, directional controls and lone surrogates without altering pasted text', async () => {
    const { component, save } = await editor('replaceText')
    openDialogMock.mockResolvedValueOnce('fonts/alpha.ttf')
    findButton('toolbar.insert.chooseFont').click()
    await flushPromises()
    setInputValue('#replacement', 'Résumé')
    await tick()
    expect(save.disabled).toBe(false)
    const input = document.querySelector<HTMLInputElement>('#replacement')!
    const paste = new Event('paste', { bubbles: true, cancelable: true })
    Object.defineProperty(paste, 'clipboardData', { value: { getData: () => 'first\nsecond' } })
    input.dispatchEvent(paste)
    await tick()
    expect(paste.defaultPrevented).toBe(true)
    expect(input.value).toBe('Résumé')
    expect(document.querySelector('[role=alert]')?.textContent).toBe(
      'toolbar.insert.replacementFontHelp'
    )
    for (const invalid of [
      'a\u061cb',
      'a\u200eb',
      'a\u202eb',
      'a\u2066b',
      'a\ud800b',
      'Café 😀',
      'aΩ',
      '東京',
      ' \u0301',
    ]) {
      setInputValue('#replacement', invalid)
      await tick()
      expect(save.disabled).toBe(true)
    }
    setInputValue('#replacement', 'Café ' + String.fromCodePoint(0x10780))
    await tick()
    expect(save.disabled).toBe(false)
    await unmount(component)
  })

  it('protects the original queued font even when an unsent change chooses another', async () => {
    const { component, save } = await editor('replaceText')
    setInputValue('#replacement', 'Café')
    openDialogMock.mockResolvedValueOnce('fonts/alpha.ttf').mockResolvedValueOnce('fonts/beta.ttf')
    findButton('toolbar.insert.chooseFont').click()
    await flushPromises()
    findButton('toolbar.insert.addChange').click()
    await tick()
    findButton('toolbar.insert.chooseFont').click()
    await flushPromises()
    saveDialogMock.mockResolvedValueOnce('fonts/alpha.ttf')
    save.click()
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toBe('security.chooseCopy')
    expect(pdfApiMocks.applyDirectObjectEdits).not.toHaveBeenCalled()
    expect(document.querySelector('.font-row bdi')?.textContent).toBe('beta.ttf')
    await unmount(component)
  })

  it('ignores a replacement font chosen after switching away and back', async () => {
    let notify!: (id: string | null) => void
    documentStoreMock.subscribeActiveDocument.mockImplementationOnce(listener => {
      notify = listener
      listener('doc-1')
      return () => {}
    })
    const { component } = await editor('replaceText')
    openDialogMock.mockImplementationOnce(async () => {
      notify('doc-2')
      notify('doc-1')
      return 'fonts/alpha.ttf'
    })
    findButton('toolbar.insert.chooseFont').click()
    await flushPromises()
    expect(document.querySelector('dialog')).toBeNull()
    expect(document.body.textContent).not.toContain('alpha.ttf')
    expect(pdfApiMocks.applyDirectObjectEdits).not.toHaveBeenCalled()
    await unmount(component)
  })

  it('keeps queued replacement fonts per object through editing, undo, redo and protected save', async () => {
    pdfApiMocks.inspectDirectPageObjects.mockResolvedValueOnce({
      pageIndex: 1,
      pageWidth: 612,
      pageHeight: 792,
      warnings: [],
      objects: [
        { ...item, kind: 'text', objectId: 'text-1', label: 'Original', fontName: 'Helvetica' },
        { ...item, kind: 'text', objectId: 'text-2', label: 'Second', fontName: 'Helvetica' },
      ],
    })
    const { component, save } = await editor('replaceText')
    setInputValue('#replacement', 'Café')
    openDialogMock
      .mockResolvedValueOnce('fonts/alpha.ttf')
      .mockResolvedValueOnce('fonts/beta.ttf')
      .mockResolvedValueOnce('fonts/gamma.ttf')
    findButton('toolbar.insert.chooseFont').click()
    await flushPromises()
    findButton('toolbar.insert.addChange').click()
    await tick()
    setSelectValue('#edit-object', '1')
    await tick()
    expect(document.querySelector('.font-row bdi')).toBeNull()
    setInputValue('#replacement', 'Καλημέρα')
    findButton('toolbar.insert.chooseFont').click()
    await flushPromises()
    findButton('toolbar.insert.addChange').click()
    await tick()
    expect(document.querySelectorAll('.change-list li')).toHaveLength(2)
    expect(document.querySelector('dialog')?.textContent).not.toContain('fonts/')
    findButton('toolbar.insert.undoChange').click()
    await tick()
    expect(document.querySelector('.font-row bdi')).toBeNull()
    findButton('toolbar.insert.redoChange').click()
    await tick()
    expect(document.querySelector('.font-row bdi')?.textContent).toBe('beta.ttf')
    findButton('toolbar.insert.chooseFont').click()
    await flushPromises()
    findButton('toolbar.insert.updateChange').click()
    await tick()
    expect(document.querySelector('.font-row bdi')?.textContent).toBe('gamma.ttf')
    findButton('toolbar.insert.undoChange').click()
    await tick()
    expect(document.querySelector('.font-row bdi')?.textContent).toBe('beta.ttf')
    findButton('toolbar.insert.redoChange').click()
    await tick()
    expect(document.querySelector('.font-row bdi')?.textContent).toBe('gamma.ttf')
    setSelectValue('#edit-object', '0')
    await tick()
    expect(document.querySelector('.font-row bdi')?.textContent).toBe('alpha.ttf')
    saveDialogMock.mockResolvedValueOnce('fonts/alpha.ttf').mockResolvedValueOnce('fonts/gamma.ttf')
    save.click()
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toBe('security.chooseCopy')
    save.click()
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toBe('security.chooseCopy')
    expect(pdfApiMocks.applyDirectObjectEdits).not.toHaveBeenCalled()
    save.click()
    await flushPromises()
    expect(pdfApiMocks.applyDirectObjectEdits).toHaveBeenCalledWith({
      docId: 'doc-1',
      outputPath,
      edits: [
        {
          pageIndex: 1,
          objectId: 'text-1',
          action: 'replace',
          searchText: 'Original',
          replacementText: 'Café',
          fontPath: 'fonts/alpha.ttf',
        },
        {
          pageIndex: 1,
          objectId: 'text-2',
          action: 'replace',
          searchText: 'Second',
          replacementText: 'Καλημέρα',
          fontPath: 'fonts/gamma.ttf',
        },
      ],
    })
    await unmount(component)
  })

  it('allows an explicit font for ASCII and removes it with its queued change', async () => {
    const { component, save } = await editor('replaceText')
    setInputValue('#replacement', 'Updated')
    openDialogMock.mockResolvedValueOnce('fonts/alpha.ttf')
    findButton('toolbar.insert.chooseFont').click()
    await flushPromises()
    findButton('toolbar.insert.addChange').click()
    await tick()
    expect(document.querySelector('.change-list')?.textContent).toContain('alpha.ttf')
    findButton('toolbar.insert.removeQueued').click()
    await tick()
    expect(document.querySelector('.font-row bdi')).toBeNull()
    expect(document.querySelector('.change-list')?.textContent).not.toContain('alpha.ttf')
    expect(save.disabled).toBe(true)
    setInputValue('#replacement', 'Updated')
    openDialogMock.mockResolvedValueOnce('fonts/alpha.ttf')
    findButton('toolbar.insert.chooseFont').click()
    await flushPromises()
    save.click()
    await flushPromises()
    expect(pdfApiMocks.applyDirectObjectEdits).toHaveBeenCalledWith({
      docId: 'doc-1',
      outputPath,
      edits: [
        {
          pageIndex: 1,
          objectId: 'text-1',
          action: 'replace',
          searchText: 'Original',
          replacementText: 'Updated',
          fontPath: 'fonts/alpha.ttf',
        },
      ],
    })
    await unmount(component)
  })

  it('keeps replacement fonts attached to their own pages', async () => {
    const { component } = await editor('replaceText')
    setInputValue('#replacement', 'Café')
    openDialogMock.mockResolvedValueOnce('fonts/alpha.ttf').mockResolvedValueOnce('fonts/beta.ttf')
    findButton('toolbar.insert.chooseFont').click()
    await flushPromises()
    findButton('toolbar.insert.addChange').click()
    await tick()
    pdfApiMocks.inspectDirectPageObjects.mockImplementation(async ({ pageIndex }) => ({
      pageIndex,
      pageWidth: 612,
      pageHeight: 792,
      warnings: [],
      objects: [
        {
          ...item,
          pageIndex,
          kind: 'text',
          objectId: pageIndex === 1 ? 'text-1' : 'text-2',
          label: pageIndex === 1 ? 'Original' : 'Second',
          fontName: 'Helvetica',
        },
      ],
    }))
    setInputValue('#edit-page', '3')
    document.querySelector('#edit-page')!.dispatchEvent(new Event('change', { bubbles: true }))
    await flushPromises()
    expect(document.querySelector('.font-row bdi')).toBeNull()
    setInputValue('#replacement', 'Καλημέρα')
    findButton('toolbar.insert.chooseFont').click()
    await flushPromises()
    findButton('toolbar.insert.addChange').click()
    await tick()
    setInputValue('#edit-page', '2')
    document.querySelector('#edit-page')!.dispatchEvent(new Event('change', { bubbles: true }))
    await flushPromises()
    expect(document.querySelector('.font-row bdi')?.textContent).toBe('alpha.ttf')
    expect(document.querySelector('dialog')?.textContent).not.toContain('fonts/')
    await unmount(component)
  })

  it.each(['Résumé', '   ', 'A'.repeat(8193)])(
    'offers no replacement for an unsupported source run',
    async label => {
      pdfApiMocks.inspectDirectPageObjects.mockResolvedValueOnce({
        pageIndex: 1,
        pageWidth: 612,
        pageHeight: 792,
        warnings: [],
        objects: [{ ...item, kind: 'text', objectId: 'text-1', label, fontName: 'Helvetica' }],
      })
      const { component, save } = await editor('replaceText')
      expect(document.querySelector('#replacement')).toBeNull()
      expect(document.querySelector('.bounds input')).toBeNull()
      expect(document.querySelector('dialog [role=status]')?.textContent).toBe(
        'toolbar.insert.readOnly'
      )
      expect(save.disabled).toBe(true)
      await unmount(component)
    }
  )

  it('shows read-only objects and submits new coordinates and size for the selected item only', async () => {
    const { component, save } = await editor('inspectObjects')
    expect(save.disabled).toBe(true)
    setSelectValue('#edit-object', '0')
    await tick()
    expect(document.querySelector('#edit-action')).toBeNull()
    expect(document.querySelector('[role=status]')?.textContent).toBe('toolbar.insert.readOnly')
    expect(save.disabled).toBe(true)
    setSelectValue('#edit-object', '2')
    await tick()
    setInputValue('.bounds input', '41')
    setInputValue('.bounds label:nth-child(3) input', '208')
    await tick()
    save.click()
    await flushPromises()
    expect(pdfApiMocks.applyDirectObjectEdits).toHaveBeenCalledWith({
      docId: 'doc-1',
      outputPath,
      edits: [
        {
          pageIndex: 1,
          objectId: 'image-1',
          action: 'transform',
          bounds: { ...bounds, x: 41, width: 208 },
        },
      ],
    })
    await unmount(component)
  })

  it.each([
    { rotation: 90, width: 240, height: 360, x: 12, y: 18 },
    { rotation: 180, width: 360, height: 240, x: 33, y: 41 },
    { rotation: 270, width: 240, height: 360, x: 57, y: 65 },
  ])(
    'uses the inspected display coordinates unchanged at $rotation degrees',
    async ({ width, height, x, y }) => {
      const initial = { x, y, width: 40, height: 30 }
      pdfApiMocks.inspectDirectPageObjects.mockResolvedValueOnce({
        pageIndex: 1,
        pageWidth: width,
        pageHeight: height,
        warnings: [],
        objects: [
          { ...item, pageIndex: 1, bounds: initial, kind: 'shape', objectId: 'rotated-shape' },
        ],
      })
      const { component, save } = await editor('inspectObjects')
      const inputs = [...document.querySelectorAll<HTMLInputElement>('.bounds input')]
      expect(inputs.map(input => Number(input.value))).toEqual([x, y, 40, 30])
      setInputValue('.bounds label:nth-child(1) input', String(width - 40))
      setInputValue('.bounds label:nth-child(2) input', String(height - 30))
      await tick()
      expect(save.disabled).toBe(false)
      setInputValue('.bounds label:nth-child(1) input', String(width - 39))
      await tick()
      expect(save.disabled).toBe(true)
      setInputValue('.bounds label:nth-child(1) input', String(width - 40))
      setInputValue('.bounds label:nth-child(2) input', String(height - 29))
      await tick()
      expect(save.disabled).toBe(true)
      setInputValue('.bounds label:nth-child(2) input', String(height - 30))
      setInputValue('.bounds label:nth-child(3) input', '41')
      await tick()
      expect(save.disabled).toBe(true)
      setInputValue('.bounds label:nth-child(3) input', '40')
      setInputValue('.bounds label:nth-child(4) input', '31')
      await tick()
      expect(save.disabled).toBe(true)
      setInputValue('.bounds label:nth-child(4) input', '30')
      setInputValue('.bounds label:nth-child(1) input', '-1')
      await tick()
      expect(save.disabled).toBe(true)
      setInputValue('.bounds label:nth-child(1) input', String(width - 40))
      setInputValue('.bounds label:nth-child(2) input', '-1')
      await tick()
      expect(save.disabled).toBe(true)
      setInputValue('.bounds label:nth-child(2) input', String(height - 30))
      setInputValue('.bounds label:nth-child(3) input', '0')
      await tick()
      expect(save.disabled).toBe(true)
      setInputValue('.bounds label:nth-child(3) input', '40')
      setInputValue('.bounds label:nth-child(4) input', '0')
      await tick()
      expect(save.disabled).toBe(true)
      setInputValue('.bounds label:nth-child(4) input', '30')
      await tick()
      expect(save.disabled).toBe(false)
      save.click()
      await flushPromises()
      expect(pdfApiMocks.applyDirectObjectEdits).toHaveBeenCalledWith({
        docId: 'doc-1',
        outputPath,
        edits: [
          {
            pageIndex: 1,
            objectId: 'rotated-shape',
            action: 'transform',
            bounds: { x: width - 40, y: height - 30, width: 40, height: 30 },
          },
        ],
      })
      await unmount(component)
    }
  )

  it('queues a rotated move and another rotated page replacement through undo and redo', async () => {
    const initial = { x: 11, y: 17, width: 50, height: 25 }
    pdfApiMocks.inspectDirectPageObjects.mockResolvedValueOnce({
      pageIndex: 1,
      pageWidth: 240,
      pageHeight: 360,
      warnings: [],
      objects: [
        { ...item, pageIndex: 1, bounds: initial, kind: 'shape', objectId: 'rotated-shape' },
      ],
    })
    const { component, save } = await editor('inspectObjects')
    setInputValue('.bounds label:nth-child(1) input', '37')
    setInputValue('.bounds label:nth-child(2) input', '62')
    await tick()
    findButton('toolbar.insert.addChange').click()
    await tick()
    pdfApiMocks.inspectDirectPageObjects.mockResolvedValueOnce({
      pageIndex: 2,
      pageWidth: 360,
      pageHeight: 240,
      warnings: [],
      objects: [
        {
          ...item,
          pageIndex: 2,
          bounds: { x: 45, y: 55, width: 90, height: 20 },
          kind: 'text',
          objectId: 'rotated-text',
          label: 'Original',
          fontSize: 12,
        },
      ],
    })
    setInputValue('#edit-page', '3')
    document.querySelector('#edit-page')!.dispatchEvent(new Event('change', { bubbles: true }))
    await flushPromises()
    setSelectValue('#edit-action', 'replace')
    await tick()
    setInputValue('#replacement', 'Updated')
    await tick()
    findButton('toolbar.insert.addChange').click()
    await tick()
    expect(document.querySelectorAll('.change-list li')).toHaveLength(2)
    findButton('toolbar.insert.undoChange').click()
    await tick()
    expect(document.querySelectorAll('.change-list li')).toHaveLength(1)
    findButton('toolbar.insert.redoChange').click()
    await tick()
    expect(document.querySelectorAll('.change-list li')).toHaveLength(2)
    save.click()
    await flushPromises()
    expect(pdfApiMocks.applyDirectObjectEdits).toHaveBeenCalledWith({
      docId: 'doc-1',
      outputPath,
      edits: [
        {
          pageIndex: 1,
          objectId: 'rotated-shape',
          action: 'transform',
          bounds: { ...initial, x: 37, y: 62 },
        },
        {
          pageIndex: 2,
          objectId: 'rotated-text',
          action: 'replace',
          searchText: 'Original',
          replacementText: 'Updated',
        },
      ],
    })
    await unmount(component)
  })

  it('keeps unsupported objects read-only even when a rotated page has dimensions', async () => {
    pdfApiMocks.inspectDirectPageObjects.mockResolvedValueOnce({
      pageIndex: 1,
      pageWidth: 240,
      pageHeight: 360,
      warnings: [],
      objects: [
        {
          ...item,
          pageIndex: 1,
          kind: 'shape',
          objectId: null,
          bounds: { x: 20, y: 30, width: 40, height: 50 },
        },
      ],
    })
    const { component, save } = await editor('inspectObjects')
    expect(document.querySelector('#edit-action')).toBeNull()
    expect(document.querySelector('dialog [role=status]')?.textContent).toBe(
      'toolbar.insert.readOnly'
    )
    expect(save.disabled).toBe(true)
    expect(pdfApiMocks.applyDirectObjectEdits).not.toHaveBeenCalled()
    await unmount(component)
  })

  it.each([0, -1, Number.NaN])('rejects invalid inspected display dimensions: %s', async width => {
    pdfApiMocks.inspectDirectPageObjects.mockResolvedValueOnce({
      pageIndex: 1,
      pageWidth: width,
      pageHeight: 360,
      warnings: [],
      objects: [
        {
          ...item,
          pageIndex: 1,
          kind: 'shape',
          objectId: 'rotated-shape',
          bounds: { x: 20, y: 30, width: 40, height: 50 },
        },
      ],
    })
    const { component, save } = await editor('inspectObjects')
    expect(document.querySelector('dialog [role=alert]')?.textContent).toBe(
      'toolbar.insert.loadFailed'
    )
    expect(document.querySelector('#edit-action')).toBeNull()
    expect(save.disabled).toBe(true)
    expect(pdfApiMocks.applyDirectObjectEdits).not.toHaveBeenCalled()
    await unmount(component)
  })

  it('keeps queued work blocked on an unsupported page until a valid page is loaded', async () => {
    const initial = { x: 12, y: 18, width: 40, height: 30 }
    const validPage = {
      pageIndex: 1,
      pageWidth: 240,
      pageHeight: 360,
      warnings: [],
      objects: [
        { ...item, pageIndex: 1, bounds: initial, kind: 'shape', objectId: 'rotated-shape' },
      ],
    }
    pdfApiMocks.inspectDirectPageObjects.mockResolvedValueOnce(validPage)
    const { component, save } = await editor('inspectObjects')
    setInputValue('.bounds label:nth-child(1) input', '42')
    await tick()
    findButton('toolbar.insert.addChange').click()
    await tick()
    pdfApiMocks.inspectDirectPageObjects.mockRejectedValueOnce(new Error('unsupported geometry'))
    setInputValue('#edit-page', '3')
    document.querySelector('#edit-page')!.dispatchEvent(new Event('change', { bubbles: true }))
    await flushPromises()
    expect(document.querySelector('dialog [role=alert]')?.textContent).toBe(
      'toolbar.insert.loadFailed'
    )
    expect(document.querySelectorAll('.change-list li')).toHaveLength(1)
    expect(save.disabled).toBe(true)
    expect(pdfApiMocks.applyDirectObjectEdits).not.toHaveBeenCalled()
    pdfApiMocks.inspectDirectPageObjects.mockResolvedValueOnce(validPage)
    setInputValue('#edit-page', '2')
    document.querySelector('#edit-page')!.dispatchEvent(new Event('change', { bubbles: true }))
    await flushPromises()
    expect(save.disabled).toBe(false)
    save.click()
    await flushPromises()
    expect(pdfApiMocks.applyDirectObjectEdits).toHaveBeenCalledWith({
      docId: 'doc-1',
      outputPath,
      edits: [
        {
          pageIndex: 1,
          objectId: 'rotated-shape',
          action: 'transform',
          bounds: { ...initial, x: 42 },
        },
      ],
    })
    await unmount(component)
  })

  it('requires a new destination for deletion and leaves the original open', async () => {
    const { component, save } = await editor('inspectObjects')
    setSelectValue('#edit-action', 'delete')
    await tick()
    expect(document.querySelector('dialog')?.textContent).toContain('toolbar.insert.deleteHelp')
    saveDialogMock.mockResolvedValueOnce(null).mockResolvedValueOnce('source.pdf')
    save.click()
    await flushPromises()
    save.click()
    await flushPromises()
    expect(pdfApiMocks.applyDirectObjectEdits).not.toHaveBeenCalled()
    expect(document.querySelector('[role=alert]')?.textContent).toBe('security.chooseCopy')
    save.click()
    await flushPromises()
    expect(pdfApiMocks.applyDirectObjectEdits).toHaveBeenCalledWith({
      docId: 'doc-1',
      outputPath,
      edits: [{ pageIndex: 1, objectId: 'shape-1', action: 'delete' }],
    })
    expect(documentStoreMock.activeDocument.docId).toBe('doc-1')
    await unmount(component)
  })

  it('collects changes across pages, keeps them on refusal, and includes a valid unadded edit', async () => {
    const { component, save } = await editor('inspectObjects')
    pdfApiMocks.inspectDirectPageObjects.mockImplementation(async ({ pageIndex }) => ({
      pageIndex,
      pageWidth: 612,
      pageHeight: 792,
      warnings: [],
      objects: [{ ...item, pageIndex, kind: 'shape', objectId: `shape-${pageIndex}` }],
    }))
    setSelectValue('#edit-action', 'delete')
    await tick()
    findButton('toolbar.insert.addChange').click()
    await tick()
    expect(document.querySelectorAll('.change-list li')).toHaveLength(1)
    expect(document.querySelector('.change-list')?.textContent).not.toContain('shape-1')
    setInputValue('#edit-page', '3')
    document.querySelector('#edit-page')!.dispatchEvent(new Event('change', { bubbles: true }))
    await flushPromises()
    expect(pdfApiMocks.inspectDirectPageObjects).toHaveBeenLastCalledWith({
      docId: 'doc-1',
      pageIndex: 2,
    })
    setInputValue('.bounds input', '42')
    await tick()
    pdfApiMocks.applyDirectObjectEdits.mockResolvedValueOnce({
      supported: false,
      outputPath: null,
      reason: 'Refused',
    })
    save.click()
    await flushPromises()
    expect(pdfApiMocks.applyDirectObjectEdits).toHaveBeenLastCalledWith({
      docId: 'doc-1',
      outputPath,
      edits: [
        { pageIndex: 1, objectId: 'shape-1', action: 'delete' },
        { pageIndex: 2, objectId: 'shape-2', action: 'transform', bounds: { ...bounds, x: 42 } },
      ],
    })
    expect(document.querySelectorAll('.change-list li')).toHaveLength(1)
    expect(document.querySelector('[role=alert]')?.textContent).toBe('Refused')
    expect(document.querySelector<HTMLInputElement>('.bounds input')?.value).toBe('42')
    await unmount(component)
  })

  it('updates one queued object, blocks an invalid draft, and retains edits after canceling the picker', async () => {
    const { component, save } = await editor('inspectObjects')
    setInputValue('.bounds input', '40')
    await tick()
    findButton('toolbar.insert.addChange').click()
    await tick()
    setInputValue('.bounds input', '44')
    await tick()
    findButton('toolbar.insert.updateChange').click()
    await tick()
    expect(document.querySelectorAll('.change-list li')).toHaveLength(1)
    saveDialogMock.mockResolvedValueOnce(null)
    save.click()
    await flushPromises()
    expect(document.querySelectorAll('.change-list li')).toHaveLength(1)
    setInputValue('.bounds input', '9999')
    await tick()
    expect(save.disabled).toBe(true)
    setSelectValue('#edit-object', '2')
    await tick()
    expect(document.querySelector('[role=alertdialog]')?.textContent).toContain(
      'toolbar.insert.discardDraftConfirm'
    )
    findButton('toolbar.insert.keepEditing').click()
    await tick()
    expect(document.querySelector<HTMLInputElement>('.bounds input')?.value).toBe('9999')
    setInputValue('.bounds input', '44')
    await tick()
    save.click()
    await flushPromises()
    expect(pdfApiMocks.applyDirectObjectEdits).toHaveBeenLastCalledWith({
      docId: 'doc-1',
      outputPath,
      edits: [
        { pageIndex: 1, objectId: 'shape-1', action: 'transform', bounds: { ...bounds, x: 44 } },
      ],
    })
    await unmount(component)
  })

  it('undoes and redoes changes, and confirms before discarding a dirty session', async () => {
    const { component } = await editor('inspectObjects')
    setSelectValue('#edit-action', 'delete')
    await tick()
    findButton('toolbar.insert.addChange').click()
    await tick()
    expect(document.querySelectorAll('.change-list li')).toHaveLength(1)
    findButton('toolbar.insert.undoChange').click()
    await tick()
    expect(document.querySelectorAll('.change-list li')).toHaveLength(0)
    findButton('toolbar.insert.redoChange').click()
    await tick()
    expect(document.querySelectorAll('.change-list li')).toHaveLength(1)
    findButton('dialog.cancel').click()
    await tick()
    expect(document.querySelector('[role=alertdialog]')).not.toBeNull()
    findButton('toolbar.insert.keepEditing').click()
    await tick()
    expect(document.querySelector('[role=alertdialog]')).toBeNull()
    expect(document.querySelectorAll('.change-list li')).toHaveLength(1)
    findButton('dialog.cancel').click()
    await tick()
    findButton('toolbar.insert.discardChanges').click()
    await tick()
    expect(document.querySelector('dialog')).toBeNull()
    await unmount(component)
  })

  it('keeps an unadded draft and hides native errors after rejection', async () => {
    const { component, save } = await editor('replaceText')
    setInputValue('#replacement', 'Updated')
    await tick()
    pdfApiMocks.applyDirectObjectEdits.mockRejectedValueOnce({
      code: 'InvalidInput',
      message: 'Choose one exact, unique text run in a supported standard font.',
    })
    save.click()
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toBe('toolbar.insert.failed')
    expect(document.querySelector<HTMLInputElement>('#replacement')?.value).toBe('Updated')
    expect(save.disabled).toBe(false)
    pdfApiMocks.applyDirectObjectEdits.mockRejectedValueOnce({
      code: 'FileSystem',
      message: 'private path',
    })
    save.click()
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toBe('toolbar.insert.failed')
    await unmount(component)
  })

  it('keeps the queue and refuses to select an unrelated object when a queued target is missing', async () => {
    const { component, save } = await editor('inspectObjects')
    setSelectValue('#edit-action', 'delete')
    await tick()
    findButton('toolbar.insert.addChange').click()
    await tick()
    pdfApiMocks.inspectDirectPageObjects.mockResolvedValueOnce({
      pageIndex: 1,
      pageWidth: 612,
      pageHeight: 792,
      warnings: [],
      objects: [{ ...item, kind: 'shape', objectId: 'other-object' }],
    })
    findButton('toolbar.insert.editQueued').click()
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toBe('toolbar.insert.loadFailed')
    expect(document.querySelectorAll('.change-list li')).toHaveLength(1)
    expect(document.querySelector('#edit-action')).toBeNull()
    expect(save.disabled).toBe(true)
    await unmount(component)
  })

  it('can select another page after an inspection failure', async () => {
    pdfApiMocks.inspectDirectPageObjects.mockRejectedValueOnce(new Error('unsupported'))
    const { component } = await editor('inspectObjects')
    expect(document.querySelector('[role=alert]')?.textContent).toBe('toolbar.insert.loadFailed')
    pdfApiMocks.inspectDirectPageObjects.mockResolvedValueOnce({
      pageIndex: 2,
      pageWidth: 612,
      pageHeight: 792,
      warnings: [],
      objects: [{ ...item, pageIndex: 2, kind: 'shape', objectId: 'shape-2' }],
    })
    setInputValue('#edit-page', '3')
    document.querySelector('#edit-page')!.dispatchEvent(new Event('change', { bubbles: true }))
    await flushPromises()
    expect(pdfApiMocks.inspectDirectPageObjects).toHaveBeenLastCalledWith({
      docId: 'doc-1',
      pageIndex: 2,
    })
    expect(document.querySelector('#edit-action')).not.toBeNull()
    await unmount(component)
  })

  it('honors native editor-close requests with a discard prompt', async () => {
    const { component } = await editor('inspectObjects')
    setSelectValue('#edit-action', 'delete')
    await tick()
    findButton('toolbar.insert.addChange').click()
    await tick()
    window.dispatchEvent(new Event('900pdf:close-page-editor'))
    await tick()
    expect(document.querySelector('[role=alertdialog]')).not.toBeNull()
    window.dispatchEvent(new Event('900pdf:close-page-editor'))
    await tick()
    expect(document.querySelector('[role=alertdialog]')).not.toBeNull()
    findButton('toolbar.insert.keepEditing').click()
    await tick()
    expect(document.querySelector('dialog')).not.toBeNull()
    await unmount(component)
  })

  it('abandons edits if the user switches away and back while choosing a path', async () => {
    const dispose = vi.fn()
    let notify!: (id: string | null) => void
    documentStoreMock.subscribeActiveDocument.mockImplementationOnce(listener => {
      notify = listener
      listener('doc-1')
      return dispose
    })
    const { component, save } = await editor('inspectObjects')
    saveDialogMock.mockImplementationOnce(async () => {
      notify('doc-2')
      notify('doc-1')
      return outputPath
    })
    setSelectValue('#edit-action', 'delete')
    await tick()
    save.click()
    await flushPromises()
    expect(dispose).toHaveBeenCalledOnce()
    expect(pdfApiMocks.applyDirectObjectEdits).not.toHaveBeenCalled()
    expect(toastStoreMock.toastError).toHaveBeenCalledWith('toolbar.insert.changed')
    expect(document.querySelector('dialog')).toBeNull()
    await unmount(component)
  })
})

describe('Toolbar digital signature inspection', () => {
  beforeEach(() => {
    Object.assign(documentStoreMock.activeDocument, { filePath: 'source.pdf' })
    pdfApiMocks.inspectPdfSignatures
      .mockReset()
      .mockResolvedValue({ status: 'unsigned', signatures: [] })
  })
  async function editor() {
    const component = mountToolbar()
    findButton('toolbar.signatureCheck.title').click()
    await flushPromises()
    expect(pdfApiMocks.inspectPdfSignatures).toHaveBeenCalledWith({ docId: 'doc-1' })
    return component
  }
  it.each(['unsigned', 'unsupported', 'unavailable', 'failed'])(
    'reports %s without claiming validity',
    async status => {
      pdfApiMocks.inspectPdfSignatures.mockResolvedValueOnce({ status, signatures: [] })
      const component = await editor()
      expect(document.querySelector('dialog')?.textContent).toContain(
        `toolbar.signatureCheck.${status}`
      )
      expect(document.querySelector('dialog')?.textContent).not.toContain(
        'toolbar.signatureCheck.valid'
      )
      await unmount(component)
    }
  )
  it('separates signed revision integrity, later changes, certificate dates and trust', async () => {
    pdfApiMocks.inspectPdfSignatures.mockResolvedValueOnce({
      status: 'checked',
      signatures: [
        {
          integrity: 'valid',
          coverage: 'earlierRevision',
          certificate: 'expired',
          trust: 'untrusted',
        },
        {
          integrity: 'invalid',
          coverage: 'entireFile',
          certificate: 'notYetValid',
          trust: 'notChecked',
        },
        {
          integrity: 'unsupported',
          coverage: 'unknown',
          certificate: 'unknown',
          trust: 'notChecked',
        },
        { integrity: 'valid', coverage: 'entireFile', certificate: 'current', trust: 'pinned' },
      ],
    })
    const component = await editor()
    const entries = document.querySelectorAll('dialog .result')
    expect(entries).toHaveLength(4)
    expect(entries[0].textContent).toContain('toolbar.signatureCheck.valid')
    expect(entries[0].querySelector('[role=alert]')?.textContent).toBe(
      'toolbar.signatureCheck.laterChanges'
    )
    expect(entries[0].textContent).toContain('toolbar.signatureCheck.expired')
    expect(entries[0].textContent).toContain('toolbar.signatureCheck.untrusted')
    for (const label of ['invalid', 'entireFile', 'notYetValid', 'notChecked'])
      expect(entries[1].textContent).toContain('toolbar.signatureCheck.' + label)
    for (const label of ['integrityUnsupported', 'unknown', 'notChecked'])
      expect(entries[2].textContent).toContain('toolbar.signatureCheck.' + label)
    expect(entries[3].textContent).toContain('toolbar.signatureCheck.pinned')
    await unmount(component)
  })
  it('keeps rejected check details out of the dialog', async () => {
    pdfApiMocks.inspectPdfSignatures.mockRejectedValueOnce(new Error('synthetic verifier detail'))
    const component = await editor()
    expect(document.querySelector('[role=alert]')?.textContent).toBe(
      'toolbar.signatureCheck.failed'
    )
    expect(document.querySelector('dialog')?.textContent).not.toContain('synthetic verifier detail')
    await unmount(component)
  })
  it('fails safely on malformed results', async () => {
    pdfApiMocks.inspectPdfSignatures.mockResolvedValueOnce({ status: 'checked', signatures: [] })
    const component = await editor()
    expect(document.querySelector('[role=alert]')?.textContent).toBe(
      'toolbar.signatureCheck.failed'
    )
    await unmount(component)
  })
  it.each([
    { integrity: 'valid', coverage: 'unknown', certificate: 'current', trust: 'pinned' },
    { integrity: 'valid', coverage: 'entireFile', certificate: 'unknown', trust: 'notChecked' },
    { integrity: 'unsupported', coverage: 'unknown', certificate: 'unknown', trust: 'pinned' },
    { integrity: 'unsupported', coverage: 'unknown', certificate: 'current', trust: 'notChecked' },
    { integrity: 'invalid', coverage: 'entireFile', certificate: 'current', trust: 'untrusted' },
  ])('fails safely for inconsistent signature status fields', async signature => {
    pdfApiMocks.inspectPdfSignatures.mockResolvedValueOnce({
      status: 'checked',
      signatures: [signature],
    })
    const component = await editor()
    expect(document.querySelector('[role=alert]')?.textContent).toBe(
      'toolbar.signatureCheck.failed'
    )
    await unmount(component)
  })
  it('drops a pending result after the active document changes', async () => {
    let notify!: (id: string | null) => void
    documentStoreMock.subscribeActiveDocument.mockImplementationOnce(listener => {
      notify = listener
      listener('doc-1')
      return () => {}
    })
    let finish!: (value: unknown) => void
    pdfApiMocks.inspectPdfSignatures.mockReturnValueOnce(new Promise(resolve => (finish = resolve)))
    const component = mountToolbar()
    findButton('toolbar.signatureCheck.title').click()
    await tick()
    notify('doc-2')
    notify('doc-1')
    finish({
      status: 'checked',
      signatures: [
        { integrity: 'valid', coverage: 'entireFile', certificate: 'current', trust: 'pinned' },
      ],
    })
    await flushPromises()
    expect(document.querySelector('dialog')).toBeNull()
    expect(toastStoreMock.toastError).toHaveBeenCalledWith('toolbar.signatureCheck.sourceChanged')
    await unmount(component)
  })
})

describe('Toolbar text and table exports', () => {
  const formats = [
    { label: 'toolbar.export.txt', mode: 'txt' },
    { label: 'toolbar.export.rtf', mode: 'rtf' },
    { label: 'toolbar.export.htmlText', mode: 'html' },
    { label: 'toolbar.export.xml', mode: 'xml' },
    { label: 'toolbar.export.csvTables', mode: 'csv' },
  ] as const
  beforeEach(() => {
    Object.assign(documentStoreMock.activeDocument, { filePath: 'source.pdf' })
    pdfApiMocks.exportText.mockReset().mockImplementation(async (_id: string, path: string) => path)
    pdfApiMocks.exportTextAsFormat
      .mockReset()
      .mockImplementation(async (_id: string, _format: string, path: string) => path)
    pdfApiMocks.exportTablesToCsv
      .mockReset()
      .mockImplementation(async (request: { outputPath: string }) => ({
        outputPath: request.outputPath,
        pageCount: 3,
        tableCount: 3,
        rowCount: 3,
        pagesWithoutTables: [],
      }))
  })
  it.each(formats)('exports $mode with fresh per-export permission', async ({ label, mode }) => {
    saveDialogMock.mockResolvedValue(`copy.${mode}`)
    const component = mountToolbar()
    findButton(label).click()
    await tick()
    let checkbox = document.querySelector<HTMLInputElement>('#text-export-hidden')!
    expect(checkbox.checked).toBe(false)
    expect(checkbox.getAttribute('aria-describedby')).toBe('text-export-hidden-help')
    expect(document.querySelector('dialog')?.textContent).toContain(
      'toolbar.export.invisibleTextWarning'
    )
    findButton('security.saveCopy').click()
    await flushPromises()
    if (mode === 'txt') expect(pdfApiMocks.exportText).toHaveBeenLastCalledWith('doc-1', 'copy.txt')
    else if (mode === 'csv')
      expect(pdfApiMocks.exportTablesToCsv).toHaveBeenLastCalledWith({
        docId: 'doc-1',
        pageIndices: null,
        outputPath: 'copy.csv',
      })
    else
      expect(pdfApiMocks.exportTextAsFormat).toHaveBeenLastCalledWith('doc-1', mode, `copy.${mode}`)
    if (mode === 'csv') {
      expect(document.querySelector('[role=status]')?.textContent).toContain(
        'toolbar.export.csvTablesFound:3'
      )
      expect(document.querySelector('[role=status]')?.textContent).toContain(
        'toolbar.export.csvAllPages'
      )
      findButton('actions.close').click()
      await tick()
    }
    findButton(label).click()
    await tick()
    checkbox = document.querySelector<HTMLInputElement>('#text-export-hidden')!
    expect(checkbox.checked).toBe(false)
    checkbox.click()
    await tick()
    findButton('security.saveCopy').click()
    await flushPromises()
    if (mode === 'txt')
      expect(pdfApiMocks.exportText).toHaveBeenLastCalledWith('doc-1', 'copy.txt', true)
    else if (mode === 'csv')
      expect(pdfApiMocks.exportTablesToCsv).toHaveBeenLastCalledWith({
        docId: 'doc-1',
        pageIndices: null,
        outputPath: 'copy.csv',
        includeHiddenText: true,
      })
    else
      expect(pdfApiMocks.exportTextAsFormat).toHaveBeenLastCalledWith(
        'doc-1',
        mode,
        `copy.${mode}`,
        true
      )
    await unmount(component)
  })
  it.each(formats)(
    'explains pending redactions on $mode even with hidden text enabled',
    async ({ label, mode }) => {
      const api =
        mode === 'txt'
          ? pdfApiMocks.exportText
          : mode === 'csv'
            ? pdfApiMocks.exportTablesToCsv
            : pdfApiMocks.exportTextAsFormat
      api.mockRejectedValueOnce(pendingRedactions)
      saveDialogMock.mockResolvedValueOnce(`copy.${mode}`)
      const component = mountToolbar()
      findButton(label).click()
      await tick()
      const checkbox = document.querySelector<HTMLInputElement>('#text-export-hidden')!
      checkbox.click()
      await tick()
      findButton('security.saveCopy').click()
      await flushPromises()
      expect(document.querySelector('[role=alert]')?.textContent).toBe(
        'toolbar.export.pendingRedactions'
      )
      expect(document.activeElement).toBe(document.querySelector('[role=alert]'))
      expect(checkbox.checked).toBe(false)
      expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
      await unmount(component)
    }
  )
  it('resets the selection after canceled picker and failed attempt', async () => {
    const component = mountToolbar()
    findButton('toolbar.export.txt').click()
    await tick()
    const checkbox = document.querySelector<HTMLInputElement>('#text-export-hidden')!
    checkbox.click()
    saveDialogMock.mockResolvedValueOnce(null)
    findButton('security.saveCopy').click()
    await flushPromises()
    expect(checkbox.checked).toBe(false)
    expect(pdfApiMocks.exportText).not.toHaveBeenCalled()
    checkbox.click()
    saveDialogMock.mockResolvedValueOnce('copy.txt')
    pdfApiMocks.exportText.mockRejectedValueOnce(new Error('synthetic private detail'))
    findButton('security.saveCopy').click()
    await flushPromises()
    expect(checkbox.checked).toBe(false)
    expect(document.querySelector('[role=alert]')?.textContent).toBe(
      'toolbar.export.textExportFailed'
    )
    checkbox.click()
    await tick()
    expect(document.querySelector('[role=alert]')).toBeNull()
    await unmount(component)
  })

  it.each([
    { tableCount: 2, pages: [2], expected: 'toolbar.export.csvTablesFound:2', none: false },
    { tableCount: 0, pages: [1, 2, 3], expected: 'toolbar.export.csvTablesFound:0', none: true },
  ])(
    'reports CSV tables and missing pages without closing',
    async ({ tableCount, pages, expected, none }) => {
      pdfApiMocks.exportTablesToCsv.mockResolvedValueOnce({
        outputPath: 'copy.csv',
        pageCount: 3,
        tableCount,
        rowCount: tableCount,
        pagesWithoutTables: pages,
      })
      saveDialogMock.mockResolvedValue('copy.csv')
      const component = mountToolbar()
      findButton('toolbar.export.csvTables').click()
      await tick()
      expect(document.querySelector('dialog')?.textContent).toContain('toolbar.export.csvSummary')
      findButton('security.saveCopy').click()
      await flushPromises()
      const report = document.querySelector<HTMLElement>('dialog [role=status]')!
      expect(document.activeElement).toBe(report)
      expect(report.getAttribute('tabindex')).toBe('-1')
      expect(report.textContent).toContain('toolbar.export.csvSaved')
      expect(report.textContent).toContain(expected)
      expect(report.textContent).toContain(`toolbar.export.csvPagesMissing:${pages.length}`)
      expect(report.querySelector('bdi')?.textContent).toBe(pages.join(', '))
      expect(report.querySelector('bdi')?.getAttribute('dir')).toBe('ltr')
      expect(report.textContent?.includes('toolbar.export.csvNoTables')).toBe(none)
      expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
      findButton('actions.close').click()
      await tick()
      expect(document.querySelector('dialog')).toBeNull()
      await unmount(component)
    }
  )

  it('bounds the displayed list of pages without detected tables', async () => {
    documentStoreMock.pageCount = 30
    const pages = Array.from({ length: 29 }, (_, index) => index + 1)
    pdfApiMocks.exportTablesToCsv.mockResolvedValueOnce({
      outputPath: 'copy.csv',
      pageCount: 30,
      tableCount: 1,
      rowCount: 2,
      pagesWithoutTables: pages,
    })
    saveDialogMock.mockResolvedValue('copy.csv')
    const component = mountToolbar()
    findButton('toolbar.export.csvTables').click()
    await tick()
    findButton('security.saveCopy').click()
    await flushPromises()
    const report = document.querySelector<HTMLElement>('dialog [role=status]')!
    expect(report.textContent).toContain('toolbar.export.csvPagesMissing:29')
    expect(report.querySelector('bdi')?.textContent).toBe(pages.slice(0, 20).join(', '))
    expect(report.textContent).toContain('toolbar.export.csvPagesMore:9')
    await unmount(component)
  })

  it.each([[2, 2], [0], [4], [3, 1]])(
    'does not present malformed CSV page reports as success',
    async (...pages) => {
      pdfApiMocks.exportTablesToCsv.mockResolvedValueOnce({
        outputPath: 'copy.csv',
        pageCount: 3,
        tableCount: 1,
        rowCount: 2,
        pagesWithoutTables: pages,
      })
      saveDialogMock.mockResolvedValue('copy.csv')
      const component = mountToolbar()
      findButton('toolbar.export.csvTables').click()
      await tick()
      findButton('security.saveCopy').click()
      await flushPromises()
      expect(document.querySelector('[role=alert]')?.textContent).toBe('toolbar.pdfa.copyUnknown')
      expect(document.querySelector('[role=status]')).toBeNull()
      await unmount(component)
    }
  )

  it.each([
    { tableCount: 1, rowCount: 0, pagesWithoutTables: [2, 3] },
    { tableCount: 1, rowCount: 3, pagesWithoutTables: [2] },
    { tableCount: 0, rowCount: 1, pagesWithoutTables: [1, 2, 3] },
    { tableCount: 1, rowCount: 1, pagesWithoutTables: [1, 2, 3] },
  ])('does not report success for inconsistent CSV counts', async counts => {
    pdfApiMocks.exportTablesToCsv.mockResolvedValueOnce({
      outputPath: 'copy.csv',
      pageCount: 3,
      ...counts,
    })
    saveDialogMock.mockResolvedValue('copy.csv')
    const component = mountToolbar()
    findButton('toolbar.export.csvTables').click()
    await tick()
    findButton('security.saveCopy').click()
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toBe('toolbar.pdfa.copyUnknown')
    expect(document.querySelector('[role=status]')).toBeNull()
    await unmount(component)
  })

  it('reports uncertain output when a CSV response fails runtime validation', async () => {
    pdfApiMocks.exportTablesToCsv.mockRejectedValueOnce({
      code: 'runtime_contract_validation_failed',
      message: 'synthetic private detail',
      details: { kind: 'response_payload_invalid', command: 'export_tables_to_csv' },
    })
    saveDialogMock.mockResolvedValue('copy.csv')
    const component = mountToolbar()
    findButton('toolbar.export.csvTables').click()
    await tick()
    findButton('security.saveCopy').click()
    await flushPromises()
    expect(document.querySelector('[role=alert]')?.textContent).toBe('toolbar.pdfa.copyUnknown')
    expect(document.activeElement).toBe(document.querySelector('[role=alert]'))
    await unmount(component)
  })

  it.each([
    {
      include: false,
      message:
        'No selectable text was found with invisible layers excluded. To include an existing layer, select Include existing invisible text layers and try again.',
      expected: 'toolbar.export.docxNoTextExcluded',
    },
    {
      include: true,
      message: 'No selectable text was found inside the visible pages.',
      expected: 'toolbar.export.docxNoText',
    },
  ])(
    'shows localized recovery for known empty-text refusal',
    async ({ include, message, expected }) => {
      const component = mountToolbar()
      findButton('toolbar.export.txt').click()
      await tick()
      const checkbox = document.querySelector<HTMLInputElement>('#text-export-hidden')!
      if (include) {
        checkbox.click()
        await tick()
      }
      saveDialogMock.mockResolvedValueOnce('copy.txt')
      pdfApiMocks.exportText.mockRejectedValueOnce({ kind: 'InvalidInput', message })
      findButton('security.saveCopy').click()
      await flushPromises()
      expect(document.querySelector('[role=alert]')?.textContent).toBe(expected)
      expect(checkbox.checked).toBe(false)
      await unmount(component)
    }
  )
  it('does not export if the tab switches during the picker', async () => {
    let notify!: (id: string | null) => void
    documentStoreMock.subscribeActiveDocument.mockImplementationOnce(listener => {
      notify = listener
      listener('doc-1')
      return () => {}
    })
    let finish!: (value: string | null) => void
    saveDialogMock.mockReturnValueOnce(new Promise(resolve => (finish = resolve)))
    const component = mountToolbar()
    findButton('toolbar.export.txt').click()
    await tick()
    document.querySelector<HTMLInputElement>('#text-export-hidden')!.click()
    findButton('security.saveCopy').click()
    await flushPromises()
    notify('doc-2')
    notify('doc-1')
    finish('copy.txt')
    await flushPromises()
    expect(pdfApiMocks.exportText).not.toHaveBeenCalled()
    expect(toastStoreMock.toastError).toHaveBeenCalledWith('toolbar.export.textSourceChanged')
    await unmount(component)
  })
  it('warns of uncertain publication if the source changes after export starts', async () => {
    let notify!: (id: string | null) => void
    documentStoreMock.subscribeActiveDocument.mockImplementationOnce(listener => {
      notify = listener
      listener('doc-1')
      return () => {}
    })
    let finish!: (value: string) => void
    pdfApiMocks.exportText.mockReturnValueOnce(new Promise(resolve => (finish = resolve)))
    saveDialogMock.mockResolvedValueOnce('copy.txt')
    const component = mountToolbar()
    findButton('toolbar.export.txt').click()
    await tick()
    document.querySelector<HTMLInputElement>('#text-export-hidden')!.click()
    findButton('security.saveCopy').click()
    await flushPromises()
    notify('doc-2')
    expect(toastStoreMock.toastError).toHaveBeenCalledWith('toolbar.pdfa.copyUnknown')
    finish('copy.txt')
    await flushPromises()
    expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    await unmount(component)
  })
})
