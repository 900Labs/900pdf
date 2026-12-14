// @vitest-environment happy-dom

import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  addDirectImageToCurrentPage,
  addDirectLinkToCurrentPage,
  addDirectShapeToCurrentPage,
  addDirectTextBoxToCurrentPage,
  convertImageFilesToPdf,
  convertTextLikeFileToPdf,
  exportCurrentPageAsImage,
  exportDocumentImageBatch,
  exportDocumentTablesCsv,
  exportDocumentText,
  exportPdfToDocxUnsupported,
  inferImageExportFormat,
  inspectDirectObjectsOnCurrentPage,
  optimizeCurrentPdfLossless,
  parsePrintPageRanges,
  printDocument,
  reportDirectTextReplacementUnsupported,
  rotateCurrentPageClockwise,
  toggleTheme,
  type ToolbarExportActionContext,
  type ToolbarRotateActionContext,
  type ToolbarSettingsStore,
  type ToolbarThemeActionContext,
} from './actions.js'
import { PRINT_PREPARE_EVENT, PRINT_READY_EVENT } from '../print-events.js'

const {
  applyDirectContentEdits,
  convertImagesToPdf,
  convertTextFileToPdf,
  exportPageAsImage,
  exportPagesAsImageBatch,
  exportPdfToDocx,
  exportTablesToCsv,
  exportText,
  inspectDirectPageObjects,
  optimizePdfLossless,
  replaceDirectText,
  rotatePages,
  openDialog,
  saveDialog,
} = vi.hoisted(() => ({
  applyDirectContentEdits: vi.fn(),
  convertImagesToPdf: vi.fn(),
  convertTextFileToPdf: vi.fn(),
  exportPageAsImage: vi.fn(),
  exportPagesAsImageBatch: vi.fn(),
  exportPdfToDocx: vi.fn(),
  exportTablesToCsv: vi.fn(),
  exportText: vi.fn(),
  inspectDirectPageObjects: vi.fn(),
  optimizePdfLossless: vi.fn(),
  replaceDirectText: vi.fn(),
  rotatePages: vi.fn(),
  openDialog: vi.fn(),
  saveDialog: vi.fn(),
}))

vi.mock('@tauri-apps/plugin-dialog', () => ({
  open: openDialog,
  save: saveDialog,
}))

vi.mock('$lib/api/pdf/index.js', () => ({
  applyDirectContentEdits,
  convertImagesToPdf,
  convertTextFileToPdf,
  exportPageAsImage,
  exportPagesAsImageBatch,
  exportPdfToDocx,
  exportTablesToCsv,
  exportText,
  inspectDirectPageObjects,
  optimizePdfLossless,
  replaceDirectText,
  rotatePages,
}))

function createExportActionContext(): {
  context: ToolbarExportActionContext
  exportingTransitions: boolean[]
} {
  const exportingTransitions: boolean[] = []
  let exporting = false
  const context: ToolbarExportActionContext = {
    documentStore: {
      activeDocument: {
        docId: 'doc-1',
        fileName: 'Quarterly.pdf',
      },
      currentPage: 2,
    },
    shellStore: {
      setLoading: vi.fn(),
      clearLoading: vi.fn(),
    },
    toastStore: {
      toastError: vi.fn(),
      toastSuccess: vi.fn(),
    },
    t: key => key,
    isExporting: () => exporting,
    setExporting: next => {
      exporting = next
      exportingTransitions.push(next)
    },
  }

  return { context, exportingTransitions }
}

function createRotateActionContext(): { context: ToolbarRotateActionContext } {
  return {
    context: {
      documentStore: {
        activeDocument: {
          docId: 'doc-1',
          fileName: 'Quarterly.pdf',
        },
        currentPage: 2,
      },
      toastStore: {
        toastError: vi.fn(),
        toastSuccess: vi.fn(),
      },
      t: key => key,
    },
  }
}

function createThemeActionContext(settingsStore: ToolbarSettingsStore): ToolbarThemeActionContext {
  return {
    settingsStore,
    toastStore: {
      toastError: vi.fn(),
      toastSuccess: vi.fn(),
    },
    t: key => key,
  }
}

