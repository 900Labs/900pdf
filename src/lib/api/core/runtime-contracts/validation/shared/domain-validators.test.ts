import { describe, expect, it } from 'vitest'
import {
  isAnnotation,
  isAnnotationBounds,
  isArrayOfBookmarks,
  isArrayOfPageRanges,
  isDocumentInfo,
  isOutlineEntry,
  isPageTextLayer,
  isPdfFormFieldWidget,
  isPdfFileConversionResult,
  isPdfImageBatchExportResult,
  isPdfOptimizationResult,
  isPdfTableCsvExportResult,
  isPdfTablePreview,
  isPdfDocxExportResult,
  isRecentFile,
  isSearchResult,
  isStringRecord,
} from './domain-validators.js'

describe('api/runtime-contracts/validation/shared/domain-validators', () => {
  it('validates basic DTO shapes', () => {
    expect(isStringRecord({ en: 'Hello', fr: 'Bonjour' })).toBe(true)
    expect(isStringRecord({ en: 'Hello', count: 2 })).toBe(false)

    expect(isAnnotationBounds({ x: 1, y: 2, width: 3, height: 4 })).toBe(true)
    expect(isAnnotationBounds({ x: 1, y: 2, width: 3 })).toBe(false)

    expect(
      isDocumentInfo({
        docId: 'd1',
        pageCount: 10,
        title: 'Doc',
        author: 'Author',
        fileName: 'doc.pdf',
        fileSize: 1024,
        hasForms: false,
        hasDigitalSignatures: false,
        isEncrypted: false,
        pdfVersion: '1.7',
      })
    ).toBe(true)
    expect(isRecentFile({ path: '/tmp/a.pdf', title: 'A', lastOpened: 'now', pageCount: 2 })).toBe(
      true
    )
  })

  it('requires an explicit boolean signed-document marker', () => {
    const doc = {
      docId: 'd1',
      pageCount: 1,
      title: '',
      author: '',
      fileName: 'a.pdf',
      fileSize: 1,
      hasForms: false,
      isEncrypted: false,
      pdfVersion: '1.7',
    }
    expect(isDocumentInfo(doc)).toBe(false)
    expect(isDocumentInfo({ ...doc, hasDigitalSignatures: 'false' })).toBe(false)
    expect(isDocumentInfo({ ...doc, hasDigitalSignatures: false })).toBe(true)
    expect(isDocumentInfo({ ...doc, hasDigitalSignatures: true })).toBe(true)
  })

  it('validates recursive and array contracts', () => {
    expect(
      isOutlineEntry({
        title: 'Root',
        pageIndex: 0,
        level: 0,
        children: [{ title: 'Child', pageIndex: 1, level: 1, children: [] }],
      })
    ).toBe(true)
    expect(isArrayOfPageRanges([{ start: 1, end: 2 }])).toBe(true)
    expect(
      isArrayOfBookmarks([{ id: 'b1', docId: 'd1', pageIndex: 0, label: 'A', createdAt: 'now' }])
    ).toBe(true)
  })

  it('validates nested response entities', () => {
    expect(
      isAnnotation({
        id: 'a1',
        docId: 'd1',
        pageIndex: 0,
        annotationType: 'Highlight',
        status: 'open',
        color: '#ff0',
        content: null,
        bounds: { x: 1, y: 2, width: 10, height: 10 },
        replies: [
          {
            id: 'r1',
            annotationId: 'a1',
            author: 'Reviewer',
            content: 'Check this',
            createdAt: 'now',
          },
        ],
        createdAt: 'now',
        updatedAt: 'now',
      })
    ).toBe(true)

    expect(
      isSearchResult({
        pageIndex: 0,
        text: 'needle',
        bounds: [{ x: 1, y: 1, width: 3, height: 4 }],
      })
    ).toBe(true)
  })

  it('validates conversion and optimization response DTOs', () => {
    expect(
      isPdfImageBatchExportResult({
        outputDir: '/tmp/pages',
        files: ['/tmp/pages/page_001.png'],
        pageCount: 1,
        format: 'png',
        dpi: 144,
      })
    ).toBe(true)
    expect(isPdfImageBatchExportResult({ outputDir: '/tmp/pages', files: [12] })).toBe(false)

    expect(
      isPdfTableCsvExportResult({
        outputPath: '/tmp/tables.csv',
        pageCount: 2,
        tableCount: 1,
        rowCount: 3,
        pagesWithoutTables: [6],
        bestEffort: true,
        heuristic: 'delimiter-based rows',
      })
    ).toBe(true)

    expect(
      isPdfFileConversionResult({
        outputPath: '/tmp/out.pdf',
        pageCount: 1,
        sourceCount: 1,
        warnings: ['Converted as plain text.'],
      })
    ).toBe(true)

    expect(
      isPdfOptimizationResult({
        outputPath: '/tmp/optimized.pdf',
        quality: 'lossless',
        beforeBytes: 2000,
        afterBytes: 1800,
        bytesSaved: 200,
        supported: true,
        warnings: [],
      })
    ).toBe(true)

    expect(
      isPdfDocxExportResult({
        outputPath: null,
        supported: false,
        reason: 'No selectable text.',
        pageCount: 2,
        pagesWithoutText: 2,
        pictureCount: 0,
        ocrPageCount: 0,
      })
    ).toBe(true)
    expect(
      isPdfDocxExportResult({
        supported: false,
        reason: 'Missing explicit output path boundary.',
      })
    ).toBe(false)
  })
})

