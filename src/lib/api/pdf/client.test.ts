import { describe, expect, it, vi } from 'vitest'
import {
  createPdfApiClient,
  type ApplyDirectObjectEditsRequest,
  type SaveReviewedTablesRequest,
} from './index.js'
import type { ApiCommandRunner } from '../protocol/client.js'

describe('pdf API command client', () => {
  it('sends the reviewed rows, a new job ID and any requested save format', async () => {
    const preview = {
      sourceRevision: '00000000-0000-4000-8000-000000000003',
      pageCount: 1,
      rows: [{ page: 1, table: 1, row: 1, cells: ['Item', '4'], uncertain: [false, true] }],
      pagesWithoutTables: [],
    }
    const runner = vi.fn().mockResolvedValue(undefined).mockResolvedValueOnce(preview)
    const client = createPdfApiClient(runner as ApiCommandRunner)
    const request = {
      docId: 'doc-1',
      jobId: '00000000-0000-4000-8000-000000000001',
      ocrLanguage: 'swe+eng',
      recognizeMixedPages: true,
      includeHiddenText: false,
    }
    const save = {
      ...request,
      jobId: '00000000-0000-4000-8000-000000000002',
      expected: preview,
      outputPath: 'reviewed.csv',
    }
    const csv: SaveReviewedTablesRequest = {
      ...save,
      jobId: '00000000-0000-4000-8000-000000000004',
      format: 'csv',
    }
    const workbook: SaveReviewedTablesRequest = {
      ...save,
      jobId: '00000000-0000-4000-8000-000000000005',
      outputPath: 'reviewed.xlsx',
      format: 'xlsx',
    }
    await expect(client.previewPdfTables(request)).resolves.toEqual(preview)
    await expect(client.saveReviewedTables(save)).resolves.toBeUndefined()
    await expect(client.saveReviewedTables(csv)).resolves.toBeUndefined()
    await expect(client.saveReviewedTables(workbook)).resolves.toBeUndefined()
    expect(runner.mock.calls).toStrictEqual([
      ['preview_pdf_tables', request],
      ['save_reviewed_tables', save],
      ['save_reviewed_tables', csv],
      ['save_reviewed_tables', workbook],
    ])
  })

  it('routes PDF/A checks and exports with their exact requests and results', async () => {
    const check = { status: 'nonCompliant', findings: ['6.1.3-1'], outputPath: null, pageCount: 2 }
    const saved = { status: 'compliant', findings: [], outputPath: 'archive.pdf', pageCount: 2 }
    const runner = vi
      .fn()
      .mockResolvedValueOnce(check)
      .mockResolvedValueOnce(saved) as ApiCommandRunner
    const client = createPdfApiClient(runner)
    await expect(client.checkPdfa({ docId: 'doc-1' })).resolves.toEqual(check)
    await expect(client.exportPdfa({ docId: 'doc-1', outputPath: 'archive.pdf' })).resolves.toEqual(
      saved
    )
    expect(runner).toHaveBeenNthCalledWith(1, 'check_pdfa', { docId: 'doc-1' })
    expect(runner).toHaveBeenNthCalledWith(2, 'export_pdfa', {
      docId: 'doc-1',
      outputPath: 'archive.pdf',
    })
  })

  it('forwards signature invalidation acknowledgement only on opt-in', async () => {
    const runner = vi.fn(async () => null)
    const client = createPdfApiClient(runner as ApiCommandRunner)
    await client.saveFile('doc-1', 'copy.pdf')
    await client.saveFile('doc-1', 'copy.pdf', true)
    await client.reorderPages('doc-1', [1, 0], 'copy.pdf')
    await client.reorderPages('doc-1', [1, 0], 'copy.pdf', true)
    expect(runner).toHaveBeenNthCalledWith(1, 'save_file', {
      docId: 'doc-1',
      outputPath: 'copy.pdf',
    })
    expect(runner).toHaveBeenNthCalledWith(2, 'save_file', {
      docId: 'doc-1',
      outputPath: 'copy.pdf',
      acknowledgeSignatureInvalidation: true,
    })
    expect(runner).toHaveBeenNthCalledWith(3, 'reorder_pages', {
      docId: 'doc-1',
      newOrder: [1, 0],
      outputPath: 'copy.pdf',
    })
    expect(runner).toHaveBeenNthCalledWith(4, 'reorder_pages', {
      docId: 'doc-1',
      newOrder: [1, 0],
      outputPath: 'copy.pdf',
      acknowledgeSignatureInvalidation: true,
    })
  })

  it('passes the hidden-text Word opt-in unchanged and omits it by default', async () => {
    const result = {
      supported: true,
      outputPath: 'copy.docx',
      reason: '',
      pageCount: 1,
      pagesWithoutText: 0,
      pictureCount: 0,
      ocrPageCount: 0,
    }
    const runner = vi.fn(async () => result)
    const client = createPdfApiClient(runner as ApiCommandRunner)
    const request = { docId: 'doc-1', outputPath: 'copy.docx' }
    await client.exportPdfToDocx(request)
    await client.exportPdfToDocx({ ...request, includeHiddenText: true })
    expect(runner.mock.calls).toStrictEqual([
      ['export_pdf_to_docx', request],
      ['export_pdf_to_docx', { ...request, includeHiddenText: true }],
    ])
  })

  it('passes the Word OCR language order and job UUID through the existing command', async () => {
    const result = {
      supported: true,
      outputPath: 'copy.docx',
      reason: '',
      pageCount: 3,
      pagesWithoutText: 1,
      pictureCount: 0,
      ocrPageCount: 1,
    }
    const runner = vi.fn(async () => result)
    const client = createPdfApiClient(runner as ApiCommandRunner)
    const request = {
      docId: 'doc-1',
      outputPath: 'copy.docx',
      ocrLanguage: 'swe+eng',
      jobId: '12345678-9abc-4def-8123-456789abcdef',
    }
    await expect(client.exportPdfToDocx(request)).resolves.toEqual(result)
    expect(runner).toHaveBeenCalledExactlyOnceWith('export_pdf_to_docx', request)
    await client.exportPdfToDocx({ ...request, recognizeMixedPages: true })
    expect(runner).toHaveBeenLastCalledWith('export_pdf_to_docx', {
      ...request,
      recognizeMixedPages: true,
    })
  })

  it.each([undefined, true, false])(
    'forwards or omits hidden text in text and table exports: %s',
    async includeHiddenText => {
      const runner = vi.fn(async () => null)
      const client = createPdfApiClient(runner as ApiCommandRunner)
      const flags = includeHiddenText === undefined ? {} : { includeHiddenText }
      const text = { docId: 'doc-1', outputPath: 'copy.txt' }
      const formatted = { docId: 'doc-1', format: 'html', outputPath: 'copy.html' } as const
      const tables = { docId: 'doc-1', pageIndices: [0, 2], outputPath: 'copy.csv' }

      await client.exportText(text.docId, text.outputPath, includeHiddenText)
      await client.exportTextAsFormat(
        formatted.docId,
        formatted.format,
        formatted.outputPath,
        includeHiddenText
      )
      await client.exportTablesToCsv({ ...tables, includeHiddenText })

      expect(runner.mock.calls).toStrictEqual([
        ['export_text', { ...text, ...flags }],
        ['export_text_as_format', { ...formatted, ...flags }],
        ['export_tables_to_csv', { ...tables, ...flags }],
      ])
    }
  )

  it('inspects signatures with only the requested document ID', async () => {
    const result = {
      status: 'checked',
      signatures: [
        {
          integrity: 'valid',
          coverage: 'earlierRevision',
          certificate: 'expired',
          trust: 'untrusted',
        },
      ],
    }
    const runner = vi.fn(async () => result)
    const client = createPdfApiClient(runner as ApiCommandRunner)
    await expect(client.inspectPdfSignatures({ docId: 'doc-1' })).resolves.toEqual(result)
    expect(runner).toHaveBeenCalledExactlyOnceWith('inspect_pdf_signatures', { docId: 'doc-1' })
  })

  it('passes searchable PDF/A opt-in only when requested', async () => {
    const result = { status: 'compliant', findings: [], outputPath: 'archive.pdf', pageCount: 2 }
    const runner = vi.fn(async (_command: string, _args: unknown) => result)
    const client = createPdfApiClient(runner as ApiCommandRunner)
    const request = { docId: 'doc-1', outputPath: 'archive.pdf' }
    await client.exportPdfa(request)
    await client.exportPdfa({ ...request, searchable: true })
    expect(runner).toHaveBeenNthCalledWith(1, 'export_pdfa', request)
    expect(runner.mock.calls[0][1]).not.toHaveProperty('searchable')
    expect(runner).toHaveBeenNthCalledWith(2, 'export_pdfa', { ...request, searchable: true })
  })

  it('preserves explicit multilingual archival OCR and keeps legacy requests unchanged', async () => {
    const result = { status: 'compliant', findings: [], outputPath: 'archive.pdf', pageCount: 1 }
    const runner = vi.fn(async () => result)
    const client = createPdfApiClient(runner as ApiCommandRunner)
    const request = { docId: 'doc-1', outputPath: 'archive.pdf', searchable: true } as const
    await client.exportPdfa(request)
    await client.exportPdfa({ ...request, language: 'swe+eng' })
    await client.exportPdfa({ ...request, language: 'eng+swe' })
    expect(runner).toHaveBeenNthCalledWith(1, 'export_pdfa', request)
    expect(runner).toHaveBeenNthCalledWith(2, 'export_pdfa', { ...request, language: 'swe+eng' })
    expect(runner).toHaveBeenNthCalledWith(3, 'export_pdfa', { ...request, language: 'eng+swe' })
  })

  it('passes text-preserving PDF/A opt-in unchanged and omits it by default', async () => {
    const result = { status: 'preserveUnavailable', findings: [], outputPath: null, pageCount: 2 }
    const runner = vi.fn(async (_command: string, _args: unknown) => result)
    const client = createPdfApiClient(runner as ApiCommandRunner)
    const request = { docId: 'doc-1', outputPath: 'archive.pdf' }
    await client.exportPdfa(request)
    await expect(client.exportPdfa({ ...request, preserveText: true })).resolves.toEqual(result)
    expect(runner).toHaveBeenNthCalledWith(1, 'export_pdfa', request)
    expect(runner).toHaveBeenNthCalledWith(2, 'export_pdfa', { ...request, preserveText: true })
  })

  it('routes object edits through the command runner without changing identity or bounds', async () => {
    const runner = vi.fn(async () => undefined) as ApiCommandRunner
    const client = createPdfApiClient(runner)
    const request = {
      docId: 'doc-1',
      pageIndex: 1,
      objectId: 'item-2',
      action: 'transform',
      bounds: { x: 25, y: 30, width: 120, height: 45 },
      outputPath: 'edited.pdf',
    } as const
    await client.editDirectPageObject(request)
    expect(runner).toHaveBeenCalledWith('edit_direct_page_object', request)
  })

  it('passes a batch of direct object edits to the runner and returns its result', async () => {
    const result = { outputPath: 'edited.pdf', supported: true, reason: 'Saved' }
    const runner = vi.fn(async () => result) as ApiCommandRunner
    const client = createPdfApiClient(runner)
    const request = {
      docId: 'doc-1',
      edits: [
        {
          pageIndex: 0,
          objectId: 'item-1',
          action: 'transform',
          bounds: { x: 10, y: 20, width: 100, height: 20 },
        },
        { pageIndex: 1, objectId: 'item-2', action: 'delete' },
        {
          pageIndex: 0,
          objectId: 'item-3',
          action: 'replace',
          searchText: 'Before',
          replacementText: 'After',
        },
      ],
      outputPath: 'edited.pdf',
    } satisfies ApplyDirectObjectEditsRequest
    await expect(client.applyDirectObjectEdits(request)).resolves.toEqual(result)
    expect(runner).toHaveBeenCalledWith('apply_direct_object_edits', request)
  })

  it('builds batch command payloads through the shared runner', async () => {
    const runner = vi.fn(async () => undefined) as ApiCommandRunner
    const client = createPdfApiClient(runner)
    const job = {
      id: 'job-1',
      label: 'Optimize invoice packet',
      operation: {
        kind: 'optimize',
        inputPath: '/tmp/input.pdf',
        outputPath: '/tmp/output.pdf',
      },
    } as const

    await client.runBatchJob(job)
    await client.runBatchJob(job, ['/tmp/original.pdf', '/tmp/previous.pdf'])
    await client.runBatchPlan({ name: 'Night queue', jobs: [job] }, { stopOnError: false })

    expect(runner).toHaveBeenNthCalledWith(1, 'run_batch_job', { job })
    expect(runner).toHaveBeenNthCalledWith(2, 'run_batch_job', {
      job,
      protectedPaths: ['/tmp/original.pdf', '/tmp/previous.pdf'],
    })
    expect(runner).toHaveBeenNthCalledWith(3, 'run_batch_plan', {
      plan: { name: 'Night queue', jobs: [job] },
      options: { stopOnError: false },
    })
  })

  it('builds normalized PDF command payloads through the shared runner', async () => {
    const runner = vi.fn(async () => undefined) as ApiCommandRunner
    const client = createPdfApiClient(runner)

    await client.openFile('/tmp/a.pdf')
    await client.searchDocument('d1', 'needle')
    await client.inspectOcrAvailability()
    await client.analyzeOcrPages('d1')
    await client.ocrPageText({
      docId: 'd1',
      pageIndex: 0,
      language: 'eng',
      pageSegmentationMode: 6,
      dpi: 200,
    })
    await client.exportOcrText({
      docId: 'd1',
      pageIndices: null,
      language: 'eng',
      pageSegmentationMode: null,
      dpi: 200,
      outputPath: '/tmp/ocr.txt',
    })
    await client.exportOcrSearchablePdf({
      docId: 'd1',
      pageIndices: [0],
      language: null,
      pageSegmentationMode: null,
      outputPath: null,
    })
    await client.rotatePages({
      docId: 'd1',
      pageIndices: [1],
      degrees: 90,
      outputPath: '/tmp/out.pdf',
    })
    await client.insertPdfPages({
      docId: 'd1',
      sourcePath: '/tmp/source.pdf',
      sourcePageIndices: null,
      afterPageIndex: 1,
      outputPath: '/tmp/inserted.pdf',
    })
    await client.cropPages({
      docId: 'd1',
      pageIndices: [0],
      margins: { top: 12, right: 12, bottom: 12, left: 12 },
      outputPath: '/tmp/cropped.pdf',
    })
    await client.getFormFields('d1')
    await client.saveFilledForm('d1', [{ fieldName: 'name', value: 'Sam' }], '/tmp/filled.pdf')
    await client.flattenPdf({
      docId: 'd1',
      placements: [
        {
          id: 'sig-1',
          pageIndex: 0,
          kind: 'signatureText',
          bounds: { x: 72, y: 96, width: 180, height: 48 },
          text: 'Sam User',
          imageData: null,
          color: '#111111',
          opacity: 1,
        },
      ],
      annotations: [],
      headerFooter: null,
      bates: null,
      outputPath: '/tmp/flattened.pdf',
    })
    await client.applyRedactions({
      docId: 'd1',
      marks: [{ pageIndex: 0, bounds: { x: 72, y: 72, width: 100, height: 20 } }],
      outputPath: '/tmp/redacted.pdf',
    })
    await client.searchRedactionTargets({
      docId: 'd1',
      kind: 'email',
      pattern: '',
      caseSensitive: false,
    })
    await client.updateDocumentMetadata({
      docId: 'd1',
      updates: { title: 'Updated' },
      outputPath: '/tmp/metadata.pdf',
    })
    await client.exportPagesAsImageBatch({
      docId: 'd1',
      pageIndices: [0, 2],
      format: 'png',
      dpi: 144,
      outputDir: '/tmp/pages',
      filePrefix: 'quarterly',
    })
    await client.exportTablesToCsv({
      docId: 'd1',
      pageIndices: null,
      outputPath: '/tmp/tables.csv',
    })
    await client.convertImagesToPdf({
      inputPaths: ['/tmp/a.png', '/tmp/b.jpg'],
      outputPath: '/tmp/images.pdf',
    })
    await client.convertTextFileToPdf({
      inputPath: '/tmp/source.md',
      inputFormat: 'markdown',
      outputPath: '/tmp/source.pdf',
    })
    await client.optimizePdfLossless({
      docId: 'd1',
      outputPath: '/tmp/optimized.pdf',
    })
    await client.exportPdfToDocx({
      docId: 'd1',
      outputPath: '/tmp/source.docx',
    })
    await client.applyDirectContentEdits({
      docId: 'd1',
      additions: [
        {
          kind: 'textBox',
          pageIndex: 0,
          bounds: { x: 72, y: 72, width: 180, height: 40 },
          text: 'Sprint 8 note',
          style: { fontSize: 14, color: '#111111' },
        },
        {
          kind: 'image',
          pageIndex: 0,
          bounds: { x: 72, y: 170, width: 64, height: 64 },
          imageData: 'data:image/png;base64,abc123',
          imagePath: null,
          altText: 'sample',
        },
        {
          kind: 'link',
          pageIndex: 0,
          bounds: { x: 72, y: 120, width: 180, height: 24 },
          url: 'https://example.com',
        },
      ],
      linkDeletions: [],
      outputPath: '/tmp/direct-edit.pdf',
    })
    await client.replaceDirectText({
      docId: 'd1',
      pageIndex: 0,
      bounds: null,
      searchText: 'old',
      replacementText: 'new',
      outputPath: '/tmp/replaced.pdf',
    })
    await client.inspectDirectPageObjects({
      docId: 'd1',
      pageIndex: 0,
    })
    await client.inspectPdfAccessibility('d1')
    await client.inspectPdfTagTree('d1')
    await client.inspectPageBoxes({
      docId: 'd1',
      pageIndex: 0,
    })
    await client.measurePdfGeometry({
      kind: 'distance',
      points: [
        { x: 0, y: 0 },
        { x: 72, y: 0 },
      ],
    })
    await client.comparePdfs({
      leftPath: '/tmp/left.pdf',
      rightPath: '/tmp/right.pdf',
      dpi: 96,
    })

    expect(runner).toHaveBeenNthCalledWith(1, 'open_file', {
      path: '/tmp/a.pdf',
      password: null,
    })
    expect(runner).toHaveBeenNthCalledWith(2, 'search_document', {
      docId: 'd1',
      query: 'needle',
      caseSensitive: false,
    })
    expect(runner).toHaveBeenNthCalledWith(3, 'inspect_ocr_availability', undefined)
    expect(runner).toHaveBeenNthCalledWith(4, 'analyze_ocr_pages', {
      docId: 'd1',
      minTextChars: null,
    })
    expect(runner).toHaveBeenNthCalledWith(5, 'ocr_page_text', {
      docId: 'd1',
      pageIndex: 0,
      language: 'eng',
      pageSegmentationMode: 6,
      dpi: 200,
    })
    expect(runner).toHaveBeenNthCalledWith(6, 'export_ocr_text', {
      docId: 'd1',
      pageIndices: null,
      language: 'eng',
      pageSegmentationMode: null,
      dpi: 200,
      outputPath: '/tmp/ocr.txt',
    })
    expect(runner).toHaveBeenNthCalledWith(7, 'export_ocr_searchable_pdf', {
      docId: 'd1',
      pageIndices: [0],
      language: null,
      pageSegmentationMode: null,
      outputPath: null,
    })
    expect(runner).toHaveBeenNthCalledWith(8, 'rotate_pages', {
      docId: 'd1',
      pageIndices: [1],
      degrees: 90,
      outputPath: '/tmp/out.pdf',
    })
    expect(runner).toHaveBeenNthCalledWith(9, 'insert_pdf_pages', {
      docId: 'd1',
      sourcePath: '/tmp/source.pdf',
      sourcePageIndices: null,
      afterPageIndex: 1,
      outputPath: '/tmp/inserted.pdf',
    })
    expect(runner).toHaveBeenNthCalledWith(10, 'crop_pages', {
      docId: 'd1',
      pageIndices: [0],
      margins: { top: 12, right: 12, bottom: 12, left: 12 },
      outputPath: '/tmp/cropped.pdf',
    })
    expect(runner).toHaveBeenNthCalledWith(11, 'get_form_fields', {
      docId: 'd1',
    })
    expect(runner).toHaveBeenNthCalledWith(12, 'save_filled_form', {
      docId: 'd1',
      values: [{ fieldName: 'name', value: 'Sam' }],
      outputPath: '/tmp/filled.pdf',
    })
    expect(runner).toHaveBeenNthCalledWith(13, 'flatten_pdf', {
      docId: 'd1',
      placements: [
        {
          id: 'sig-1',
          pageIndex: 0,
          kind: 'signatureText',
          bounds: { x: 72, y: 96, width: 180, height: 48 },
          text: 'Sam User',
          imageData: null,
          color: '#111111',
          opacity: 1,
        },
      ],
      annotations: [],
      headerFooter: null,
      bates: null,
      outputPath: '/tmp/flattened.pdf',
    })
    expect(runner).toHaveBeenNthCalledWith(14, 'apply_redactions', {
      docId: 'd1',
      marks: [{ pageIndex: 0, bounds: { x: 72, y: 72, width: 100, height: 20 } }],
      outputPath: '/tmp/redacted.pdf',
    })
    expect(runner).toHaveBeenNthCalledWith(15, 'search_redaction_targets', {
      docId: 'd1',
      kind: 'email',
      pattern: '',
      caseSensitive: false,
    })
    expect(runner).toHaveBeenNthCalledWith(16, 'update_document_metadata', {
      docId: 'd1',
      updates: { title: 'Updated' },
      outputPath: '/tmp/metadata.pdf',
    })
    expect(runner).toHaveBeenNthCalledWith(17, 'export_pages_as_image_batch', {
      docId: 'd1',
      pageIndices: [0, 2],
      format: 'png',
      dpi: 144,
      outputDir: '/tmp/pages',
      filePrefix: 'quarterly',
    })
    expect(runner).toHaveBeenNthCalledWith(18, 'export_tables_to_csv', {
      docId: 'd1',
      pageIndices: null,
      outputPath: '/tmp/tables.csv',
    })
    expect(runner).toHaveBeenNthCalledWith(19, 'convert_images_to_pdf', {
      inputPaths: ['/tmp/a.png', '/tmp/b.jpg'],
      outputPath: '/tmp/images.pdf',
    })
    expect(runner).toHaveBeenNthCalledWith(20, 'convert_text_file_to_pdf', {
      inputPath: '/tmp/source.md',
      inputFormat: 'markdown',
      outputPath: '/tmp/source.pdf',
    })
    expect(runner).toHaveBeenNthCalledWith(21, 'optimize_pdf_lossless', {
      docId: 'd1',
      outputPath: '/tmp/optimized.pdf',
    })
    expect(runner).toHaveBeenNthCalledWith(22, 'export_pdf_to_docx', {
      docId: 'd1',
      outputPath: '/tmp/source.docx',
    })
    expect(runner).toHaveBeenNthCalledWith(23, 'apply_direct_content_edits', {
      docId: 'd1',
      additions: [
        {
          kind: 'textBox',
          pageIndex: 0,
          bounds: { x: 72, y: 72, width: 180, height: 40 },
          text: 'Sprint 8 note',
          style: { fontSize: 14, color: '#111111' },
        },
        {
          kind: 'image',
          pageIndex: 0,
          bounds: { x: 72, y: 170, width: 64, height: 64 },
          imageData: 'data:image/png;base64,abc123',
          imagePath: null,
          altText: 'sample',
        },
        {
          kind: 'link',
          pageIndex: 0,
          bounds: { x: 72, y: 120, width: 180, height: 24 },
          url: 'https://example.com',
        },
      ],
      linkDeletions: [],
      outputPath: '/tmp/direct-edit.pdf',
    })
    expect(runner).toHaveBeenNthCalledWith(24, 'replace_direct_text', {
      docId: 'd1',
      pageIndex: 0,
      bounds: null,
      searchText: 'old',
      replacementText: 'new',
      outputPath: '/tmp/replaced.pdf',
    })
    expect(runner).toHaveBeenNthCalledWith(25, 'inspect_direct_page_objects', {
      docId: 'd1',
      pageIndex: 0,
    })
    expect(runner).toHaveBeenNthCalledWith(26, 'inspect_pdf_accessibility', {
      docId: 'd1',
    })
    expect(runner).toHaveBeenNthCalledWith(27, 'inspect_pdf_tag_tree', {
      docId: 'd1',
    })
    expect(runner).toHaveBeenNthCalledWith(28, 'inspect_page_boxes', {
      docId: 'd1',
      pageIndex: 0,
    })
    expect(runner).toHaveBeenNthCalledWith(29, 'measure_pdf_geometry', {
      kind: 'distance',
      points: [
        { x: 0, y: 0 },
        { x: 72, y: 0 },
      ],
    })
    expect(runner).toHaveBeenNthCalledWith(30, 'compare_pdfs', {
      leftPath: '/tmp/left.pdf',
      rightPath: '/tmp/right.pdf',
      dpi: 96,
    })
  })
})