beforeEach(() => {
  vi.clearAllMocks()
  convertImagesToPdf.mockResolvedValue({
    outputPath: '/tmp/images.pdf',
    pageCount: 2,
    sourceCount: 2,
    warnings: [],
  })
  convertTextFileToPdf.mockResolvedValue({
    outputPath: '/tmp/source.pdf',
    pageCount: 1,
    sourceCount: 1,
    warnings: [],
  })
  exportPageAsImage.mockResolvedValue(undefined)
  exportPagesAsImageBatch.mockResolvedValue({
    outputDir: '/tmp/pages',
    files: ['/tmp/pages/Quarterly_page_001.png'],
    pageCount: 1,
    format: 'png',
    dpi: 144,
  })
  exportPdfToDocx.mockResolvedValue({
    outputPath: null,
    supported: false,
    reason: 'PDF-to-DOCX reconstruction is unsupported in this build.',
  })
  exportTablesToCsv.mockResolvedValue({
    outputPath: '/tmp/tables.csv',
    pageCount: 3,
    tableCount: 1,
    rowCount: 2,
    bestEffort: true,
    heuristic: 'delimiter rows',
  })
  exportText.mockResolvedValue(undefined)
  optimizePdfLossless.mockResolvedValue({
    outputPath: '/tmp/optimized.pdf',
    quality: 'lossless',
    beforeBytes: 2000,
    afterBytes: 1800,
    bytesSaved: 200,
    supported: true,
    warnings: [],
  })
  applyDirectContentEdits.mockResolvedValue({
    outputPath: '/tmp/direct.pdf',
    addedContentObjectCount: 1,
    addedLinkAnnotationCount: 0,
    deletedLinkAnnotationCount: 0,
    unsupportedDeletionCount: 0,
    warnings: [],
  })
  replaceDirectText.mockResolvedValue({
    outputPath: null,
    supported: false,
    reason: 'Replacing arbitrary existing PDF text is unsupported.',
  })
  inspectDirectPageObjects.mockResolvedValue({
    pageIndex: 1,
    pageWidth: 612,
    pageHeight: 792,
    objects: [
      {
        kind: 'text',
        pageIndex: 1,
        bounds: { x: 72, y: 72, width: 120, height: 14 },
        label: 'Reviewed',
        fontName: 'F900PDFDirect',
        fontSize: 14,
        color: '#111111',
        target: null,
      },
      {
        kind: 'link',
        pageIndex: 1,
        bounds: { x: 72, y: 96, width: 120, height: 20 },
        label: 'link annotation',
        fontName: null,
        fontSize: null,
        color: null,
        target: 'https://example.com',
      },
    ],
    warnings: [],
  })
  rotatePages.mockResolvedValue(undefined)
})