it('validates whether a form widget was clipped by the page crop', () => {
  const widget = {
    pageIndex: 0,
    rect: { left: 0, bottom: 20, right: 40, top: 50 },
    exportValue: null,
  }
  expect(isPdfFormFieldWidget({ ...widget, clipped: true })).toBe(true)
  expect(isPdfFormFieldWidget({ ...widget, clipped: false })).toBe(true)
  expect(isPdfFormFieldWidget({ ...widget, clipped: 'false' })).toBe(false)
})

it('accepts quarter-turns only for text and form orientation', () => {
  for (const rotation of [0, 90, 180, 270, -90, 45, 360, '90', null]) {
    const valid = [0, 90, 180, 270].some(angle => angle === rotation)
    expect(isPageTextLayer({ pageIndex: 0, spans: [], rotation })).toBe(valid)
    expect(
      isPdfFormFieldWidget({
        pageIndex: 0,
        rect: { left: 10, bottom: 20, right: 40, top: 50 },
        exportValue: null,
        rotation,
      })
    ).toBe(valid)
  }
})

it('validates DOCX results and rejects contradictory or malformed outputs', () => {
  const mixed = {
    supported: true,
    outputPath: 'result.DOCX',
    reason: '',
    pageCount: 3,
    pagesWithoutText: 1,
    pictureCount: 0,
    ocrPageCount: 0,
  }
  expect(isPdfDocxExportResult(mixed)).toBe(true)
  expect(isPdfDocxExportResult({ ...mixed, pictureCount: 4 })).toBe(true)
  for (const pictureCount of [
    -1,
    0.5,
    Number.MAX_SAFE_INTEGER + 1,
    NaN,
    Infinity,
    '2',
    null,
    undefined,
  ]) {
    expect(isPdfDocxExportResult({ ...mixed, pictureCount })).toBe(false)
  }
  const { pictureCount: _pictureCount, ...withoutPictureCount } = mixed
  expect(isPdfDocxExportResult(withoutPictureCount)).toBe(false)
  expect(
    isPdfDocxExportResult({ ...mixed, supported: false, outputPath: null, pictureCount: 1 })
  ).toBe(false)
  expect(isPdfDocxExportResult({ ...mixed, outputPath: 'result.docx.pdf' })).toBe(false)
  expect(isPdfDocxExportResult({ ...mixed, outputPath: null })).toBe(false)
  expect(isPdfDocxExportResult({ ...mixed, pagesWithoutText: 3 })).toBe(false)
  expect(isPdfDocxExportResult({ ...mixed, pagesWithoutText: 4 })).toBe(false)
  expect(isPdfDocxExportResult({ ...mixed, pagesWithoutText: -1 })).toBe(false)
  expect(isPdfDocxExportResult({ ...mixed, pageCount: 1.5 })).toBe(false)
  expect(isPdfDocxExportResult({ ...mixed, pageCount: Number.MAX_SAFE_INTEGER + 1 })).toBe(false)
  expect(isPdfDocxExportResult({ ...mixed, supported: false })).toBe(false)
  expect(isPdfDocxExportResult({ ...mixed, supported: false, outputPath: null })).toBe(true)
})

