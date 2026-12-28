import { describe, expect, it } from 'vitest'
import { MAX_PDF_DIRECT_OBJECT_EDITS } from '$lib/api/pdf/index.js'
import {
  assertRequestContract,
  assertResponseContract,
  createRequestEnvelope,
  createResponseEnvelope,
} from '../../protocol/envelope.js'
import { PDF_COMMAND_SCHEMAS } from './pdf.js'

const documentInfo = {
  docId: 'doc-1',
  pageCount: 3,
  title: 'Guide',
  author: '900 Labs',
  fileName: 'guide.pdf',
  fileSize: 1024,
  hasForms: false,
  hasDigitalSignatures: false,
  isEncrypted: false,
  pdfVersion: '1.7',
} as const

const formField = {
  name: 'applicant.name',
  label: 'Applicant name',
  fieldType: 'text',
  value: 'Sam',
  readOnly: false,
  required: true,
  multiline: false,
  maxLength: 40,
  options: [],
  widgets: [
    {
      pageIndex: 0,
      rect: { left: 72, bottom: 650, right: 260, top: 674 },
      exportValue: null,
    },
  ],
} as const

describe('PDF command schemas', () => {
  it('validates open and render command contracts', () => {
    expect(PDF_COMMAND_SCHEMAS.open_file.args({ path: '/tmp/guide.pdf', password: null })).toBe(
      true
    )
    expect(PDF_COMMAND_SCHEMAS.open_file.args({ path: '/tmp/guide.pdf' })).toBe(false)
    expect(PDF_COMMAND_SCHEMAS.open_file.result(documentInfo)).toBe(true)
    expect(PDF_COMMAND_SCHEMAS.save_file.result('saved-id')).toBe(true)
    expect(PDF_COMMAND_SCHEMAS.save_file.result(undefined)).toBe(false)
    expect(
      PDF_COMMAND_SCHEMAS.render_page.result({ data: 'base64', width: 100, height: 200 })
    ).toBe(true)
  })

  it('validates accessibility, tag tree, page box, and measurement contracts', () => {
    const tagTree = {
      isTagged: true,
      hasStructTreeRoot: true,
      root: {
        role: 'Document',
        title: null,
        altText: null,
        actualText: null,
        pageIndex: null,
        childCount: 1,
        children: [
          {
            role: 'P',
            title: null,
            altText: null,
            actualText: 'Intro',
            pageIndex: 0,
            childCount: 0,
            children: [],
          },
        ],
      },
      warnings: [],
    }

    expect(PDF_COMMAND_SCHEMAS.inspect_pdf_accessibility.args({ docId: 'doc-1' })).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.inspect_pdf_accessibility.result({
        docId: 'doc-1',
        pageCount: 1,
        isTagged: true,
        hasLanguage: true,
        hasTitle: true,
        outlineItemCount: 1,
        linkAnnotationCount: 1,
        imageObjectCount: 1,
        imagesWithAltTextCount: 1,
        pages: [
          {
            pageIndex: 0,
            width: 612,
            height: 792,
            textObjectCount: 4,
            imageObjectCount: 1,
            imagesWithAltTextCount: 1,
            linkAnnotationCount: 1,
            hasCropBox: true,
            hasBleedBox: false,
            hasTrimBox: false,
            hasArtBox: false,
            warnings: [],
          },
        ],
        issues: [
          {
            severity: 'info',
            category: 'navigation',
            message: 'No document outline entries were found.',
            pageIndex: null,
            objectKind: null,
          },
        ],
        tagTree,
        warnings: [],
      })
    ).toBe(true)
    expect(PDF_COMMAND_SCHEMAS.inspect_pdf_tag_tree.result(tagTree)).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.inspect_page_boxes.result({
        pageIndex: 0,
        rotation: 0,
        mediaBox: { name: 'mediaBox', x: 0, y: 0, width: 612, height: 792, inherited: false },
        cropBox: null,
        bleedBox: null,
        trimBox: null,
        artBox: null,
        warnings: ['CropBox is not set; viewers will fall back to MediaBox.'],
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.measure_pdf_geometry.args({
        kind: 'distance',
        points: [
          { x: 0, y: 0 },
          { x: 72, y: 0 },
        ],
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.measure_pdf_geometry.result({
        kind: 'distance',
        pointCount: 2,
        distancePoints: 72,
        distanceInches: 1,
        distanceMillimeters: 25.4,
        areaSquarePoints: null,
        areaSquareInches: null,
        areaSquareMillimeters: null,
        perimeterPoints: null,
        perimeterInches: null,
        perimeterMillimeters: null,
      })
    ).toBe(true)
  })

  it('validates edit and export command contracts', () => {
    expect(
      PDF_COMMAND_SCHEMAS.rotate_pages.args({
        docId: 'doc-1',
        pageIndices: [0, 1],
        degrees: 90,
        outputPath: '/tmp/out.pdf',
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.rotate_pages.args({
        docId: 'doc-1',
        pageIndices: [0, 1],
        degrees: 45,
        outputPath: '/tmp/out.pdf',
      })
    ).toBe(false)
    expect(
      PDF_COMMAND_SCHEMAS.export_page_as_image.args({
        docId: 'doc-1',
        pageIndex: 0,
        format: 'jpeg',
        dpi: 144,
        outputPath: '/tmp/page.jpg',
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.export_pages_as_image_batch.args({
        docId: 'doc-1',
        pageIndices: [0, 2],
        format: 'png',
        dpi: 144,
        outputDir: '/tmp/pages',
        filePrefix: null,
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.export_pages_as_image_batch.result({
        outputDir: '/tmp/pages',
        files: ['/tmp/pages/report_page_001.png'],
        pageCount: 1,
        format: 'png',
        dpi: 144,
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.export_tables_to_csv.args({
        docId: 'doc-1',
        pageIndices: null,
        outputPath: '/tmp/tables.csv',
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.export_tables_to_csv.result({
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
      PDF_COMMAND_SCHEMAS.convert_images_to_pdf.args({
        inputPaths: ['/tmp/a.png', '/tmp/b.jpg'],
        outputPath: '/tmp/images.pdf',
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.convert_text_file_to_pdf.args({
        inputPath: '/tmp/source.html',
        inputFormat: 'html',
        outputPath: '/tmp/source.pdf',
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.convert_text_file_to_pdf.args({
        inputPath: '/tmp/source.docx',
        inputFormat: 'docx',
        outputPath: '/tmp/source.pdf',
      })
    ).toBe(false)
    expect(
      PDF_COMMAND_SCHEMAS.convert_text_file_to_pdf.result({
        outputPath: '/tmp/source.pdf',
        pageCount: 1,
        sourceCount: 1,
        warnings: ['HTML was converted as stripped plain text.'],
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.optimize_pdf_lossless.args({
        docId: 'doc-1',
        outputPath: '/tmp/optimized.pdf',
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.optimize_pdf_lossless.result({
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
      PDF_COMMAND_SCHEMAS.export_pdf_to_docx.result({
        outputPath: null,
        supported: false,
        reason: 'No selectable text.',
        pageCount: 2,
        pagesWithoutText: 2,
        pictureCount: 0,
        ocrPageCount: 0,
      })
    ).toBe(true)
  })

  it('validates page workspace edit command contracts', () => {
    expect(
      PDF_COMMAND_SCHEMAS.extract_pages.args({
        docId: 'doc-1',
        pageIndices: [0, 2],
        outputPath: '/tmp/extract.pdf',
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.insert_blank_pages.args({
        docId: 'doc-1',
        afterPageIndex: null,
        count: 2,
        width: null,
        height: null,
        outputPath: '/tmp/blank.pdf',
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.insert_pdf_pages.args({
        docId: 'doc-1',
        sourcePath: '/tmp/source.pdf',
        sourcePageIndices: null,
        afterPageIndex: 1,
        outputPath: '/tmp/inserted.pdf',
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.replace_pages_from_pdf.args({
        docId: 'doc-1',
        targetPageIndices: [1],
        sourcePath: '/tmp/source.pdf',
        sourcePageIndices: [0],
        outputPath: '/tmp/replaced.pdf',
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.crop_pages.args({
        docId: 'doc-1',
        pageIndices: [0],
        margins: { top: 12, right: 12, bottom: 12, left: 12 },
        outputPath: '/tmp/cropped.pdf',
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.crop_pages.args({
        docId: 'doc-1',
        pageIndices: [0],
        margins: { top: 12, right: 12, bottom: 12 },
        outputPath: '/tmp/cropped.pdf',
      })
    ).toBe(false)
  })

  it('validates direct content edit command contracts', () => {
    const bounds = { x: 72, y: 96, width: 180, height: 48 }

    expect(
      PDF_COMMAND_SCHEMAS.apply_direct_content_edits.args({
        docId: 'doc-1',
        additions: [
          {
            kind: 'textBox',
            pageIndex: 0,
            bounds,
            text: 'Sprint 8 note',
            style: { fontSize: 14, color: '#111111' },
          },
          {
            kind: 'image',
            pageIndex: 0,
            bounds,
            imageData: null,
            imagePath: '/tmp/image.png',
            altText: 'sample',
          },
          {
            kind: 'shape',
            pageIndex: 0,
            bounds,
            shape: 'rectangle',
            strokeColor: '#1d4ed8',
            fillColor: '#dbeafe',
            lineWidth: 2,
          },
          {
            kind: 'link',
            pageIndex: 0,
            bounds,
            url: 'https://example.com',
          },
        ],
        linkDeletions: [{ pageIndex: 0, bounds, url: 'https://example.com' }],
        outputPath: '/tmp/direct.pdf',
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.apply_direct_content_edits.args({
        docId: 'doc-1',
        additions: [
          {
            kind: 'shape',
            pageIndex: 0,
            bounds,
            shape: 'polygon',
            strokeColor: '#1d4ed8',
            fillColor: null,
            lineWidth: 2,
          },
        ],
        linkDeletions: [],
        outputPath: '/tmp/direct.pdf',
      })
    ).toBe(false)
    expect(
      PDF_COMMAND_SCHEMAS.apply_direct_content_edits.result({
        outputPath: '/tmp/direct.pdf',
        addedContentObjectCount: 3,
        addedLinkAnnotationCount: 1,
        deletedLinkAnnotationCount: 0,
        unsupportedDeletionCount: 0,
        warnings: ['Existing stream deletion is unsupported.'],
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.replace_direct_text.result({
        outputPath: null,
        supported: false,
        reason: 'Replacing arbitrary existing PDF text is unsupported.',
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.inspect_direct_page_objects.args({
        docId: 'doc-1',
        pageIndex: 0,
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.inspect_direct_page_objects.result({
        pageIndex: 0,
        pageWidth: 612,
        pageHeight: 792,
        objects: [
          {
            kind: 'text',
            pageIndex: 0,
            bounds,
            label: 'Sprint 8 note',
            fontName: 'F900PDFDirect',
            fontSize: 14,
            color: '#111111',
            target: null,
          },
          {
            kind: 'link',
            pageIndex: 0,
            bounds,
            label: 'link annotation',
            fontName: null,
            fontSize: null,
            color: null,
            target: 'https://example.com',
          },
        ],
        warnings: [],
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.inspect_direct_page_objects.result({
        pageIndex: 0,
        pageWidth: 612,
        pageHeight: 792,
        objects: [{ kind: 'unknown', pageIndex: 0, bounds }],
        warnings: [],
      })
    ).toBe(false)
  })

  it('validates form fill command contracts', () => {
    expect(PDF_COMMAND_SCHEMAS.get_form_fields.args({ docId: 'doc-1' })).toBe(true)
    expect(PDF_COMMAND_SCHEMAS.get_form_fields.result([formField])).toBe(true)
    expect(PDF_COMMAND_SCHEMAS.get_form_fields.result([{ ...formField, widgets: [{}] }])).toBe(
      false
    )

    expect(
      PDF_COMMAND_SCHEMAS.save_filled_form.args({
        docId: 'doc-1',
        values: [{ fieldName: 'applicant.name', value: 'Morgan' }],
        outputPath: '/tmp/filled.pdf',
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.save_filled_form.args({
        docId: 'doc-1',
        values: [{ fieldName: 'applicant.name' }],
        outputPath: '/tmp/filled.pdf',
      })
    ).toBe(false)
    expect(
      PDF_COMMAND_SCHEMAS.save_filled_form.result({ outputPath: '/tmp/filled.pdf', fieldCount: 1 })
    ).toBe(true)
  })

  it('validates protect command contracts', () => {
    expect(
      PDF_COMMAND_SCHEMAS.apply_redactions.args({
        docId: 'doc-1',
        marks: [{ pageIndex: 0, bounds: { x: 72, y: 72, width: 120, height: 24 } }],
        outputPath: '/tmp/redacted.pdf',
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.apply_redactions.result({
        outputPath: '/tmp/redacted.pdf',
        pageCount: 2,
        redactedPageCount: 1,
        redactionCount: 1,
        rasterizedPageCount: 1,
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.search_redaction_targets.args({
        docId: 'doc-1',
        kind: 'email',
        pattern: '',
        caseSensitive: false,
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.search_redaction_targets.result([
        { pageIndex: 0, text: 'user@example.com', bounds: { x: 1, y: 2, width: 3, height: 4 } },
      ])
    ).toBe(true)
    expect(PDF_COMMAND_SCHEMAS.inspect_document_metadata.args({ docId: 'doc-1' })).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.inspect_document_metadata.result({
        title: 'Guide',
        author: null,
        subject: null,
        creator: null,
        producer: null,
        creationDate: null,
        modificationDate: null,
        pageCount: 1,
        fileSizeBytes: 100,
        isEncrypted: false,
        hasForms: false,
        pdfVersion: 'Pdf17',
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.password_protect_pdf.args({
        docId: 'doc-1',
        options: {
          userPassword: null,
          ownerPassword: null,
          allowPrinting: true,
          allowCopying: false,
          allowModification: false,
        },
        outputPath: '/tmp/protected.pdf',
      })
    ).toBe(true)
  })

  it('accepts a mixed batch of object edits and the direct text edit result', () => {
    const schema = PDF_COMMAND_SCHEMAS.apply_direct_object_edits
    const outputPath = 'edited.pdf'
    const edits = [
      {
        action: 'transform',
        pageIndex: 0,
        objectId: 'item-1',
        bounds: { x: 10, y: 20, width: 100, height: 20 },
      },
      { action: 'delete', pageIndex: 1, objectId: 'item-2' },
      {
        action: 'replace',
        pageIndex: 0,
        objectId: 'item-3',
        searchText: 'Before',
        replacementText: 'After',
      },
    ]
    expect(schema.args({ docId: 'doc-1', outputPath, edits })).toBe(true)
    expect(schema.result({ outputPath, supported: true, reason: 'Saved' })).toBe(true)
    expect(schema.result({ outputPath: null, supported: false, reason: 'Refused' })).toBe(true)
  })

  it('rejects invalid object edit variants, duplicate IDs and invalid batch sizes', () => {
    const schema = PDF_COMMAND_SCHEMAS.apply_direct_object_edits
    const target = { docId: 'doc-1', outputPath: 'edited.pdf' }
    const deletion = { action: 'delete', pageIndex: 0, objectId: 'item-1' }
    const bounds = { x: 10, y: 20, width: 100, height: 20 }
    for (const edit of [
      { ...deletion, pageIndex: -1 },
      { ...deletion, pageIndex: 1.5 },
      { ...deletion, pageIndex: 0x1_0000_0000 },
      { ...deletion, objectId: ' ' },
      { ...deletion, bounds },
      { ...deletion, action: 'unsupported' },
      { ...deletion, action: 'transform' },
      { ...deletion, action: 'transform', bounds: { ...bounds, width: 0 } },
      { ...deletion, action: 'transform', bounds: { ...bounds, width: NaN } },
      { ...deletion, action: 'replace', searchText: 'Before' },
      { ...deletion, action: 'replace', searchText: 123, replacementText: 'After' },
    ]) {
      expect(schema.args({ ...target, edits: [edit] })).toBe(false)
    }
    expect(schema.args({ ...target, edits: [deletion, { ...deletion, pageIndex: 1 }] })).toBe(false)
    expect(schema.args({ ...target, edits: [] })).toBe(false)
    expect(schema.args({ ...target, edits: new Array(1) })).toBe(false)
    const fullBatch = Array.from({ length: MAX_PDF_DIRECT_OBJECT_EDITS }, (_, index) => ({
      ...deletion,
      objectId: `item-${index}`,
    }))
    expect(schema.args({ ...target, edits: fullBatch })).toBe(true)
    expect(
      schema.args({ ...target, edits: [...fullBatch, { ...deletion, objectId: 'last' }] })
    ).toBe(false)
  })

  it('checks supported object edits, optional inspection IDs and font paths', () => {
    const target = { docId: 'doc-1', pageIndex: 0, outputPath: 'edited.pdf' }
    const bounds = { x: 10, y: 20, width: 100, height: 20 }
    const edit = PDF_COMMAND_SCHEMAS.edit_direct_page_object
    const move = { ...target, objectId: 'item-1', action: 'transform', bounds }
    expect(edit.args(move)).toBe(true)
    expect(edit.args({ ...move, action: 'delete', bounds: null })).toBe(true)
    expect(edit.args({ ...move, action: 'delete' })).toBe(false)
    expect(edit.args({ ...move, action: 'other' })).toBe(false)
    expect(edit.args({ ...move, objectId: ' ' })).toBe(false)
    expect(edit.args({ ...move, bounds: null })).toBe(false)
    expect(edit.args({ ...move, bounds: { ...bounds, width: NaN } })).toBe(false)
    expect(edit.result({ supported: true, reason: '', outputPath: target.outputPath })).toBe(true)

    for (const value of ['font.ttf', null, 3]) {
      const expected = typeof value !== 'number'
      expect(
        PDF_COMMAND_SCHEMAS.apply_direct_content_edits.args({
          docId: target.docId,
          outputPath: target.outputPath,
          linkDeletions: [],
          additions: [
            {
              kind: 'textBox',
              text: 'Étude',
              pageIndex: 0,
              bounds,
              style: { fontSize: 12, color: '#111111', fontPath: value },
            },
          ],
        })
      ).toBe(expected)
      expect(
        PDF_COMMAND_SCHEMAS.inspect_direct_page_objects.result({
          pageIndex: 0,
          pageWidth: 612,
          pageHeight: 792,
          warnings: [],
          objects: [
            {
              kind: 'shape',
              pageIndex: 0,
              objectId: value,
              bounds,
              label: null,
              fontName: null,
              fontSize: null,
              color: null,
              target: null,
            },
          ],
        })
      ).toBe(expected)
    }
  })

  it('accepts protected copies and requires explicit permission and owner fields', () => {
    const base = { docId: 'doc-1', outputPath: 'copy.pdf' }
    const options = {
      userPassword: crypto.randomUUID(),
      ownerPassword: crypto.randomUUID(),
      allowPrinting: true,
      allowCopying: false,
      allowModification: true,
    }
    const currentOwnerPassword = crypto.randomUUID()
    const protect = PDF_COMMAND_SCHEMAS.password_protect_pdf
    const change = PDF_COMMAND_SCHEMAS.change_pdf_password
    const remove = PDF_COMMAND_SCHEMAS.remove_pdf_password
    expect(protect.args({ ...base, options })).toBe(true)
    expect(protect.args({ ...base, options: { ...options, allowPrinting: 1 } })).toBe(false)
    expect(change.args({ ...base, options, currentOwnerPassword })).toBe(true)
    expect(change.args({ ...base, options })).toBe(false)
    expect(remove.args({ ...base, ownerPassword: currentOwnerPassword })).toBe(true)
    expect(remove.args({ ...base, currentOwnerPassword })).toBe(false)
    for (const schema of [protect, change, remove]) {
      expect(schema.result({ outputPath: base.outputPath, supported: true })).toBe(true)
      expect(schema.result({ outputPath: base.outputPath })).toBe(false)
    }
  })

  it('validates OCR command contracts', () => {
    expect(PDF_COMMAND_SCHEMAS.inspect_ocr_availability.args(undefined)).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.inspect_ocr_availability.result({
        engine: 'tesseract',
        supported: false,
        path: null,
        version: null,
        languages: [],
        reason: 'Tesseract OCR engine was not found on PATH.',
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.analyze_ocr_pages.args({
        docId: 'doc-1',
        minTextChars: 12,
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.analyze_ocr_pages.result({
        pageCount: 2,
        minTextChars: 12,
        scannedPageCount: 1,
        pages: [
          {
            pageIndex: 0,
            textCharCount: 0,
            textWordCount: 0,
            classification: 'imageOnly',
            needsOcr: true,
          },
        ],
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.ocr_page_text.args({
        docId: 'doc-1',
        pageIndex: 0,
        language: 'eng',
        pageSegmentationMode: 6,
        dpi: 200,
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.ocr_page_text.result({
        pageIndex: 0,
        text: 'Hello world',
        words: [
          {
            text: 'Hello',
            left: 10,
            top: 12,
            width: 30,
            height: 9,
            confidence: 92.4,
          },
        ],
        meanConfidence: 92.4,
        language: 'eng',
        pageSegmentationMode: 6,
        dpi: 200,
        warnings: [],
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.export_ocr_text.args({
        docId: 'doc-1',
        pageIndices: null,
        language: null,
        pageSegmentationMode: null,
        dpi: null,
        outputPath: '/tmp/ocr.txt',
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.export_ocr_text.result({
        outputPath: '/tmp/ocr.txt',
        pageCount: 2,
        totalCharCount: 42,
        language: 'eng',
        pageSegmentationMode: null,
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.export_ocr_searchable_pdf.args({
        docId: 'doc-1',
        pageIndices: [0],
        language: null,
        pageSegmentationMode: null,
        outputPath: null,
      })
    ).toBe(true)
    expect(PDF_COMMAND_SCHEMAS.cancel_ocr_searchable_pdf.args({ jobId: 'job-1' })).toBe(true)
    expect(PDF_COMMAND_SCHEMAS.cancel_ocr_searchable_pdf.args({ jobId: 1 })).toBe(false)
    expect(PDF_COMMAND_SCHEMAS.cancel_ocr_searchable_pdf.result(true)).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.export_ocr_searchable_pdf.args({
        docId: 'doc-1',
        pageIndices: null,
        language: null,
        pageSegmentationMode: null,
        outputPath: null,
        jobId: 'job-1',
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.export_ocr_searchable_pdf.result({
        outputPath: null,
        supported: false,
        reason: 'Deferred in this build.',
      })
    ).toBe(true)
  })

  it.each(['tif', 'tiff'])('accepts %s in single, batch and queued exports', format => {
    const page = { docId: 'doc-1', format, dpi: 144 }
    const batch = { pageIndices: [0, 2], format, dpi: 144, outputDir: 'pages', filePrefix: null }
    expect(
      PDF_COMMAND_SCHEMAS.export_page_as_image.args({
        ...page,
        pageIndex: 0,
        outputPath: `page.${format}`,
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.export_pages_as_image_batch.args({ docId: page.docId, ...batch })
    ).toBe(true)
    const operation = { kind: 'exportImages', inputPath: 'input.pdf', ...batch }
    const job = { id: 'photos', label: null, operation }
    expect(PDF_COMMAND_SCHEMAS.run_batch_job.args({ job })).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.run_batch_job.args({
        job: { ...job, operation: { ...operation, format: 'gif' } },
      })
    ).toBe(false)
  })

  it('validates batch command contracts', () => {
    const job = {
      id: 'job-1',
      label: 'Optimize intake packet',
      operation: {
        kind: 'optimize',
        inputPath: '/tmp/input.pdf',
        outputPath: '/tmp/output.pdf',
      },
    }
    const jobResult = {
      id: 'job-1',
      label: 'Optimize intake packet',
      kind: 'optimize',
      status: 'succeeded',
      outputPaths: ['/tmp/output.pdf'],
      message: 'Optimized PDF losslessly',
      warnings: ['Lossless optimization does not downsample images.'],
      startedAt: '2026-07-03T00:00:00Z',
      completedAt: '2026-07-03T00:00:01Z',
      durationMs: 1000,
    }

    expect(PDF_COMMAND_SCHEMAS.run_batch_job.args({ job })).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.run_batch_job.args({ job, protectedPaths: ['/tmp/original.pdf'] })
    ).toBe(true)
    expect(PDF_COMMAND_SCHEMAS.run_batch_job.args({ job, protectedPaths: [42] })).toBe(false)
    expect(PDF_COMMAND_SCHEMAS.run_batch_job.result(jobResult)).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.run_batch_plan.args({
        plan: { name: 'Night queue', jobs: [job] },
        options: { stopOnError: false },
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.run_batch_plan.result({
        name: 'Night queue',
        total: 1,
        succeeded: 1,
        failed: 0,
        skipped: 0,
        outputPaths: ['/tmp/output.pdf'],
        jobs: [jobResult],
      })
    ).toBe(true)
    expect(
      PDF_COMMAND_SCHEMAS.run_batch_job.args({
        job: {
          ...job,
          operation: { kind: 'exportImages', inputPath: '/tmp/input.pdf', outputDir: '/tmp' },
        },
      })
    ).toBe(false)
  })
})

it('accepts only explicit boolean signature-invalidation acknowledgement', () => {
  const save = { docId: 'd1', outputPath: 'copy.pdf' }
  const reorder = { ...save, newOrder: [1, 0] }
  for (const [schema, request] of [
    [PDF_COMMAND_SCHEMAS.save_file, save],
    [PDF_COMMAND_SCHEMAS.reorder_pages, reorder],
  ] as const) {
    expect(schema.args(request)).toBe(true)
    expect(schema.args({ ...request, acknowledgeSignatureInvalidation: true })).toBe(true)
    expect(schema.args({ ...request, acknowledgeSignatureInvalidation: false })).toBe(true)
    for (const bad of [null, 'true', 1, {}])
      expect(schema.args({ ...request, acknowledgeSignatureInvalidation: bad })).toBe(false)
    expect(schema.args({ ...request, unexpected: true })).toBe(false)
  }
})

it('accepts only a boolean optional hidden-text flag in direct text and table exports', () => {
  const request = { docId: 'document', outputPath: 'copy.txt' }
  for (const [schema, args] of [
    [PDF_COMMAND_SCHEMAS.export_text, request],
    [
      PDF_COMMAND_SCHEMAS.export_text_as_format,
      { ...request, format: 'rtf', outputPath: 'copy.rtf' },
    ],
    [
      PDF_COMMAND_SCHEMAS.export_tables_to_csv,
      { ...request, pageIndices: [0, 2], outputPath: 'copy.csv' },
    ],
    [PDF_COMMAND_SCHEMAS.export_pdf_to_docx, { ...request, outputPath: 'copy.docx' }],
  ] as const) {
    expect(schema.args(args)).toBe(true)
    for (const includeHiddenText of [true, false])
      expect(schema.args({ ...args, includeHiddenText })).toBe(true)
    for (const includeHiddenText of [undefined, null, 'true', 1, [], {}])
      expect(schema.args({ ...args, includeHiddenText })).toBe(false)
    expect(schema.args({ ...args, extra: true })).toBe(false)
  }
})

it('validates hidden text per job in a batch request or plan', () => {
  const paths = { inputPath: 'input.pdf', outputPath: 'output.txt' }
  for (const operation of [
    { ...paths, kind: 'exportText', format: null },
    { ...paths, kind: 'exportTables', pageIndices: null },
  ]) {
    const check = (operation: object, accepted: boolean) => {
      const job = { id: 'hidden-text', label: null, operation }
      expect(PDF_COMMAND_SCHEMAS.run_batch_job.args({ job })).toBe(accepted)
      expect(
        PDF_COMMAND_SCHEMAS.run_batch_plan.args({
          plan: { name: null, jobs: [job] },
          options: { stopOnError: true },
        })
      ).toBe(accepted)
    }
    check(operation, true)
    for (const includeHiddenText of [true, false]) check({ ...operation, includeHiddenText }, true)
    for (const includeHiddenText of [undefined, null, 'true', 1, [], {}])
      check({ ...operation, includeHiddenText }, false)
  }
})

it('requires a valid ordered OCR language and UUID together for Word export', () => {
  const { args } = PDF_COMMAND_SCHEMAS.export_pdf_to_docx
  const base = { docId: 'document', outputPath: 'copy.docx' }
  const jobId = '12345678-9abc-4def-8123-456789abcdef'
  expect(args(base)).toBe(true)
  expect(args({ ...base, jobId })).toBe(false)
  expect(args({ ...base, ocrLanguage: 'swe' })).toBe(false)
  expect(args({ ...base, recognizeMixedPages: true })).toBe(false)
  expect(args({ ...base, recognizeMixedPages: false })).toBe(false)
  expect(args({ ...base, ocrLanguage: 'swe', jobId, recognizeMixedPages: true })).toBe(true)
  expect(args({ ...base, ocrLanguage: 'swe', jobId, recognizeMixedPages: false })).toBe(true)
  expect(args({ ...base, ocrLanguage: 'swe', jobId, recognizeMixedPages: 'true' })).toBe(false)
  for (const ocrLanguage of ['swe', 'swe+eng', 'eng+swe'])
    expect(args({ ...base, includeHiddenText: true, ocrLanguage, jobId })).toBe(true)
  for (const ocrLanguage of [
    undefined,
    null,
    '',
    'eng++swe',
    'eng\n+swe',
    'eng+ENG',
    'eng+osd',
    '@eng',
    'a'.repeat(97),
  ])
    expect(args({ ...base, ocrLanguage, jobId })).toBe(false)
  for (const badId of [undefined, null, 123, 'job-1', jobId.replaceAll('-', ''), jobId + '\n'])
    expect(args({ ...base, ocrLanguage: 'eng', jobId: badId })).toBe(false)
})

it('validates bounded signature inspection results without private metadata', () => {
  const entry = {
    integrity: 'valid',
    coverage: 'entireFile',
    certificate: 'current',
    trust: 'pinned',
  }
  const result = { status: 'checked', signatures: [entry] }
  expect(PDF_COMMAND_SCHEMAS.inspect_pdf_signatures.args({ docId: 'd1' })).toBe(true)
  expect(PDF_COMMAND_SCHEMAS.inspect_pdf_signatures.args({ docId: 'd1', path: 'input.pdf' })).toBe(
    false
  )
  expect(PDF_COMMAND_SCHEMAS.inspect_pdf_signatures.args({})).toBe(false)
  expect(PDF_COMMAND_SCHEMAS.inspect_pdf_signatures.result(result)).toBe(true)
  expect(
    PDF_COMMAND_SCHEMAS.inspect_pdf_signatures.result({
      ...result,
      signatures: Array(8).fill(entry),
    })
  ).toBe(true)
  expect(
    PDF_COMMAND_SCHEMAS.inspect_pdf_signatures.result({
      ...result,
      signatures: Array(9).fill(entry),
    })
  ).toBe(false)
  expect(PDF_COMMAND_SCHEMAS.inspect_pdf_signatures.result({ ...result, signatures: [] })).toBe(
    false
  )
  for (const status of ['unsigned', 'unsupported', 'unavailable', 'failed']) {
    expect(PDF_COMMAND_SCHEMAS.inspect_pdf_signatures.result({ status, signatures: [] })).toBe(true)
    expect(PDF_COMMAND_SCHEMAS.inspect_pdf_signatures.result({ status, signatures: [entry] })).toBe(
      false
    )
  }
  for (const [field, invalid] of Object.entries({
    integrity: 'unknown',
    coverage: 'valid',
    certificate: 'trusted',
    trust: 'valid',
  })) {
    expect(
      PDF_COMMAND_SCHEMAS.inspect_pdf_signatures.result({
        ...result,
        signatures: [{ ...entry, [field]: invalid }],
      })
    ).toBe(false)
  }
  expect(
    PDF_COMMAND_SCHEMAS.inspect_pdf_signatures.result({
      ...result,
      signatures: [{ ...entry, signer: 'name' }],
    })
  ).toBe(false)
  expect(PDF_COMMAND_SCHEMAS.inspect_pdf_signatures.result({ ...result, details: 'message' })).toBe(
    false
  )
  for (const inconsistent of [
    { ...entry, certificate: 'unknown' },
    { ...entry, coverage: 'unknown' },
    { ...entry, integrity: 'invalid', trust: 'pinned' },
    { ...entry, integrity: 'invalid', trust: 'untrusted' },
    { ...entry, integrity: 'unsupported', certificate: 'unknown', trust: 'pinned' },
    { ...entry, integrity: 'unsupported', certificate: 'current', trust: 'notChecked' },
  ]) {
    expect(
      PDF_COMMAND_SCHEMAS.inspect_pdf_signatures.result({ ...result, signatures: [inconsistent] })
    ).toBe(false)
  }
  for (const consistent of [
    { ...entry, integrity: 'valid', trust: 'notChecked' },
    { ...entry, integrity: 'invalid', trust: 'notChecked' },
    { ...entry, integrity: 'unsupported', certificate: 'unknown', trust: 'notChecked' },
  ]) {
    expect(
      PDF_COMMAND_SCHEMAS.inspect_pdf_signatures.result({ ...result, signatures: [consistent] })
    ).toBe(true)
  }
  expect(PDF_COMMAND_SCHEMAS.inspect_pdf_signatures.result({ ...result, status: 'other' })).toBe(
    false
  )
  expect(PDF_COMMAND_SCHEMAS.inspect_pdf_signatures.result({ ...result, signatures: null })).toBe(
    false
  )
})

it('accepts a bounded OCR language only for searchable PDF/A export', () => {
  const request = { docId: 'document', outputPath: 'copy.pdf', searchable: true }
  for (const language of ['eng', 'swe+eng', ' script-Latin ', 'a'.repeat(96)])
    expect(PDF_COMMAND_SCHEMAS.export_pdfa.args({ ...request, language })).toBe(true)
  for (const language of [
    '',
    ' ',
    '+eng',
    'eng+',
    'eng++swe',
    'eng +swe',
    'eng/swe',
    'é',
    'a'.repeat(97),
    'osd',
    'OSD',
    'eng+OSD',
    'eng+eng',
    'eng+ENG',
    null,
    2,
    {},
  ])
    expect(PDF_COMMAND_SCHEMAS.export_pdfa.args({ ...request, language })).toBe(false)
  expect(
    PDF_COMMAND_SCHEMAS.export_pdfa.args({
      docId: 'document',
      outputPath: 'copy.pdf',
      language: 'eng',
    })
  ).toBe(false)
  expect(
    PDF_COMMAND_SCHEMAS.export_pdfa.args({ ...request, searchable: false, language: 'eng' })
  ).toBe(false)
  expect(
    PDF_COMMAND_SCHEMAS.export_pdfa.args({ ...request, preserveText: true, language: 'eng' })
  ).toBe(false)
  expect(PDF_COMMAND_SCHEMAS.check_pdfa.args({ docId: 'document', language: 'eng' })).toBe(false)
})

it('validates PDF/A results at each command boundary', () => {
  const checked = { status: 'compliant', findings: [], outputPath: null, pageCount: 2 }
  const issue = { status: 'nonCompliant', findings: ['6.1.3-1'], outputPath: null, pageCount: 2 }
  const exported = { ...checked, outputPath: 'archive.PDF' }
  expect(PDF_COMMAND_SCHEMAS.check_pdfa.args({ docId: 'd1' })).toBe(true)
  expect(PDF_COMMAND_SCHEMAS.export_pdfa.args({ docId: 'd1', outputPath: 'archive.pdf' })).toBe(
    true
  )
  expect(
    PDF_COMMAND_SCHEMAS.export_pdfa.args({
      docId: 'd1',
      outputPath: 'archive.pdf',
      searchable: true,
    })
  ).toBe(true)
  expect(
    PDF_COMMAND_SCHEMAS.export_pdfa.args({
      docId: 'd1',
      outputPath: 'archive.pdf',
      searchable: false,
    })
  ).toBe(true)
  for (const searchable of [null, 'true', 1, [], {}]) {
    expect(
      PDF_COMMAND_SCHEMAS.export_pdfa.args({ docId: 'd1', outputPath: 'archive.pdf', searchable })
    ).toBe(false)
  }
  for (const preserveText of [true, false]) {
    expect(
      PDF_COMMAND_SCHEMAS.export_pdfa.args({ docId: 'd1', outputPath: 'archive.pdf', preserveText })
    ).toBe(true)
  }
  for (const preserveText of [null, 'true', 1, [], {}]) {
    expect(
      PDF_COMMAND_SCHEMAS.export_pdfa.args({ docId: 'd1', outputPath: 'archive.pdf', preserveText })
    ).toBe(false)
  }
  expect(
    PDF_COMMAND_SCHEMAS.export_pdfa.args({
      docId: 'd1',
      outputPath: 'archive.pdf',
      preserveText: true,
      searchable: true,
    })
  ).toBe(false)
  expect(
    PDF_COMMAND_SCHEMAS.export_pdfa.args({
      docId: 'd1',
      outputPath: 'archive.pdf',
      preserveText: true,
      searchable: false,
    })
  ).toBe(true)
  expect(
    PDF_COMMAND_SCHEMAS.export_pdfa.args({
      docId: 'd1',
      outputPath: 'archive.pdf',
      preserveText: false,
      searchable: true,
    })
  ).toBe(true)
  expect(PDF_COMMAND_SCHEMAS.check_pdfa.args({ docId: 'd1', preserveText: true })).toBe(false)
  expect(PDF_COMMAND_SCHEMAS.check_pdfa.args({ docId: 'd1', searchable: true })).toBe(false)
  expect(PDF_COMMAND_SCHEMAS.check_pdfa.result(checked)).toBe(true)
  expect(PDF_COMMAND_SCHEMAS.check_pdfa.result(issue)).toBe(true)
  expect(PDF_COMMAND_SCHEMAS.export_pdfa.result(exported)).toBe(true)
  expect(PDF_COMMAND_SCHEMAS.check_pdfa.result(exported)).toBe(false)
  expect(PDF_COMMAND_SCHEMAS.export_pdfa.result(checked)).toBe(false)
  expect(PDF_COMMAND_SCHEMAS.export_pdfa.result({ ...issue, outputPath: 'archive.pdf' })).toBe(
    false
  )
  expect(PDF_COMMAND_SCHEMAS.check_pdfa.result({ ...checked, findings: ['6.1.3-1'] })).toBe(false)
  expect(PDF_COMMAND_SCHEMAS.check_pdfa.result({ ...issue, findings: ['path or message'] })).toBe(
    false
  )
  expect(
    PDF_COMMAND_SCHEMAS.check_pdfa.result({ ...issue, findings: Array(13).fill('6.1.3-1') })
  ).toBe(false)
  expect(
    PDF_COMMAND_SCHEMAS.check_pdfa.result({
      ...issue,
      status: 'compliant',
      findings: [],
      pageCount: -1,
    })
  ).toBe(false)
  expect(PDF_COMMAND_SCHEMAS.check_pdfa.result({ ...checked, pageCount: 1.5 })).toBe(false)
  for (const status of ['compliant', 'nonCompliant']) {
    const result = { ...checked, status }
    expect(PDF_COMMAND_SCHEMAS.check_pdfa.result({ ...result, pageCount: 0 })).toBe(false)
    expect(PDF_COMMAND_SCHEMAS.check_pdfa.result({ ...result, pageCount: 257 })).toBe(false)
    expect(PDF_COMMAND_SCHEMAS.check_pdfa.result({ ...result, pageCount: 1 })).toBe(true)
    expect(PDF_COMMAND_SCHEMAS.check_pdfa.result({ ...result, pageCount: 256 })).toBe(true)
  }
  expect(PDF_COMMAND_SCHEMAS.check_pdfa.result({ ...issue, findings: ['6.1.3-0'] })).toBe(false)
  expect(PDF_COMMAND_SCHEMAS.check_pdfa.result({ ...issue, findings: ['6.1.3-01'] })).toBe(false)
  expect(
    PDF_COMMAND_SCHEMAS.check_pdfa.result({ ...issue, findings: [`${'1.'.repeat(14)}11-1`] })
  ).toBe(true)
  expect(
    PDF_COMMAND_SCHEMAS.check_pdfa.result({ ...issue, findings: [`${'1.'.repeat(15)}11-1`] })
  ).toBe(false)
  expect(PDF_COMMAND_SCHEMAS.check_pdfa.result({ ...checked, status: 'other' })).toBe(false)
  expect(
    PDF_COMMAND_SCHEMAS.export_pdfa.result({ ...exported, outputPath: 'archive.pdf.txt' })
  ).toBe(false)
  for (const status of ['unavailable', 'failed', 'unsupported']) {
    expect(PDF_COMMAND_SCHEMAS.check_pdfa.result({ ...checked, status })).toBe(true)
    expect(PDF_COMMAND_SCHEMAS.export_pdfa.result({ ...checked, status })).toBe(true)
    expect(PDF_COMMAND_SCHEMAS.export_pdfa.result({ ...exported, status })).toBe(false)
    expect(PDF_COMMAND_SCHEMAS.check_pdfa.result({ ...checked, status, pageCount: 0 })).toBe(true)
  }
  for (const status of ['noText', 'ocrUnavailable', 'preserveUnavailable']) {
    const result = { status, findings: [], outputPath: null, pageCount: 2 }
    expect(PDF_COMMAND_SCHEMAS.export_pdfa.result(result)).toBe(true)
    expect(PDF_COMMAND_SCHEMAS.check_pdfa.result(result)).toBe(false)
    expect(PDF_COMMAND_SCHEMAS.export_pdfa.result({ ...result, outputPath: 'archive.pdf' })).toBe(
      false
    )
    expect(PDF_COMMAND_SCHEMAS.export_pdfa.result({ ...result, findings: ['6.1.3-1'] })).toBe(false)
  }
})

it('accepts only a boolean optional mixed-page OCR flag', () => {
  const request = {
    docId: 'document',
    pageIndices: [0, 2],
    language: 'eng',
    pageSegmentationMode: null,
    outputPath: 'searchable.pdf',
  }
  expect(PDF_COMMAND_SCHEMAS.export_ocr_searchable_pdf.args(request)).toBe(true)
  expect(PDF_COMMAND_SCHEMAS.export_ocr_searchable_pdf.args({ ...request, mixedPages: true })).toBe(
    true
  )
  expect(
    PDF_COMMAND_SCHEMAS.export_ocr_searchable_pdf.args({ ...request, mixedPages: false })
  ).toBe(true)
  for (const mixedPages of [null, 1, 'true', [], {}]) {
    expect(PDF_COMMAND_SCHEMAS.export_ocr_searchable_pdf.args({ ...request, mixedPages })).toBe(
      false
    )
  }
  expect(PDF_COMMAND_SCHEMAS.export_ocr_searchable_pdf.args({ ...request, unknown: true })).toBe(
    false
  )
})

it('allows a font only on replacement edits and preserves the existing ASCII request', () => {
  const direct = {
    docId: 'document',
    pageIndex: 0,
    bounds: null,
    searchText: 'Before',
    replacementText: 'After',
    outputPath: 'copy.pdf',
  }
  expect(PDF_COMMAND_SCHEMAS.replace_direct_text.args(direct)).toBe(true)
  expect(
    PDF_COMMAND_SCHEMAS.replace_direct_text.args({
      ...direct,
      replacementText: 'Café',
      fontPath: 'Selected.ttf',
    })
  ).toBe(true)
  const replacement = {
    pageIndex: 0,
    objectId: 'text-1',
    action: 'replace',
    searchText: 'Before',
    replacementText: 'Café',
  }
  const batch = { docId: 'document', outputPath: 'copy.pdf', edits: [replacement] }
  expect(PDF_COMMAND_SCHEMAS.apply_direct_object_edits.args(batch)).toBe(true)
  expect(
    PDF_COMMAND_SCHEMAS.apply_direct_object_edits.args({
      ...batch,
      edits: [{ ...replacement, fontPath: 'Selected.ttf' }],
    })
  ).toBe(true)
  for (const fontPath of [null, 1, false, {}, []]) {
    expect(PDF_COMMAND_SCHEMAS.replace_direct_text.args({ ...direct, fontPath })).toBe(false)
    expect(
      PDF_COMMAND_SCHEMAS.apply_direct_object_edits.args({
        ...batch,
        edits: [{ ...replacement, fontPath }],
      })
    ).toBe(false)
  }
  for (const edit of [
    { pageIndex: 0, objectId: 'shape', action: 'delete', fontPath: 'Selected.ttf' },
    {
      pageIndex: 0,
      objectId: 'shape',
      action: 'transform',
      bounds: { x: 1, y: 1, width: 10, height: 10 },
      fontPath: 'Selected.ttf',
    },
  ]) {
    expect(PDF_COMMAND_SCHEMAS.apply_direct_object_edits.args({ ...batch, edits: [edit] })).toBe(
      false
    )
  }
})

describe('reviewed table command contracts', () => {
  const request = { docId: 'doc-1', jobId: '00000000-0000-4000-8000-000000000001' }
  const sourceRevision = '00000000-0000-4000-8000-000000000003'
  const preview = {
    sourceRevision,
    pageCount: 1,
    rows: [
      {
        page: 1,
        table: 1,
        row: 1,
        cells: ['synthetic-cell-marker', '4'],
        uncertain: [false, true],
      },
    ],
    pagesWithoutTables: [],
  }
  const save = { ...request, expected: preview, outputPath: 'reviewed.csv' }

  it('validates preview and save options and requires a nonempty preview for save', () => {
    const validatePreview = PDF_COMMAND_SCHEMAS.preview_pdf_tables.args
    const validateSave = PDF_COMMAND_SCHEMAS.save_reviewed_tables.args

    expect(validatePreview(request)).toBe(true)
    expect(validateSave(save)).toBe(true)
    const options = { ocrLanguage: 'swe+eng', recognizeMixedPages: true, includeHiddenText: false }
    expect(validatePreview({ ...request, ...options })).toBe(true)
    expect(validateSave({ ...save, ...options })).toBe(true)

    for (const invalid of [
      { jobId: undefined },
      { jobId: 'not-a-uuid' },
      { ocrLanguage: 'eng+ENG' },
      { ocrLanguage: 'osd' },
      { ocrLanguage: 1 },
      { recognizeMixedPages: false },
      { ocrLanguage: 'swe', recognizeMixedPages: 'true' },
      { includeHiddenText: null },
      { extra: true },
    ]) {
      expect(validatePreview({ ...request, ...invalid })).toBe(false)
      expect(validateSave({ ...save, ...invalid })).toBe(false)
    }
    const empty = { sourceRevision, pageCount: 1, rows: [], pagesWithoutTables: [1] }
    expect(PDF_COMMAND_SCHEMAS.preview_pdf_tables.result(empty)).toBe(true)
    expect(validateSave({ ...save, expected: empty })).toBe(false)
  })

  it('accepts an optional CSV or XLSX format only when saving reviewed tables', () => {
    const validatePreview = PDF_COMMAND_SCHEMAS.preview_pdf_tables.args
    const validateSave = PDF_COMMAND_SCHEMAS.save_reviewed_tables.args

    expect(validateSave(save)).toBe(true)
    expect(validateSave({ ...save, format: 'csv' })).toBe(true)
    expect(validateSave({ ...save, format: 'xlsx', outputPath: 'reviewed.xlsx' })).toBe(true)
    for (const format of ['', 'XLSX', 'xls', 'pdf', 1, null, undefined]) {
      expect(validateSave({ ...save, format })).toBe(false)
    }
    expect(validatePreview({ ...request, format: 'csv' })).toBe(false)
    expect(validatePreview({ ...request, format: 'xlsx' })).toBe(false)
  })

  it('requires an opaque source revision UUID in preview and save payloads', () => {
    const validateResult = PDF_COMMAND_SCHEMAS.preview_pdf_tables.result
    const validateSave = PDF_COMMAND_SCHEMAS.save_reviewed_tables.args
    const withoutRevision = { pageCount: 1, rows: preview.rows, pagesWithoutTables: [] }

    expect(validateResult(preview)).toBe(true)
    expect(validateResult(withoutRevision)).toBe(false)
    expect(validateSave({ ...save, expected: withoutRevision })).toBe(false)
    for (const invalid of ['', 'not-a-uuid', sourceRevision + '0', 1, null]) {
      const expected = { ...preview, sourceRevision: invalid }
      expect(validateResult(expected)).toBe(false)
      expect(validateSave({ ...save, expected })).toBe(false)
    }
  })

  it('normalizes Tauri null for save and requires a preview payload from preview', () => {
    const saved = createResponseEnvelope('save_reviewed_tables', null)
    expect(saved.result).toBeUndefined()
    expect(() => assertResponseContract(saved)).not.toThrow()

    const missing = createResponseEnvelope('preview_pdf_tables', null)
    expect(missing.result).toBeNull()
    expect(() => assertResponseContract(missing)).toThrow('failed contract validation')
  })

  it('keeps extracted text out of invalid review payload diagnostics', () => {
    const invalid = { ...preview, pageCount: 0 }
    const result = createResponseEnvelope('preview_pdf_tables', invalid)
    const args = createRequestEnvelope('save_reviewed_tables', { ...save, expected: invalid })

    expect(() => assertResponseContract(result)).toThrow(
      expect.objectContaining({
        message: 'IPC response for "preview_pdf_tables" failed contract validation.',
        details: { kind: 'response_payload_invalid', command: 'preview_pdf_tables' },
        cause: undefined,
      })
    )
    expect(() => assertRequestContract(args)).toThrow(
      expect.objectContaining({
        message: 'IPC request for "save_reviewed_tables" failed contract validation.',
        details: { kind: 'request_payload_invalid', command: 'save_reviewed_tables' },
        cause: undefined,
      })
    )
  })
})