describe('toolbar actions', () => {
  it('infers image export format from the output extension', () => {
    expect(inferImageExportFormat('/tmp/page.png')).toBe('png')
    expect(inferImageExportFormat('/tmp/page.JPG')).toBe('jpeg')
    expect(inferImageExportFormat('/tmp/page.jpeg')).toBe('jpeg')
    expect(inferImageExportFormat('page.TIF')).toBe('tiff')
    expect(inferImageExportFormat('page.tiff')).toBe('tiff')
    expect(inferImageExportFormat('page', 'tiff')).toBe('tiff')
  })

  it('exports the current page as an image with loading and success feedback', async () => {
    const { context, exportingTransitions } = createExportActionContext()
    saveDialog.mockResolvedValueOnce('/tmp/out.jpeg')

    await exportCurrentPageAsImage(context)

    expect(saveDialog).toHaveBeenCalledWith({
      filters: [
        { name: 'PNG Image', extensions: ['png'] },
        { name: 'JPEG Image', extensions: ['jpg', 'jpeg'] },
        { name: 'TIFF Image', extensions: ['tiff', 'tif'] },
      ],
      defaultPath: 'Quarterly_page_2.png',
    })
    expect(exportPageAsImage).toHaveBeenCalledWith({
      docId: 'doc-1',
      pageIndex: 1,
      format: 'jpeg',
      dpi: 144,
      outputPath: '/tmp/out.jpeg',
    })
    expect(context.shellStore.setLoading).toHaveBeenCalledWith('export-page-image')
    expect(context.shellStore.clearLoading).toHaveBeenCalledWith('export-page-image')
    expect(context.toastStore.toastSuccess).toHaveBeenCalledWith('export.exportSuccess')
    expect(exportingTransitions).toEqual([true, false])
  })

  it('exports the requested TIFF page even if navigation changes during the dialog', async () => {
    const { context } = createExportActionContext()
    saveDialog.mockImplementationOnce(async () => {
      context.documentStore.currentPage = 4
      return 'page.tif'
    })
    await exportCurrentPageAsImage(context, 'tiff')
    expect(saveDialog.mock.calls[0][0].defaultPath).toBe('Quarterly_page_2.tiff')
    expect(saveDialog.mock.calls[0][0].filters[0].extensions).toEqual(['tiff', 'tif'])
    expect(exportPageAsImage).toHaveBeenCalledWith({
      docId: 'doc-1',
      pageIndex: 1,
      format: 'tiff',
      dpi: 144,
      outputPath: 'page.tif',
    })
  })

  it('exports document text to the selected path', async () => {
    const { context } = createExportActionContext()
    saveDialog.mockResolvedValueOnce('/tmp/document.txt')

    await exportDocumentText(context)

    expect(saveDialog).toHaveBeenCalledWith({
      filters: [{ name: 'Text File', extensions: ['txt'] }],
      defaultPath: 'Quarterly.txt',
    })
    expect(exportText).toHaveBeenCalledWith('doc-1', '/tmp/document.txt')
    expect(context.toastStore.toastSuccess).toHaveBeenCalledWith('export.exportSuccess')
  })

  it('exports all pages as a deterministic PNG batch into a selected directory', async () => {
    const { context, exportingTransitions } = createExportActionContext()
    openDialog.mockResolvedValueOnce('/tmp/pages')

    await exportDocumentImageBatch(context)

    expect(openDialog).toHaveBeenCalledWith({
      directory: true,
      multiple: false,
      title: 'Choose folder for page images',
    })
    expect(exportPagesAsImageBatch).toHaveBeenCalledWith({
      docId: 'doc-1',
      pageIndices: null,
      format: 'png',
      dpi: 144,
      outputDir: '/tmp/pages',
      filePrefix: 'Quarterly',
    })
    expect(context.shellStore.setLoading).toHaveBeenCalledWith('export-image-batch')
    expect(context.shellStore.clearLoading).toHaveBeenCalledWith('export-image-batch')
    expect(context.toastStore.toastSuccess).toHaveBeenCalledWith('Exported 1 page image.')
    expect(exportingTransitions).toEqual([true, false])
  })

  it('exports best-effort table candidates to CSV', async () => {
    const { context } = createExportActionContext()
    saveDialog.mockResolvedValueOnce('/tmp/tables.csv')

    await exportDocumentTablesCsv(context)

    expect(exportTablesToCsv).toHaveBeenCalledWith({
      docId: 'doc-1',
      pageIndices: null,
      outputPath: '/tmp/tables.csv',
    })
    expect(context.toastStore.toastSuccess).toHaveBeenCalledWith('export.exportSuccess')
  })

  it('converts selected images to a PDF copy', async () => {
    const { context } = createExportActionContext()
    openDialog.mockResolvedValueOnce(['/tmp/a.png', '/tmp/b.jpg'])
    saveDialog.mockResolvedValueOnce('/tmp/images.pdf')

    await convertImageFilesToPdf(context)

    expect(convertImagesToPdf).toHaveBeenCalledWith({
      inputPaths: ['/tmp/a.png', '/tmp/b.jpg'],
      outputPath: '/tmp/images.pdf',
    })
    expect(context.toastStore.toastSuccess).toHaveBeenCalledWith(
      'Created 2 page PDF from 2 images.'
    )
  })

  it('converts markdown to a plain-text PDF with explicit warning text', async () => {
    const { context } = createExportActionContext()
    openDialog.mockResolvedValueOnce('/tmp/source.md')
    saveDialog.mockResolvedValueOnce('/tmp/source.pdf')
    convertTextFileToPdf.mockResolvedValueOnce({
      outputPath: '/tmp/source.pdf',
      pageCount: 1,
      sourceCount: 1,
      warnings: ['markdown input was converted as stripped plain text.'],
    })

    await convertTextLikeFileToPdf(context, 'markdown')

    expect(convertTextFileToPdf).toHaveBeenCalledWith({
      inputPath: '/tmp/source.md',
      inputFormat: 'markdown',
      outputPath: '/tmp/source.pdf',
    })
    expect(context.toastStore.toastSuccess).toHaveBeenCalledWith(
      'Created 1 page PDF from markdown. markdown input was converted as stripped plain text.'
    )
  })

  it('explains why text conversion rejected an unsupported character', async () => {
    const { context, exportingTransitions } = createExportActionContext()
    openDialog.mockResolvedValueOnce('/tmp/source.txt')
    saveDialog.mockResolvedValueOnce('/tmp/source.pdf')
    const message =
      'Simple PDF conversion cannot render character U+6771. Use a PDF export tool with a font that supports your text.'
    convertTextFileToPdf.mockRejectedValueOnce({ kind: 'InvalidInput', message })

    await convertTextLikeFileToPdf(context, 'txt')

    expect(context.toastStore.toastError).toHaveBeenCalledWith(message)
    expect(context.toastStore.toastSuccess).not.toHaveBeenCalled()
    expect(context.shellStore.clearLoading).toHaveBeenCalledWith('convert-text-to-pdf')
    expect(exportingTransitions).toEqual([true, false])
  })

  it('runs lossless optimization through a PDF save destination', async () => {
    const { context } = createExportActionContext()
    saveDialog.mockResolvedValueOnce('/tmp/optimized.pdf')

    await optimizeCurrentPdfLossless(context)

    expect(optimizePdfLossless).toHaveBeenCalledWith({
      docId: 'doc-1',
      outputPath: '/tmp/optimized.pdf',
    })
  })

  it('adds a direct text box to a saved PDF copy', async () => {
    const { context, exportingTransitions } = createExportActionContext()
    const promptSpy = vi.spyOn(window, 'prompt').mockReturnValueOnce('Reviewed')
    saveDialog.mockResolvedValueOnce('/tmp/direct-text.pdf')

    await addDirectTextBoxToCurrentPage(context)

    expect(applyDirectContentEdits).toHaveBeenCalledWith({
      docId: 'doc-1',
      additions: [
        {
          kind: 'textBox',
          pageIndex: 1,
          bounds: { x: 72, y: 72, width: 240, height: 48 },
          text: 'Reviewed',
          style: { fontSize: 14, color: '#111111' },
        },
      ],
      linkDeletions: [],
      outputPath: '/tmp/direct-text.pdf',
    })
    expect(context.shellStore.setLoading).toHaveBeenCalledWith('direct-content-edit')
    expect(context.shellStore.clearLoading).toHaveBeenCalledWith('direct-content-edit')
    expect(exportingTransitions).toEqual([true, false])
    promptSpy.mockRestore()
  })

  it('rejects non-ASCII direct text before opening the save dialog', async () => {
    const { context } = createExportActionContext()
    const promptSpy = vi.spyOn(window, 'prompt').mockReturnValueOnce('Résumé')

    await addDirectTextBoxToCurrentPage(context)

    expect(saveDialog).not.toHaveBeenCalled()
    expect(applyDirectContentEdits).not.toHaveBeenCalled()
    expect(context.toastStore.toastError).toHaveBeenCalledWith(
      'Direct text boxes currently support ASCII text only.'
    )
    promptSpy.mockRestore()
  })

  it('adds direct shape and link objects through the same persisted edit command', async () => {
    const { context } = createExportActionContext()
    saveDialog.mockResolvedValueOnce('/tmp/direct-shape.pdf')

    await addDirectShapeToCurrentPage(context, 'rectangle')

    expect(applyDirectContentEdits).toHaveBeenLastCalledWith(
      expect.objectContaining({
        additions: [
          expect.objectContaining({
            kind: 'shape',
            shape: 'rectangle',
            pageIndex: 1,
          }),
        ],
      })
    )

    const promptSpy = vi.spyOn(window, 'prompt').mockReturnValueOnce('https://example.com')
    saveDialog.mockResolvedValueOnce('/tmp/direct-link.pdf')

    await addDirectLinkToCurrentPage(context)

    expect(applyDirectContentEdits).toHaveBeenLastCalledWith(
      expect.objectContaining({
        additions: [
          expect.objectContaining({
            kind: 'link',
            url: 'https://example.com',
            pageIndex: 1,
          }),
        ],
      })
    )
    promptSpy.mockRestore()
  })

  it('adds a direct image object from a selected file path', async () => {
    const { context } = createExportActionContext()
    openDialog.mockResolvedValueOnce('/tmp/stamp.png')
    saveDialog.mockResolvedValueOnce('/tmp/direct-image.pdf')

    await addDirectImageToCurrentPage(context)

    expect(openDialog).toHaveBeenCalledWith({
      multiple: false,
      filters: [{ name: 'Image Files', extensions: ['png', 'jpg', 'jpeg'] }],
      title: 'Choose PNG or JPEG image',
    })
    expect(applyDirectContentEdits).toHaveBeenCalledWith({
      docId: 'doc-1',
      additions: [
        {
          kind: 'image',
          pageIndex: 1,
          bounds: { x: 72, y: 72, width: 180, height: 120 },
          imageData: null,
          imagePath: '/tmp/stamp.png',
          altText: 'stamp',
        },
      ],
      linkDeletions: [],
      outputPath: '/tmp/direct-image.pdf',
    })
  })

  it('surfaces direct text replacement as an explicit unsupported result', async () => {
    const { context } = createExportActionContext()

    await reportDirectTextReplacementUnsupported(context)

    expect(replaceDirectText).toHaveBeenCalledWith({
      docId: 'doc-1',
      pageIndex: 1,
      bounds: null,
      searchText: '',
      replacementText: '',
      outputPath: '',
    })
    expect(context.toastStore.toastError).toHaveBeenCalledWith(
      'Replacing arbitrary existing PDF text is unsupported.'
    )
  })

  it('inspects direct objects on the current page with summary feedback', async () => {
    const { context } = createExportActionContext()

    await inspectDirectObjectsOnCurrentPage(context)

    expect(inspectDirectPageObjects).toHaveBeenCalledWith({
      docId: 'doc-1',
      pageIndex: 1,
    })
    expect(context.shellStore.setLoading).toHaveBeenCalledWith('direct-object-inspector')
    expect(context.shellStore.clearLoading).toHaveBeenCalledWith('direct-object-inspector')
    expect(context.toastStore.toastSuccess).toHaveBeenCalledWith(
      'Page objects: 1 text, 0 image, 0 shape, 1 link.'
    )
  })

  it('surfaces DOCX as an explicit unsupported conversion boundary', async () => {
    const { context, exportingTransitions } = createExportActionContext()
    saveDialog.mockResolvedValueOnce('/tmp/source.docx')

    await exportPdfToDocxUnsupported(context)

    expect(exportPdfToDocx).toHaveBeenCalledWith({
      docId: 'doc-1',
      outputPath: '/tmp/source.docx',
    })
    expect(context.toastStore.toastError).toHaveBeenCalledWith(
      'PDF-to-DOCX reconstruction is unsupported in this build.'
    )
    expect(context.shellStore.clearLoading).toHaveBeenCalledWith('export-docx-unsupported')
    expect(exportingTransitions).toEqual([true, false])
  })

  it('keeps export loading state balanced when API errors use structured codes', async () => {
    const consoleError = vi.spyOn(console, 'error').mockImplementation(() => undefined)
    const { context, exportingTransitions } = createExportActionContext()
    saveDialog.mockResolvedValueOnce('/tmp/out.png')
    exportPageAsImage.mockRejectedValueOnce({ kind: 'FileSystem', message: 'permission denied' })

    await exportCurrentPageAsImage(context)

    expect(context.toastStore.toastError).toHaveBeenCalledWith('errors.fileSystem')
    expect(context.shellStore.clearLoading).toHaveBeenCalledWith('export-page-image')
    expect(exportingTransitions).toEqual([true, false])
    consoleError.mockRestore()
  })

  it('does not enter export loading state when the save dialog fails', async () => {
    const consoleError = vi.spyOn(console, 'error').mockImplementation(() => undefined)
    const { context, exportingTransitions } = createExportActionContext()
    saveDialog.mockRejectedValueOnce(new Error('dialog unavailable'))

    await exportDocumentText(context)

    expect(context.toastStore.toastError).toHaveBeenCalledWith('errors.saveDialogFailed')
    expect(context.shellStore.setLoading).not.toHaveBeenCalled()
    expect(exportingTransitions).toEqual([])
    consoleError.mockRestore()
  })

  it('rotates the current page clockwise into the selected output file', async () => {
    const { context } = createRotateActionContext()
    saveDialog.mockResolvedValueOnce('/tmp/rotated.pdf')

    await rotateCurrentPageClockwise(context)

    expect(rotatePages).toHaveBeenCalledWith({
      docId: 'doc-1',
      pageIndices: [1],
      degrees: 90,
      outputPath: '/tmp/rotated.pdf',
    })
    expect(context.toastStore.toastSuccess).toHaveBeenCalledWith('toolbar.rotateSuccess')
  })

  it('parses print page ranges and rejects out-of-bounds ranges', () => {
    expect(parsePrintPageRanges('all', 5)).toEqual([{ start: 1, end: 5 }])
    expect(parsePrintPageRanges('1-3, 5', 5)).toEqual([
      { start: 1, end: 3 },
      { start: 5, end: 5 },
    ])
    expect(parsePrintPageRanges('1-9', 5)).toBeNull()
  })

  it('applies print state before invoking browser print', async () => {
    document.body.innerHTML = `
      <div class="page-wrapper" data-page-index="0">
        <div class="page-frame" style="width: 600px; height: 800px;">
          <img class="page-print-image" alt="" />
        </div>
      </div>
      <div class="page-wrapper" data-page-index="1">
        <div class="page-frame" style="width: 600px; height: 800px;">
          <img class="page-print-image" alt="" />
        </div>
      </div>
      <div class="page-wrapper" data-page-index="2">
        <div class="page-frame" style="width: 600px; height: 800px;">
          <img class="page-print-image" alt="" />
        </div>
      </div>
    `
    const printSpy = vi.spyOn(window, 'print').mockImplementation(() => undefined)
    const context = {
      toastStore: {
        toastError: vi.fn(),
        toastSuccess: vi.fn(),
      },
      t: (key: string) => key,
    }

    await printDocument(context, {
      pageRanges: [{ start: 2, end: 2 }],
      fitMode: 'custom-scale',
      scalePercent: 80,
    })

    expect(printSpy).toHaveBeenCalled()
    expect(document.documentElement.dataset.printFit).toBe('custom-scale')
    expect(document.documentElement.style.getPropertyValue('--print-scale')).toBe('0.8')
    expect(document.querySelector('[data-page-index="0"]')?.getAttribute('data-print-hidden')).toBe(
      'true'
    )
    expect(document.querySelector('[data-page-index="1"]')?.getAttribute('data-print-hidden')).toBe(
      'false'
    )
    window.dispatchEvent(new Event('afterprint'))
    expect(document.documentElement.dataset.printFit).toBeUndefined()
    expect(document.querySelectorAll('[data-print-hidden]').length).toBe(0)

    printSpy.mockRestore()
  })

  it('resolves fit-page and fit-width print scales from visible page frames', async () => {
    document.body.innerHTML = `
      <div class="page-wrapper" data-page-index="0">
        <div class="page-frame" style="width: 600px; height: 1200px;">
          <img class="page-print-image" alt="" />
        </div>
      </div>
    `
    const printSpy = vi.spyOn(window, 'print').mockImplementation(() => undefined)
    const context = {
      toastStore: {
        toastError: vi.fn(),
        toastSuccess: vi.fn(),
      },
      t: (key: string) => key,
    }

    await printDocument(context, {
      pageRanges: [{ start: 1, end: 1 }],
      fitMode: 'fit-width',
      scalePercent: 100,
    })
    expect(document.documentElement.style.getPropertyValue('--print-scale')).toBe('1')
    window.dispatchEvent(new Event('afterprint'))

    await printDocument(context, {
      pageRanges: [{ start: 1, end: 1 }],
      fitMode: 'fit-page',
      scalePercent: 100,
    })
    expect(document.documentElement.style.getPropertyValue('--print-scale')).toBe('0.8')
    window.dispatchEvent(new Event('afterprint'))

    printSpy.mockRestore()
  })

  it('waits for viewer print preparation when requested pages are still skeletons', async () => {
    document.body.innerHTML = `
      <div class="page-wrapper" data-page-index="0">
        <div class="page-frame"><div class="page-skeleton"></div></div>
      </div>
      <div class="page-wrapper" data-page-index="1">
        <div class="page-frame" style="width: 600px; height: 800px;">
          <img class="page-image" alt="" />
        </div>
      </div>
    `
    const printSpy = vi.spyOn(window, 'print').mockImplementation(() => undefined)
    const context = {
      toastStore: {
        toastError: vi.fn(),
        toastSuccess: vi.fn(),
      },
      t: (key: string) => key,
    }
    let preparedPages: number[] = []
    const onPrepare = (event: Event) => {
      event.preventDefault()
      const detail = (event as CustomEvent<{ requestId: string; pageIndices: number[] }>).detail
      preparedPages = detail.pageIndices
      window.dispatchEvent(
        new CustomEvent(PRINT_READY_EVENT, {
          detail: {
            requestId: detail.requestId,
            ok: true,
          },
        })
      )
    }
    window.addEventListener(PRINT_PREPARE_EVENT, onPrepare)

    await printDocument(context, {
      pageRanges: [{ start: 1, end: 2 }],
      fitMode: 'actual-size',
      scalePercent: 100,
    })

    expect(preparedPages).toEqual([0, 1])
    expect(printSpy).toHaveBeenCalled()
    expect(context.toastStore.toastError).not.toHaveBeenCalled()

    window.dispatchEvent(new Event('afterprint'))
    window.removeEventListener(PRINT_PREPARE_EVENT, onPrepare)
    printSpy.mockRestore()
  })

  it('maps rotate API errors through structured error codes', async () => {
    const consoleError = vi.spyOn(console, 'error').mockImplementation(() => undefined)
    const { context } = createRotateActionContext()
    saveDialog.mockResolvedValueOnce('/tmp/rotated.pdf')
    rotatePages.mockRejectedValueOnce({ kind: 'InvalidInput', message: 'bad range' })

    await rotateCurrentPageClockwise(context)

    expect(context.toastStore.toastError).toHaveBeenCalledWith('errors.invalidInput')
    consoleError.mockRestore()
  })

  it('toggles between light and dark themes through the settings store', async () => {
    const settingsStore: ToolbarSettingsStore = {
      effectiveTheme: 'light',
      setTheme: vi.fn(),
    }
    const context = createThemeActionContext(settingsStore)

    await toggleTheme(context)
    expect(settingsStore.setTheme).toHaveBeenCalledWith('dark')

    settingsStore.effectiveTheme = 'dark'
    await toggleTheme(context)
    expect(settingsStore.setTheme).toHaveBeenCalledWith('light')
  })

  it('reports theme persistence failures through toolbar feedback', async () => {
    const consoleError = vi.spyOn(console, 'error').mockImplementation(() => undefined)
    const settingsStore: ToolbarSettingsStore = {
      effectiveTheme: 'light',
      setTheme: vi.fn().mockRejectedValueOnce({
        code: 'SettingsOperationFailed',
        message: 'persist failed',
      }),
    }
    const context = createThemeActionContext(settingsStore)

    await toggleTheme(context)

    expect(context.toastStore.toastError).toHaveBeenCalledWith('errors.unknown')
    expect(consoleError).toHaveBeenCalledWith(
      '[Toolbar] Failed to toggle theme:',
      expect.objectContaining({
        code: 'Unknown',
        message: 'persist failed',
      })
    )
    consoleError.mockRestore()
  })
})