it('counts only recognized Word export pages that have text', () => {
  const base = {
    outputPath: 'result.docx',
    supported: true,
    reason: '',
    pageCount: 3,
    pagesWithoutText: 1,
    pictureCount: 0,
  }
  expect(isPdfDocxExportResult(base)).toBe(false)
  for (const ocrPageCount of [0, 1, 2]) {
    expect(isPdfDocxExportResult({ ...base, ocrPageCount })).toBe(true)
  }
  for (const ocrPageCount of [-1, 3, 0.5, '1', null, NaN, Number.MAX_SAFE_INTEGER + 1]) {
    expect(isPdfDocxExportResult({ ...base, ocrPageCount })).toBe(false)
  }
  const unsupported = { ...base, supported: false, outputPath: null, reason: 'Unsupported scan.' }
  expect(isPdfDocxExportResult({ ...unsupported, ocrPageCount: 0 })).toBe(true)
  expect(isPdfDocxExportResult({ ...unsupported, ocrPageCount: 1 })).toBe(false)
})

it('requires valid original page numbers without tables in a CSV result', () => {
  const base = {
    outputPath: 'tables.csv',
    pageCount: 3,
    tableCount: 1,
    rowCount: 4,
    bestEffort: true,
    heuristic: 'aligned table rows',
  }
  expect(isPdfTableCsvExportResult(base)).toBe(false)
  expect(isPdfTableCsvExportResult({ ...base, tableCount: 3, pagesWithoutTables: [] })).toBe(true)
  expect(isPdfTableCsvExportResult({ ...base, pagesWithoutTables: [6, 10] })).toBe(true)
  for (const pagesWithoutTables of [
    null,
    '1,2',
    {},
    [0],
    [-1],
    [1.5],
    [NaN],
    [Infinity],
    [Number.MAX_SAFE_INTEGER + 1],
    ['2'],
    Array(1),
    [2, 2],
    [4, 2],
    [1, 2, 3, 4],
  ]) {
    expect(isPdfTableCsvExportResult({ ...base, pagesWithoutTables })).toBe(false)
  }
  for (const counts of [{ pageCount: -1 }, { tableCount: 1.5 }, { rowCount: -1 }]) {
    expect(isPdfTableCsvExportResult({ ...base, ...counts, pagesWithoutTables: [6, 10] })).toBe(
      false
    )
  }
})

it('requires CSV page, table and row counts to agree', () => {
  const result = {
    outputPath: 'tables.csv',
    pageCount: 3,
    pagesWithoutTables: [6],
    tableCount: 2,
    rowCount: 4,
    bestEffort: true,
    heuristic: 'aligned table rows',
  }
  expect(isPdfTableCsvExportResult(result)).toBe(true)
  expect(isPdfTableCsvExportResult({ ...result, tableCount: 4 })).toBe(true)
  expect(isPdfTableCsvExportResult({ ...result, tableCount: 1 })).toBe(false)
  expect(isPdfTableCsvExportResult({ ...result, rowCount: 1 })).toBe(false)
  expect(isPdfTableCsvExportResult({ ...result, tableCount: 0, rowCount: 0 })).toBe(false)

  const empty = { ...result, pagesWithoutTables: [6, 10, 12], tableCount: 0, rowCount: 0 }
  expect(isPdfTableCsvExportResult(empty)).toBe(true)
  expect(isPdfTableCsvExportResult({ ...empty, rowCount: 1 })).toBe(false)
  expect(isPdfTableCsvExportResult({ ...empty, tableCount: 1, rowCount: 1 })).toBe(false)
})

