import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  closeDocument,
  deletePages,
  analyzeOcrPages,
  convertImagesToPdf,
  convertTextFileToPdf,
  exportOcrSearchablePdf,
  exportOcrText,
  exportPageAsImage,
  exportPagesAsImageBatch,
  exportPdfToDocx,
  exportTablesToCsv,
  exportText,
  extractPageText,
  getOutline,
  getPageDimensions,
  getRecentFiles,
  inspectPageBoxes,
  inspectPdfAccessibility,
  inspectPdfTagTree,
  inspectOcrAvailability,
  measurePdfGeometry,
  mergePdfs,
  ocrPageText,
  openFile,
  optimizePdfLossless,
  renderPage,
  renderThumbnail,
  reorderPages,
  rotatePages,
  runBatchJob,
  runBatchPlan,
  saveFile,
  searchDocument,
  splitPdf,
} from './pdf/index.js'
import { invokeApiCommand } from './protocol/invoke.js'
import type {
  DocumentInfo,
  OcrAnalysisResult,
  OcrAvailability,
  OcrPageTextResult,
  OcrSearchablePdfResult,
} from './pdf/index.js'

vi.mock('./protocol/invoke.js', () => ({
  invokeApiCommand: vi.fn(),
}))

const mockedInvoke = vi.mocked(invokeApiCommand)

