import type { ApiCommandArgs, ApiCommandResult } from '../../../../contracts/commands/index.js'
import {
  MAX_PDF_DIRECT_OBJECT_EDITS,
  type PdfDirectEditBounds,
  type PdfDirectObjectEdit,
  type PdfaResult,
  type PdfaCheckResult,
  type PdfTablePreview,
} from '../../../../contracts/pdf/types.js'
import {
  PDF_IMAGE_EXPORT_FORMATS,
  PDF_ROTATION_DEGREES,
  PDF_TEXT_EXPORT_FORMATS,
  PDF_TEXT_PDF_INPUT_FORMATS,
  type PdfImageExportFormat,
  type PdfRotationDegrees,
  type PdfTextExportFormat,
  type PdfTextPdfInputFormat,
} from '../../../../contracts/commands/pdf.js'
import {
  hasStrictShape,
  isArrayOf,
  isBoolean,
  isNullableString,
  isNumber,
  isString,
  isUndefined,
  isUuid,
  isOneOf,
} from '../../guards.js'
import { schemaFor, type DomainCommandSchemas } from '../shared/command-schema-builder.js'
import {
  isArrayOfNumbers,
  isArrayOfOutlineEntries,
  isArrayOfPageRanges,
  isArrayOfPdfFlattenAnnotations,
  isArrayOfPdfFlattenPlacements,
  isArrayOfPdfMeasurementPoints,
  isArrayOfPdfRedactionMarks,
  isArrayOfPdfRedactionSearchHits,
  isArrayOfPdfFormFields,
  isArrayOfPdfFormValueUpdates,
  isArrayOfRecentFiles,
  isArrayOfSearchResults,
  isArrayOfStrings,
  isDocumentInfo,
  isOcrAnalysisResult,
  isOcrAvailability,
  isOcrPageTextResult,
  isOcrSearchablePdfResult,
  isOcrTextExportResult,
  isPageDimensions,
  isPageRender,
  isPageTextLayer,
  isPdfAccessibilityReport,
  isPdfBatchJob,
  isPdfBatchJobResult,
  isPdfBatchPlan,
  isPdfBatchRunOptions,
  isPdfBatchRunResult,
  isPdfBatesNumberingOptions,
  isPdfApplyRedactionsResult,
  isPdfCompareSummary,
  isPdfDocumentMetadata,
  isPdfDirectEditAddition,
  isPdfDirectEditBounds,
  isPdfDirectEditLinkDeletion,
  isPdfDirectPageObjectInspection,
  isPdfDirectEditResult,
  isPdfDirectTextEditResult,
  isPdfFlattenResult,
  isPdfFormSaveResult,
  isPdfHeaderFooterOptions,
  isPdfFileConversionResult,
  isPdfImageBatchExportResult,
  isPdfMeasurementResult,
  isPdfMetadataUpdates,
  isPdfMetadataWriteResult,
  isPdfOptimizationResult,
  isPdfPageBoxInspection,
  isPdfPasswordProtectionOptions,
  isPdfSecurityOperationResult,
  isPdfTagTreeInspection,
  isPdfTableCsvExportResult,
  isPdfTablePreview,
  isPdfDocxExportResult,
  isPdfSignatureInspectionResult,
} from '../shared/domain-validators.js'

function isOcrLanguage(value: unknown): value is string {
  if (!isString(value)) return false
  const trimmed = value.trim()
  if (!trimmed || trimmed.length > 96) return false
  const codes = trimmed.split('+')
  if (codes.some(code => !code || /[^A-Za-z0-9_-]/.test(code) || code.toLowerCase() === 'osd'))
    return false
  return new Set(codes.map(code => code.toLowerCase())).size === codes.length
}

const TABLE_REVIEW_OPTIONS = {
  ocrLanguage: isOcrLanguage,
  recognizeMixedPages: isBoolean,
  includeHiddenText: isBoolean,
}