it('preserves the default searchable OCR request and forwards an explicit mixed-page opt-in', async () => {
  const runner = vi.fn(async (_command: string, _args: unknown) => ({
    supported: true,
    outputPath: 'copy.pdf',
    reason: '',
  }))
  const client = createPdfApiClient(runner as ApiCommandRunner)
  const request = {
    docId: 'document',
    pageIndices: null,
    language: 'eng',
    pageSegmentationMode: null,
    outputPath: 'copy.pdf',
  }
  await client.exportOcrSearchablePdf(request)
  await client.exportOcrSearchablePdf({ ...request, mixedPages: true })
  expect(runner).toHaveBeenNthCalledWith(1, 'export_ocr_searchable_pdf', request)
  expect(runner).toHaveBeenNthCalledWith(2, 'export_ocr_searchable_pdf', {
    ...request,
    mixedPages: true,
  })
  expect(runner.mock.calls[0][1]).not.toHaveProperty('mixedPages')
})

it('forwards a replacement font and does not add one to legacy ASCII requests', async () => {
  const runner = vi.fn(async (_command: string, _args: unknown) => ({
    supported: true,
    outputPath: 'copy.pdf',
    reason: '',
  }))
  const client = createPdfApiClient(runner as ApiCommandRunner)
  const direct = {
    docId: 'document',
    pageIndex: 0,
    bounds: null,
    searchText: 'Before',
    replacementText: 'After',
    outputPath: 'copy.pdf',
  }
  await client.replaceDirectText(direct)
  await client.replaceDirectText({ ...direct, replacementText: 'Café', fontPath: 'Selected.ttf' })
  const edit = {
    pageIndex: 0,
    objectId: 'text-1',
    action: 'replace' as const,
    searchText: 'Before',
    replacementText: 'Café',
    fontPath: 'Selected.ttf',
  }
  await client.applyDirectObjectEdits({ docId: 'document', edits: [edit], outputPath: 'copy.pdf' })
  expect(runner.mock.calls[0][1]).not.toHaveProperty('fontPath')
  expect(runner).toHaveBeenNthCalledWith(2, 'replace_direct_text', {
    ...direct,
    replacementText: 'Café',
    fontPath: 'Selected.ttf',
  })
  expect(runner).toHaveBeenNthCalledWith(3, 'apply_direct_object_edits', {
    docId: 'document',
    edits: [edit],
    outputPath: 'copy.pdf',
  })
})