describe('pdf split API modules', () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })

  it('forwards file commands to invoke boundary', async () => {
    mockedInvoke
      .mockResolvedValueOnce({ docId: 'd1' } as DocumentInfo)
      .mockResolvedValueOnce(undefined)
      .mockResolvedValueOnce('saved-id')
      .mockResolvedValueOnce([])
      .mockResolvedValueOnce([])

    await openFile('/tmp/a.pdf', 'pw')
    await closeDocument('d1')
    expect(await saveFile('d1', '/tmp/out.pdf')).toBe('saved-id')
    await getRecentFiles()
    await getOutline('d1')

    expect(mockedInvoke).toHaveBeenNthCalledWith(1, 'open_file', {
      path: '/tmp/a.pdf',
      password: 'pw',
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(2, 'close_document', { docId: 'd1' })
    expect(mockedInvoke).toHaveBeenNthCalledWith(3, 'save_file', {
      docId: 'd1',
      outputPath: '/tmp/out.pdf',
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(4, 'get_recent_files')
    expect(mockedInvoke).toHaveBeenNthCalledWith(5, 'get_outline', { docId: 'd1' })
  })

  it('forwards accessibility and geometry inspection commands to invoke boundary', async () => {
    mockedInvoke
      .mockResolvedValueOnce(null)
      .mockResolvedValueOnce(null)
      .mockResolvedValueOnce(null)
      .mockResolvedValueOnce(null)

    await inspectPdfAccessibility('d1')
    await inspectPdfTagTree('d1')
    await inspectPageBoxes({ docId: 'd1', pageIndex: 0 })
    await measurePdfGeometry({
      kind: 'distance',
      points: [
        { x: 0, y: 0 },
        { x: 72, y: 0 },
      ],
    })

    expect(mockedInvoke).toHaveBeenNthCalledWith(1, 'inspect_pdf_accessibility', { docId: 'd1' })
    expect(mockedInvoke).toHaveBeenNthCalledWith(2, 'inspect_pdf_tag_tree', { docId: 'd1' })
    expect(mockedInvoke).toHaveBeenNthCalledWith(3, 'inspect_page_boxes', {
      docId: 'd1',
      pageIndex: 0,
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(4, 'measure_pdf_geometry', {
      kind: 'distance',
      points: [
        { x: 0, y: 0 },
        { x: 72, y: 0 },
      ],
    })
  })

  it('forwards batch queue commands to invoke boundary', async () => {
    mockedInvoke
      .mockResolvedValueOnce({
        id: 'job-1',
        label: null,
        kind: 'optimize',
        status: 'succeeded',
        outputPaths: ['/tmp/output.pdf'],
        message: 'Optimized PDF losslessly',
        warnings: [],
        startedAt: '2026-07-03T00:00:00Z',
        completedAt: '2026-07-03T00:00:01Z',
        durationMs: 1000,
      })
      .mockResolvedValueOnce({
        name: 'Queue',
        total: 1,
        succeeded: 1,
        failed: 0,
        skipped: 0,
        outputPaths: ['/tmp/output.pdf'],
        jobs: [],
      })

    const job = {
      id: 'job-1',
      label: null,
      operation: {
        kind: 'optimize',
        inputPath: '/tmp/input.pdf',
        outputPath: '/tmp/output.pdf',
      },
    } as const
    const plan = { name: 'Queue', jobs: [job] }

    await runBatchJob(job)
    await runBatchPlan(plan, { stopOnError: true })

    expect(mockedInvoke).toHaveBeenNthCalledWith(1, 'run_batch_job', { job })
    expect(mockedInvoke).toHaveBeenNthCalledWith(2, 'run_batch_plan', {
      plan,
      options: { stopOnError: true },
    })
  })

  it('forwards render/search/edit commands to invoke boundary', async () => {
    mockedInvoke
      .mockResolvedValueOnce({ data: 'x', width: 1, height: 1 })
      .mockResolvedValueOnce('thumb')
      .mockResolvedValueOnce({ width: 100, height: 200 })
      .mockResolvedValueOnce([])
      .mockResolvedValueOnce('text')
      .mockResolvedValueOnce({
        engine: 'tesseract',
        supported: false,
        path: null,
        version: null,
        languages: [],
        reason: 'not installed',
      } as OcrAvailability)
      .mockResolvedValueOnce({
        pageCount: 1,
        minTextChars: 12,
        scannedPageCount: 1,
        pages: [],
      } as OcrAnalysisResult)
      .mockResolvedValueOnce({
        pageIndex: 0,
        text: '',
        words: [],
        meanConfidence: null,
        language: 'eng',
        pageSegmentationMode: null,
        dpi: 200,
        warnings: [],
      } as OcrPageTextResult)
      .mockResolvedValueOnce('/tmp/merged.pdf')
      .mockResolvedValueOnce(['/tmp/p1.pdf'])
      .mockResolvedValueOnce(undefined)
      .mockResolvedValueOnce(undefined)
      .mockResolvedValueOnce(null)
      .mockResolvedValueOnce('/tmp/page.png')
      .mockResolvedValueOnce({
        outputDir: '/tmp/pages',
        files: ['/tmp/pages/page_001.png'],
        pageCount: 1,
        format: 'png',
        dpi: 144,
      })
      .mockResolvedValueOnce({
        outputPath: '/tmp/tables.csv',
        pageCount: 1,
        tableCount: 1,
        rowCount: 2,
        pagesWithoutTables: [],
        bestEffort: true,
        heuristic: 'delimiter rows',
      })
      .mockResolvedValueOnce({
        outputPath: '/tmp/images.pdf',
        pageCount: 2,
        sourceCount: 2,
        warnings: [],
      })
      .mockResolvedValueOnce({
        outputPath: '/tmp/source.pdf',
        pageCount: 1,
        sourceCount: 1,
        warnings: ['Markdown was converted as stripped plain text.'],
      })
      .mockResolvedValueOnce({
        outputPath: '/tmp/optimized.pdf',
        quality: 'lossless',
        beforeBytes: 2000,
        afterBytes: 1800,
        bytesSaved: 200,
        supported: true,
        warnings: [],
      })
      .mockResolvedValueOnce({
        outputPath: 'editable.docx',
        supported: true,
        reason: 'Saved the editable DOCX copy.',
        pageCount: 1,
        pagesWithoutText: 0,
        pictureCount: 0,
        ocrPageCount: 0,
      })
      .mockResolvedValueOnce('/tmp/doc.txt')
      .mockResolvedValueOnce('/tmp/ocr.txt')
      .mockResolvedValueOnce({
        outputPath: null,
        supported: false,
        reason: 'Deferred.',
      } as OcrSearchablePdfResult)

    await renderPage('d1', 0, 96)
    await renderThumbnail('d1', 0, 120)
    await getPageDimensions('d1', 0)
    await searchDocument('d1', 'needle', true)
    await extractPageText('d1', 0)
    await inspectOcrAvailability()
    await analyzeOcrPages('d1', 12)
    await ocrPageText({
      docId: 'd1',
      pageIndex: 0,
      language: 'eng',
      pageSegmentationMode: null,
      dpi: 200,
    })
    await mergePdfs(['/tmp/a.pdf'], '/tmp/merged.pdf')
    await splitPdf('/tmp/a.pdf', [{ start: 0, end: 1 }], '/tmp')
    await deletePages('d1', [1], '/tmp/out.pdf')
    await rotatePages({
      docId: 'd1',
      pageIndices: [1],
      degrees: 90,
      outputPath: '/tmp/out.pdf',
    })
    await reorderPages('d1', [0, 1], '/tmp/out.pdf')
    await exportPageAsImage({
      docId: 'd1',
      pageIndex: 0,
      format: 'png',
      dpi: 144,
      outputPath: '/tmp/page.png',
    })
    await exportPagesAsImageBatch({
      docId: 'd1',
      pageIndices: [0],
      format: 'png',
      dpi: 144,
      outputDir: '/tmp/pages',
      filePrefix: null,
    })
    await exportTablesToCsv({
      docId: 'd1',
      pageIndices: null,
      outputPath: '/tmp/tables.csv',
    })
    await convertImagesToPdf({
      inputPaths: ['/tmp/a.png', '/tmp/b.jpg'],
      outputPath: '/tmp/images.pdf',
    })
    await convertTextFileToPdf({
      inputPath: '/tmp/source.md',
      inputFormat: 'markdown',
      outputPath: '/tmp/source.pdf',
    })
    await optimizePdfLossless({
      docId: 'd1',
      outputPath: '/tmp/optimized.pdf',
    })
    await exportPdfToDocx({
      docId: 'd1',
      outputPath: 'editable.docx',
    })
    await exportText('d1', '/tmp/doc.txt')
    await exportOcrText({
      docId: 'd1',
      pageIndices: null,
      language: 'eng',
      pageSegmentationMode: null,
      dpi: 200,
      outputPath: '/tmp/ocr.txt',
    })
    await exportOcrSearchablePdf({
      docId: 'd1',
      pageIndices: null,
      language: null,
      pageSegmentationMode: null,
      outputPath: null,
    })

    expect(mockedInvoke).toHaveBeenNthCalledWith(1, 'render_page', {
      docId: 'd1',
      pageIndex: 0,
      dpi: 96,
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(2, 'render_thumbnail', {
      docId: 'd1',
      pageIndex: 0,
      maxWidth: 120,
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(3, 'get_page_dimensions', {
      docId: 'd1',
      pageIndex: 0,
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(4, 'search_document', {
      docId: 'd1',
      query: 'needle',
      caseSensitive: true,
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(5, 'extract_page_text', {
      docId: 'd1',
      pageIndex: 0,
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(6, 'inspect_ocr_availability')
    expect(mockedInvoke).toHaveBeenNthCalledWith(7, 'analyze_ocr_pages', {
      docId: 'd1',
      minTextChars: 12,
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(8, 'ocr_page_text', {
      docId: 'd1',
      pageIndex: 0,
      language: 'eng',
      pageSegmentationMode: null,
      dpi: 200,
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(9, 'merge_pdfs', {
      paths: ['/tmp/a.pdf'],
      outputPath: '/tmp/merged.pdf',
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(10, 'split_pdf', {
      path: '/tmp/a.pdf',
      ranges: [{ start: 0, end: 1 }],
      outputDir: '/tmp',
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(11, 'delete_pages', {
      docId: 'd1',
      pageIndices: [1],
      outputPath: '/tmp/out.pdf',
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(12, 'rotate_pages', {
      docId: 'd1',
      pageIndices: [1],
      degrees: 90,
      outputPath: '/tmp/out.pdf',
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(13, 'reorder_pages', {
      docId: 'd1',
      newOrder: [0, 1],
      outputPath: '/tmp/out.pdf',
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(14, 'export_page_as_image', {
      docId: 'd1',
      pageIndex: 0,
      format: 'png',
      dpi: 144,
      outputPath: '/tmp/page.png',
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(15, 'export_pages_as_image_batch', {
      docId: 'd1',
      pageIndices: [0],
      format: 'png',
      dpi: 144,
      outputDir: '/tmp/pages',
      filePrefix: null,
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(16, 'export_tables_to_csv', {
      docId: 'd1',
      pageIndices: null,
      outputPath: '/tmp/tables.csv',
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(17, 'convert_images_to_pdf', {
      inputPaths: ['/tmp/a.png', '/tmp/b.jpg'],
      outputPath: '/tmp/images.pdf',
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(18, 'convert_text_file_to_pdf', {
      inputPath: '/tmp/source.md',
      inputFormat: 'markdown',
      outputPath: '/tmp/source.pdf',
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(19, 'optimize_pdf_lossless', {
      docId: 'd1',
      outputPath: '/tmp/optimized.pdf',
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(20, 'export_pdf_to_docx', {
      docId: 'd1',
      outputPath: 'editable.docx',
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(21, 'export_text', {
      docId: 'd1',
      outputPath: '/tmp/doc.txt',
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(22, 'export_ocr_text', {
      docId: 'd1',
      pageIndices: null,
      language: 'eng',
      pageSegmentationMode: null,
      dpi: 200,
      outputPath: '/tmp/ocr.txt',
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(23, 'export_ocr_searchable_pdf', {
      docId: 'd1',
      pageIndices: null,
      language: null,
      pageSegmentationMode: null,
      outputPath: null,
    })
  })
})