function isPdfaResult(value: unknown): value is PdfaResult {
  if (
    !hasStrictShape(value, {
      status: isOneOf(
        'compliant',
        'nonCompliant',
        'unavailable',
        'failed',
        'unsupported',
        'noText',
        'ocrUnavailable',
        'preserveUnavailable'
      ),
      findings: (candidate): candidate is string[] =>
        isArrayOf(
          candidate,
          (entry): entry is string =>
            isString(entry) && entry.length <= 32 && /^\d+(?:\.\d+)+-[1-9]\d*$/.test(entry)
        ) && candidate.length <= 12,
      outputPath: isNullableString,
      pageCount: (candidate): candidate is number =>
        isNumber(candidate) && Number.isSafeInteger(candidate) && candidate >= 0,
    })
  )
    return false
  const result = value as unknown as PdfaResult
  return (
    (result.status === 'nonCompliant' || result.findings.length === 0) &&
    (result.status === 'compliant' || result.outputPath === null) &&
    (result.status !== 'compliant' && result.status !== 'nonCompliant'
      ? true
      : result.pageCount >= 1 && result.pageCount <= 256)
  )
}

function isPdfaCheckResult(value: unknown): value is PdfaCheckResult {
  return (
    isPdfaResult(value) &&
    value.outputPath === null &&
    value.status !== 'noText' &&
    value.status !== 'ocrUnavailable' &&
    value.status !== 'preserveUnavailable'
  )
}

function isPdfaExportResult(value: unknown): value is PdfaResult {
  return (
    isPdfaResult(value) &&
    (value.status !== 'compliant' ||
      (typeof value.outputPath === 'string' && /\.pdf$/i.test(value.outputPath)))
  )
}

function isPdfDirectObjectEdit(value: unknown): value is PdfDirectObjectEdit {
  const target = {
    pageIndex: (index: unknown): index is number =>
      isNumber(index) && Number.isInteger(index) && index >= 0 && index <= 0xffff_ffff,
    objectId: (id: unknown): id is string => isString(id) && id.trim().length > 0,
  }
  return (
    hasStrictShape(value, {
      ...target,
      action: isOneOf('transform'),
      bounds: (candidate): candidate is PdfDirectEditBounds =>
        isPdfDirectEditBounds(candidate) && candidate.width > 0 && candidate.height > 0,
    }) ||
    hasStrictShape(value, { ...target, action: isOneOf('delete') }) ||
    hasStrictShape(
      value,
      {
        ...target,
        action: isOneOf('replace'),
        searchText: isString,
        replacementText: isString,
      },
      { fontPath: isString }
    )
  )
}

function isPdfDirectObjectEditBatch(value: unknown): value is PdfDirectObjectEdit[] {
  if (!Array.isArray(value) || value.length < 1 || value.length > MAX_PDF_DIRECT_OBJECT_EDITS) {
    return false
  }
  const objectIds = new Set<string>()
  for (const edit of value) {
    if (!isPdfDirectObjectEdit(edit) || objectIds.has(edit.objectId)) return false
    objectIds.add(edit.objectId)
  }
  return true
}

function isPdfImageExportFormat(value: unknown): value is PdfImageExportFormat {
  return isOneOf(...PDF_IMAGE_EXPORT_FORMATS)(value)
}

function isPdfRotationDegrees(value: unknown): value is PdfRotationDegrees {
  return isOneOf(...PDF_ROTATION_DEGREES)(value)
}

function isPdfMeasurementKind(
  value: unknown
): value is ApiCommandArgs<'measure_pdf_geometry'>['kind'] {
  return isOneOf('distance', 'perimeter', 'area')(value)
}

function isPdfTextExportFormat(value: unknown): value is PdfTextExportFormat {
  return isOneOf(...PDF_TEXT_EXPORT_FORMATS)(value)
}

function isPdfTextPdfInputFormat(value: unknown): value is PdfTextPdfInputFormat {
  return isOneOf(...PDF_TEXT_PDF_INPUT_FORMATS)(value)
}

function isPdfRedactionSearchKind(
  value: unknown
): value is ApiCommandArgs<'search_redaction_targets'>['kind'] {
  return isOneOf('exactText', 'email', 'phoneLike', 'customRegex')(value)
}

function isNullableNumber(value: unknown): value is number | null {
  return isNumber(value) || value === null
}

function isNullableArrayOfNumbers(value: unknown): value is number[] | null {
  return isArrayOfNumbers(value) || value === null
}

function isPdfCropMargins(value: unknown): value is ApiCommandArgs<'crop_pages'>['margins'] {
  return hasStrictShape(value, {
    top: isNumber,
    right: isNumber,
    bottom: isNumber,
    left: isNumber,
  })
}