describe('reviewed table previews', () => {
  const sourceRevision = '00000000-0000-4000-8000-000000000003'
  const first = { page: 1, table: 1, row: 1, cells: ['Item', 'Count'], uncertain: [false, true] }

  it('requires ordered, complete page coverage and contiguous table and row numbers', () => {
    const next = { ...first, row: 2, cells: ['Cup', '4', ''], uncertain: [false, false, false] }
    const anotherTable = { ...first, table: 2 }
    const anotherPage = { ...first, page: 3 }
    const preview = {
      sourceRevision,
      pageCount: 3,
      rows: [first, next, anotherTable, anotherPage],
      pagesWithoutTables: [2],
    }

    expect(isPdfTablePreview(preview)).toBe(true)
    expect(
      isPdfTablePreview({ sourceRevision, pageCount: 3, rows: [], pagesWithoutTables: [1, 2, 3] })
    ).toBe(true)

    for (const invalid of [
      { ...preview, rows: [first, anotherPage, next] },
      { ...preview, rows: [first, { ...next, row: 3 }, anotherPage] },
      { ...preview, rows: [first, { ...anotherTable, table: 3 }, anotherPage] },
      { ...preview, rows: [first, { ...anotherPage, table: 2 }] },
      { ...preview, rows: [first, { ...anotherPage, row: 2 }] },
      { ...preview, pagesWithoutTables: [1, 2] },
      { ...preview, pagesWithoutTables: [] },
      { ...preview, rows: [first], pagesWithoutTables: [3, 2] },
      { ...preview, rows: [first], pagesWithoutTables: [2, 2] },
      { ...preview, rows: [first], pagesWithoutTables: [2, 4] },
      { ...preview, pageCount: 0 },
      { ...preview, extras: true },
    ]) {
      expect(isPdfTablePreview(invalid)).toBe(false)
    }
  })

  it('requires bounded cells and a boolean uncertainty flag for each cell', () => {
    const preview = { sourceRevision, pageCount: 1, rows: [first], pagesWithoutTables: [] }
    const cells = Array.from({ length: 128 }, () => '')
    const uncertain = cells.map(() => false)
    expect(isPdfTablePreview({ ...preview, rows: [{ ...first, cells, uncertain }] })).toBe(true)

    for (const row of [
      { ...first, cells: ['Item'], uncertain: [true] },
      { ...first, cells: [...cells, ''], uncertain: [...uncertain, false] },
      { ...first, cells: Array(2) },
      { ...first, uncertain: Array(2) },
      { ...first, uncertain: [false] },
      { ...first, uncertain: [false, 0] },
      { ...first, page: 0 },
      { ...first, debug: true },
    ]) {
      expect(isPdfTablePreview({ ...preview, rows: [row] })).toBe(false)
    }
    expect(isPdfTablePreview({ ...preview, rows: Array(1) })).toBe(false)
  })

  it('enforces preview size limits in UTF-8 bytes, pages and rows', () => {
    const preview = { sourceRevision, pageCount: 1, rows: [first], pagesWithoutTables: [] }
    const cell = 'å'.repeat(2048)
    const largeRow = { ...first, cells: [cell, cell] }
    expect(isPdfTablePreview({ ...preview, rows: [largeRow] })).toBe(true)
    expect(isPdfTablePreview({ ...preview, rows: [{ ...first, cells: [cell + 'å', ''] }] })).toBe(
      false
    )

    const rows = Array.from({ length: 256 }, (_, index) => ({ ...largeRow, row: index + 1 }))
    expect(isPdfTablePreview({ ...preview, rows })).toBe(true)
    expect(isPdfTablePreview({ ...preview, rows: [...rows, { ...first, row: 257 }] })).toBe(false)

    const manyRows = Array.from({ length: 5000 }, (_, index) => ({ ...first, row: index + 1 }))
    expect(isPdfTablePreview({ ...preview, rows: manyRows })).toBe(true)
    expect(isPdfTablePreview({ ...preview, rows: [...manyRows, { ...first, row: 5001 }] })).toBe(
      false
    )

    const missing = Array.from({ length: 1000 }, (_, index) => index + 1)
    expect(
      isPdfTablePreview({ sourceRevision, pageCount: 1000, rows: [], pagesWithoutTables: missing })
    ).toBe(true)
    expect(
      isPdfTablePreview({
        sourceRevision,
        pageCount: 1001,
        rows: [],
        pagesWithoutTables: [...missing, 1001],
      })
    ).toBe(false)
  })
})