export const PDF_COMMAND_SCHEMAS = {
  open_file: schemaFor<'open_file'>(
    (value): value is ApiCommandArgs<'open_file'> =>
      hasStrictShape(value, { path: isString, password: isNullableString }),
    isDocumentInfo
  ),
  close_document: schemaFor<'close_document'>(
    (value): value is ApiCommandArgs<'close_document'> =>
      hasStrictShape(value, { docId: isString }),
    isUndefined
  ),
  save_file: schemaFor<'save_file'>(
    (value): value is ApiCommandArgs<'save_file'> =>
      hasStrictShape(
        value,
        { docId: isString, outputPath: isString },
        { acknowledgeSignatureInvalidation: isBoolean }
      ),
    isString
  ),
  get_recent_files: schemaFor<'get_recent_files'>(isUndefined, isArrayOfRecentFiles),
  get_outline: schemaFor<'get_outline'>(
    (value): value is ApiCommandArgs<'get_outline'> => hasStrictShape(value, { docId: isString }),
    isArrayOfOutlineEntries
  ),
  render_page: schemaFor<'render_page'>(
    (value): value is ApiCommandArgs<'render_page'> =>
      hasStrictShape(value, { docId: isString, pageIndex: isNumber, dpi: isNumber }),
    isPageRender
  ),
  render_thumbnail: schemaFor<'render_thumbnail'>(
    (value): value is ApiCommandArgs<'render_thumbnail'> =>
      hasStrictShape(
        value,
        { docId: isString, pageIndex: isNumber, maxWidth: isNumber },
        { omitFormData: isBoolean }
      ),
    isString
  ),
  get_page_dimensions: schemaFor<'get_page_dimensions'>(
    (value): value is ApiCommandArgs<'get_page_dimensions'> =>
      hasStrictShape(value, { docId: isString, pageIndex: isNumber }),
    isPageDimensions
  ),
  inspect_pdf_accessibility: schemaFor<'inspect_pdf_accessibility'>(
    (value): value is ApiCommandArgs<'inspect_pdf_accessibility'> =>
      hasStrictShape(value, { docId: isString }),
    isPdfAccessibilityReport
  ),
  inspect_pdf_tag_tree: schemaFor<'inspect_pdf_tag_tree'>(
    (value): value is ApiCommandArgs<'inspect_pdf_tag_tree'> =>
      hasStrictShape(value, { docId: isString }),
    isPdfTagTreeInspection
  ),
  inspect_page_boxes: schemaFor<'inspect_page_boxes'>(
    (value): value is ApiCommandArgs<'inspect_page_boxes'> =>
      hasStrictShape(value, { docId: isString, pageIndex: isNumber }),
    isPdfPageBoxInspection
  ),
  measure_pdf_geometry: schemaFor<'measure_pdf_geometry'>(
    (value): value is ApiCommandArgs<'measure_pdf_geometry'> =>
      hasStrictShape(value, { kind: isPdfMeasurementKind, points: isArrayOfPdfMeasurementPoints }),
    isPdfMeasurementResult
  ),
  merge_pdfs: schemaFor<'merge_pdfs'>(
    (value): value is ApiCommandArgs<'merge_pdfs'> =>
      hasStrictShape(value, { paths: isArrayOfStrings, outputPath: isString }),
    isString
  ),
  split_pdf: schemaFor<'split_pdf'>(
    (value): value is ApiCommandArgs<'split_pdf'> =>
      hasStrictShape(value, { path: isString, ranges: isArrayOfPageRanges, outputDir: isString }),
    isArrayOfStrings
  ),
  delete_pages: schemaFor<'delete_pages'>(
    (value): value is ApiCommandArgs<'delete_pages'> =>
      hasStrictShape(value, {
        docId: isString,
        pageIndices: isArrayOfNumbers,
        outputPath: isString,
      }),
    isUndefined
  ),
  rotate_pages: schemaFor<'rotate_pages'>(
    (value): value is ApiCommandArgs<'rotate_pages'> =>
      hasStrictShape(value, {
        docId: isString,
        pageIndices: isArrayOfNumbers,
        degrees: isPdfRotationDegrees,
        outputPath: isString,
      }),
    isUndefined
  ),
  reorder_pages: schemaFor<'reorder_pages'>(
    (value): value is ApiCommandArgs<'reorder_pages'> =>
      hasStrictShape(
        value,
        { docId: isString, newOrder: isArrayOfNumbers, outputPath: isString },
        { acknowledgeSignatureInvalidation: isBoolean }
      ),
    (value): value is ApiCommandResult<'reorder_pages'> => value === null || isDocumentInfo(value)
  ),
  extract_pages: schemaFor<'extract_pages'>(
    (value): value is ApiCommandArgs<'extract_pages'> =>
      hasStrictShape(value, {
        docId: isString,
        pageIndices: isArrayOfNumbers,
        outputPath: isString,
      }),
    isUndefined
  ),
  duplicate_pages: schemaFor<'duplicate_pages'>(
    (value): value is ApiCommandArgs<'duplicate_pages'> =>
      hasStrictShape(value, {
        docId: isString,
        pageIndices: isArrayOfNumbers,
        outputPath: isString,
      }),
    isUndefined
  ),
  insert_blank_pages: schemaFor<'insert_blank_pages'>(
    (value): value is ApiCommandArgs<'insert_blank_pages'> =>
      hasStrictShape(value, {
        docId: isString,
        afterPageIndex: isNullableNumber,
        count: isNumber,
        width: isNullableNumber,
        height: isNullableNumber,
        outputPath: isString,
      }),
    isUndefined
  ),
  insert_pdf_pages: schemaFor<'insert_pdf_pages'>(
    (value): value is ApiCommandArgs<'insert_pdf_pages'> =>
      hasStrictShape(value, {
        docId: isString,
        sourcePath: isString,
        sourcePageIndices: isNullableArrayOfNumbers,
        afterPageIndex: isNullableNumber,
        outputPath: isString,
      }),
    isUndefined
  ),
  replace_pages_from_pdf: schemaFor<'replace_pages_from_pdf'>(
    (value): value is ApiCommandArgs<'replace_pages_from_pdf'> =>
      hasStrictShape(value, {
        docId: isString,
        targetPageIndices: isArrayOfNumbers,
        sourcePath: isString,
        sourcePageIndices: isNullableArrayOfNumbers,
        outputPath: isString,
      }),
    isUndefined
  ),
  crop_pages: schemaFor<'crop_pages'>(
    (value): value is ApiCommandArgs<'crop_pages'> =>
      hasStrictShape(value, {
        docId: isString,
        pageIndices: isArrayOfNumbers,
        margins: isPdfCropMargins,
        outputPath: isString,
      }),
    isUndefined
  ),
  apply_direct_content_edits: schemaFor<'apply_direct_content_edits'>(
    (value): value is ApiCommandArgs<'apply_direct_content_edits'> =>
      hasStrictShape(value, {
        docId: isString,
        additions: candidate => isArrayOf(candidate, isPdfDirectEditAddition),
        linkDeletions: candidate => isArrayOf(candidate, isPdfDirectEditLinkDeletion),
        outputPath: isString,
      }),
    isPdfDirectEditResult
  ),
  replace_direct_text: schemaFor<'replace_direct_text'>(
    (value): value is ApiCommandArgs<'replace_direct_text'> =>
      hasStrictShape(
        value,
        {
          docId: isString,
          pageIndex: isNumber,
          bounds: candidate => candidate === null || isPdfDirectEditBounds(candidate),
          searchText: isString,
          replacementText: isString,
          outputPath: isString,
        },
        { fontPath: isString }
      ),
    isPdfDirectTextEditResult
  ),
  edit_direct_page_object: schemaFor<'edit_direct_page_object'>(
    (value): value is ApiCommandArgs<'edit_direct_page_object'> =>
      hasStrictShape(value, {
        docId: isString,
        pageIndex: isNumber,
        objectId: (candidate): candidate is string =>
          isString(candidate) && candidate.trim().length > 0,
        action: isOneOf('transform', 'delete'),
        bounds: candidate => candidate === null || isPdfDirectEditBounds(candidate),
        outputPath: isString,
      }) && (value.action === 'delete' ? value.bounds === null : value.bounds !== null),
    isPdfDirectTextEditResult
  ),
  apply_direct_object_edits: schemaFor<'apply_direct_object_edits'>(
    (value): value is ApiCommandArgs<'apply_direct_object_edits'> =>
      hasStrictShape(value, {
        docId: isString,
        edits: isPdfDirectObjectEditBatch,
        outputPath: isString,
      }),
    isPdfDirectTextEditResult
  ),
  inspect_direct_page_objects: schemaFor<'inspect_direct_page_objects'>(
    (value): value is ApiCommandArgs<'inspect_direct_page_objects'> =>
      hasStrictShape(value, {
        docId: isString,
        pageIndex: isNumber,
      }),
    isPdfDirectPageObjectInspection
  ),
  get_form_fields: schemaFor<'get_form_fields'>(
    (value): value is ApiCommandArgs<'get_form_fields'> =>
      hasStrictShape(value, { docId: isString }),
    isArrayOfPdfFormFields
  ),
  save_filled_form: schemaFor<'save_filled_form'>(
    (value): value is ApiCommandArgs<'save_filled_form'> =>
      hasStrictShape(value, {
        docId: isString,
        values: isArrayOfPdfFormValueUpdates,
        outputPath: isString,
      }),
    isPdfFormSaveResult
  ),
  flatten_pdf: schemaFor<'flatten_pdf'>(
    (value): value is ApiCommandArgs<'flatten_pdf'> =>
      hasStrictShape(value, {
        docId: isString,
        placements: isArrayOfPdfFlattenPlacements,
        annotations: isArrayOfPdfFlattenAnnotations,
        headerFooter: candidate => candidate === null || isPdfHeaderFooterOptions(candidate),
        bates: candidate => candidate === null || isPdfBatesNumberingOptions(candidate),
        outputPath: isString,
      }),
    isPdfFlattenResult
  ),
  search_document: schemaFor<'search_document'>(
    (value): value is ApiCommandArgs<'search_document'> =>
      hasStrictShape(value, { docId: isString, query: isString, caseSensitive: isBoolean }) ||
      hasStrictShape(value, {
        docId: isString,
        query: isString,
        caseSensitive: isBoolean,
        requestSequence: isNumber,
      }),
    isArrayOfSearchResults
  ),
  extract_page_text: schemaFor<'extract_page_text'>(
    (value): value is ApiCommandArgs<'extract_page_text'> =>
      hasStrictShape(value, { docId: isString, pageIndex: isNumber }),
    isString
  ),
  extract_page_text_layer: schemaFor<'extract_page_text_layer'>(
    (value): value is ApiCommandArgs<'extract_page_text_layer'> =>
      hasStrictShape(value, { docId: isString, pageIndex: isNumber }),
    isPageTextLayer
  ),
  compare_pdfs: schemaFor<'compare_pdfs'>(
    (value): value is ApiCommandArgs<'compare_pdfs'> =>
      hasStrictShape(value, { leftPath: isString, rightPath: isString, dpi: isNullableNumber }),
    isPdfCompareSummary
  ),
  inspect_ocr_availability: schemaFor<'inspect_ocr_availability'>(isUndefined, isOcrAvailability),
  analyze_ocr_pages: schemaFor<'analyze_ocr_pages'>(
    (value): value is ApiCommandArgs<'analyze_ocr_pages'> =>
      hasStrictShape(value, { docId: isString, minTextChars: isNullableNumber }),
    isOcrAnalysisResult
  ),
  ocr_page_text: schemaFor<'ocr_page_text'>(
    (value): value is ApiCommandArgs<'ocr_page_text'> =>
      hasStrictShape(value, {
        docId: isString,
        pageIndex: isNumber,
        language: isNullableString,
        pageSegmentationMode: isNullableNumber,
        dpi: isNullableNumber,
      }),
    isOcrPageTextResult
  ),
  export_ocr_text: schemaFor<'export_ocr_text'>(
    (value): value is ApiCommandArgs<'export_ocr_text'> =>
      hasStrictShape(value, {
        docId: isString,
        pageIndices: isNullableArrayOfNumbers,
        language: isNullableString,
        pageSegmentationMode: isNullableNumber,
        dpi: isNullableNumber,
        outputPath: isString,
      }),
    isOcrTextExportResult
  ),
  export_ocr_searchable_pdf: schemaFor<'export_ocr_searchable_pdf'>(
    (value): value is ApiCommandArgs<'export_ocr_searchable_pdf'> =>
      hasStrictShape(
        value,
        {
          docId: isString,
          pageIndices: isNullableArrayOfNumbers,
          language: isNullableString,
          pageSegmentationMode: isNullableNumber,
          outputPath: isNullableString,
        },
        { jobId: isString, mixedPages: isBoolean }
      ),
    isOcrSearchablePdfResult
  ),
  cancel_ocr_searchable_pdf: schemaFor<'cancel_ocr_searchable_pdf'>(
    (value): value is ApiCommandArgs<'cancel_ocr_searchable_pdf'> =>
      hasStrictShape(value, { jobId: isString }),
    isBoolean
  ),
  apply_redactions: schemaFor<'apply_redactions'>(
    (value): value is ApiCommandArgs<'apply_redactions'> =>
      hasStrictShape(value, {
        docId: isString,
        marks: isArrayOfPdfRedactionMarks,
        outputPath: isString,
      }),
    isPdfApplyRedactionsResult
  ),
  search_redaction_targets: schemaFor<'search_redaction_targets'>(
    (value): value is ApiCommandArgs<'search_redaction_targets'> =>
      hasStrictShape(value, {
        docId: isString,
        kind: isPdfRedactionSearchKind,
        pattern: isString,
        caseSensitive: isBoolean,
      }),
    isArrayOfPdfRedactionSearchHits
  ),
  inspect_document_metadata: schemaFor<'inspect_document_metadata'>(
    (value): value is ApiCommandArgs<'inspect_document_metadata'> =>
      hasStrictShape(value, { docId: isString }),
    isPdfDocumentMetadata
  ),
  update_document_metadata: schemaFor<'update_document_metadata'>(
    (value): value is ApiCommandArgs<'update_document_metadata'> =>
      hasStrictShape(value, {
        docId: isString,
        updates: isPdfMetadataUpdates,
        outputPath: isString,
      }),
    isPdfMetadataWriteResult
  ),
  scrub_document_metadata: schemaFor<'scrub_document_metadata'>(
    (value): value is ApiCommandArgs<'scrub_document_metadata'> =>
      hasStrictShape(value, { docId: isString, outputPath: isString }),
    isPdfMetadataWriteResult
  ),
  password_protect_pdf: schemaFor<'password_protect_pdf'>(
    (value): value is ApiCommandArgs<'password_protect_pdf'> =>
      hasStrictShape(value, {
        docId: isString,
        options: isPdfPasswordProtectionOptions,
        outputPath: isString,
      }),
    isPdfSecurityOperationResult
  ),
  remove_pdf_password: schemaFor<'remove_pdf_password'>(
    (value): value is ApiCommandArgs<'remove_pdf_password'> =>
      hasStrictShape(value, {
        docId: isString,
        ownerPassword: isNullableString,
        outputPath: isString,
      }),
    isPdfSecurityOperationResult
  ),
  change_pdf_password: schemaFor<'change_pdf_password'>(
    (value): value is ApiCommandArgs<'change_pdf_password'> =>
      hasStrictShape(value, {
        docId: isString,
        currentOwnerPassword: isNullableString,
        options: isPdfPasswordProtectionOptions,
        outputPath: isString,
      }),
    isPdfSecurityOperationResult
  ),
  export_page_as_image: schemaFor<'export_page_as_image'>(
    (value): value is ApiCommandArgs<'export_page_as_image'> =>
      hasStrictShape(value, {
        docId: isString,
        pageIndex: isNumber,
        format: isPdfImageExportFormat,
        dpi: isNumber,
        outputPath: isString,
      }),
    isString
  ),
  export_pages_as_image_batch: schemaFor<'export_pages_as_image_batch'>(
    (value): value is ApiCommandArgs<'export_pages_as_image_batch'> =>
      hasStrictShape(value, {
        docId: isString,
        pageIndices: isNullableArrayOfNumbers,
        format: isPdfImageExportFormat,
        dpi: isNumber,
        outputDir: isString,
        filePrefix: isNullableString,
      }),
    isPdfImageBatchExportResult
  ),
  export_text: schemaFor<'export_text'>(
    (value): value is ApiCommandArgs<'export_text'> =>
      hasStrictShape(
        value,
        { docId: isString, outputPath: isString },
        { includeHiddenText: isBoolean }
      ),
    isString
  ),
  export_text_as_format: schemaFor<'export_text_as_format'>(
    (value): value is ApiCommandArgs<'export_text_as_format'> =>
      hasStrictShape(
        value,
        { docId: isString, format: isPdfTextExportFormat, outputPath: isString },
        { includeHiddenText: isBoolean }
      ),
    isString
  ),
  export_tables_to_csv: schemaFor<'export_tables_to_csv'>(
    (value): value is ApiCommandArgs<'export_tables_to_csv'> =>
      hasStrictShape(
        value,
        { docId: isString, pageIndices: isNullableArrayOfNumbers, outputPath: isString },
        { includeHiddenText: isBoolean }
      ),
    isPdfTableCsvExportResult
  ),
  preview_pdf_tables: schemaFor<'preview_pdf_tables'>(
    (value): value is ApiCommandArgs<'preview_pdf_tables'> =>
      hasStrictShape(value, { docId: isString, jobId: isUuid }, TABLE_REVIEW_OPTIONS) &&
      (value.recognizeMixedPages === undefined || value.ocrLanguage !== undefined),
    isPdfTablePreview
  ),
  save_reviewed_tables: schemaFor<'save_reviewed_tables'>(
    (value): value is ApiCommandArgs<'save_reviewed_tables'> =>
      hasStrictShape(
        value,
        {
          docId: isString,
          jobId: isUuid,
          outputPath: isString,
          expected: (candidate): candidate is PdfTablePreview =>
            isPdfTablePreview(candidate) && candidate.rows.length > 0,
        },
        { ...TABLE_REVIEW_OPTIONS, format: isOneOf('csv', 'xlsx') }
      ) &&
      (value.recognizeMixedPages === undefined || value.ocrLanguage !== undefined),
    isUndefined
  ),
  convert_images_to_pdf: schemaFor<'convert_images_to_pdf'>(
    (value): value is ApiCommandArgs<'convert_images_to_pdf'> =>
      hasStrictShape(value, {
        inputPaths: isArrayOfStrings,
        outputPath: isString,
      }),
    isPdfFileConversionResult
  ),
  convert_text_file_to_pdf: schemaFor<'convert_text_file_to_pdf'>(
    (value): value is ApiCommandArgs<'convert_text_file_to_pdf'> =>
      hasStrictShape(value, {
        inputPath: isString,
        inputFormat: isPdfTextPdfInputFormat,
        outputPath: isString,
      }),
    isPdfFileConversionResult
  ),
  optimize_pdf_lossless: schemaFor<'optimize_pdf_lossless'>(
    (value): value is ApiCommandArgs<'optimize_pdf_lossless'> =>
      hasStrictShape(value, { docId: isString, outputPath: isString }),
    isPdfOptimizationResult
  ),
  export_pdf_to_docx: schemaFor<'export_pdf_to_docx'>(
    (value): value is ApiCommandArgs<'export_pdf_to_docx'> =>
      hasStrictShape(
        value,
        { docId: isString, outputPath: isString },
        {
          includeHiddenText: isBoolean,
          ocrLanguage: isOcrLanguage,
          jobId: isUuid,
          recognizeMixedPages: isBoolean,
        }
      ) &&
      (value.ocrLanguage === undefined) === (value.jobId === undefined) &&
      (value.recognizeMixedPages === undefined || value.ocrLanguage !== undefined),
    isPdfDocxExportResult
  ),
  inspect_pdf_signatures: schemaFor<'inspect_pdf_signatures'>(
    (value): value is ApiCommandArgs<'inspect_pdf_signatures'> =>
      hasStrictShape(value, { docId: isString }),
    isPdfSignatureInspectionResult
  ),
  check_pdfa: schemaFor<'check_pdfa'>(
    (value): value is ApiCommandArgs<'check_pdfa'> => hasStrictShape(value, { docId: isString }),
    isPdfaCheckResult
  ),
  export_pdfa: schemaFor<'export_pdfa'>(
    (value): value is ApiCommandArgs<'export_pdfa'> =>
      hasStrictShape(
        value,
        { docId: isString, outputPath: isString },
        { searchable: isBoolean, preserveText: isBoolean, language: isOcrLanguage }
      ) &&
      !(value.searchable === true && value.preserveText === true) &&
      (value.language === undefined || value.searchable === true),
    isPdfaExportResult
  ),
  run_batch_job: schemaFor<'run_batch_job'>(
    (value): value is ApiCommandArgs<'run_batch_job'> =>
      hasStrictShape(value, { job: isPdfBatchJob }, { protectedPaths: isArrayOfStrings }),
    isPdfBatchJobResult
  ),
  run_batch_plan: schemaFor<'run_batch_plan'>(
    (value): value is ApiCommandArgs<'run_batch_plan'> =>
      hasStrictShape(value, {
        plan: isPdfBatchPlan,
        options: candidate => candidate === null || isPdfBatchRunOptions(candidate),
      }),
    isPdfBatchRunResult
  ),
} as const satisfies DomainCommandSchemas<'pdf'>
