import type {
  DocumentInfo,
  OcrAnalysisResult,
  OcrAvailability,
  OcrPageTextResult,
  OcrSearchablePdfResult,
  OcrTextExportResult,
  OutlineEntry,
  PageDimensions,
  PdfApplyRedactionsResult,
  PdfBatchJob,
  PdfBatchJobResult,
  PdfBatchPlan,
  PdfBatchRunOptions,
  PdfBatchRunResult,
  PdfBatesNumberingOptions,
  PdfDocumentMetadata,
  PdfDirectEditAddition,
  PdfDirectEditBounds,
  PdfDirectEditLinkDeletion,
  PdfDirectEditResult,
  PdfDirectObjectEdit,
  PdfDirectPageObjectInspection,
  PdfDirectTextEditResult,
  PdfAccessibilityReport,
  PdfFileConversionResult,
  PdfFlattenAnnotation,
  PdfFlattenPlacement,
  PdfFlattenResult,
  PdfFormField,
  PdfFormSaveResult,
  PdfFormValueUpdate,
  PdfHeaderFooterOptions,
  PdfMetadataUpdates,
  PdfMetadataWriteResult,
  PdfMeasurementKind,
  PdfMeasurementPoint,
  PdfMeasurementResult,
  PdfImageBatchExportResult,
  PdfImageExportFormat,
  PdfOptimizationResult,
  PdfPageBoxInspection,
  PdfPasswordProtectionOptions,
  PdfRedactionMark,
  PdfRedactionSearchHit,
  PdfRedactionSearchKind,
  PdfSecurityOperationResult,
  PdfTagTreeInspection,
  PdfTableCsvExportResult,
  PdfTablePreview,
  PdfDocxExportResult,
  PdfaResult,
  PdfSignatureInspectionResult,
  PdfaCheckResult,
  PageRange,
  PageRender,
  PageTextLayer,
  PdfCompareSummary,
  RecentFile,
  SearchResult,
} from '../pdf/types.js'

export { PDF_IMAGE_EXPORT_FORMATS, type PdfImageExportFormat } from '../pdf/types.js'

export const PDF_TEXT_EXPORT_FORMATS = ['txt', 'rtf', 'html', 'xml'] as const
export type PdfTextExportFormat = (typeof PDF_TEXT_EXPORT_FORMATS)[number]

export const PDF_TEXT_PDF_INPUT_FORMATS = ['txt', 'markdown', 'html'] as const
export type PdfTextPdfInputFormat = (typeof PDF_TEXT_PDF_INPUT_FORMATS)[number]

export const PDF_ROTATION_DEGREES = [90, 180, 270] as const
export type PdfRotationDegrees = (typeof PDF_ROTATION_DEGREES)[number]

export interface PdfCropMargins {
  top: number
  right: number
  bottom: number
  left: number
}

export type OcrPageTextRequest = {
  docId: string
  pageIndex: number
  language: string | null
  pageSegmentationMode: number | null
  dpi: number | null
}

export type OcrTextExportRequest = {
  docId: string
  pageIndices: number[] | null
  language: string | null
  pageSegmentationMode: number | null
  dpi: number | null
  outputPath: string
}

export type OcrSearchablePdfExportRequest = {
  jobId?: string
  docId: string
  pageIndices: number[] | null
  language: string | null
  pageSegmentationMode: number | null
  outputPath: string | null
  mixedPages?: boolean
}

type PdfTableReviewOptions = { docId: string; jobId: string; includeHiddenText?: boolean } & (
  | { ocrLanguage?: never; recognizeMixedPages?: never }
  | { ocrLanguage: string; recognizeMixedPages?: boolean }
)

export interface PdfApiCommandMap {
  open_file: {
    args: { path: string; password: string | null }
    result: DocumentInfo
  }
  close_document: {
    args: { docId: string }
    result: void
  }
  save_file: {
    args: { docId: string; outputPath: string; acknowledgeSignatureInvalidation?: boolean }
    result: string
  }
  get_recent_files: {
    args: undefined
    result: RecentFile[]
  }
  get_outline: {
    args: { docId: string }
    result: OutlineEntry[]
  }
  render_page: {
    args: { docId: string; pageIndex: number; dpi: number }
    result: PageRender
  }
  render_thumbnail: {
    args: { docId: string; pageIndex: number; maxWidth: number; omitFormData?: boolean }
    result: string
  }
  get_page_dimensions: {
    args: { docId: string; pageIndex: number }
    result: PageDimensions
  }
  inspect_pdf_accessibility: {
    args: { docId: string }
    result: PdfAccessibilityReport
  }
  inspect_pdf_tag_tree: {
    args: { docId: string }
    result: PdfTagTreeInspection
  }
  inspect_page_boxes: {
    args: { docId: string; pageIndex: number }
    result: PdfPageBoxInspection
  }
  measure_pdf_geometry: {
    args: { kind: PdfMeasurementKind; points: PdfMeasurementPoint[] }
    result: PdfMeasurementResult
  }
  merge_pdfs: {
    args: { paths: string[]; outputPath: string }
    result: string
  }
  split_pdf: {
    args: { path: string; ranges: PageRange[]; outputDir: string }
    result: string[]
  }
  delete_pages: {
    args: { docId: string; pageIndices: number[]; outputPath: string }
    result: void
  }
  rotate_pages: {
    args: { docId: string; pageIndices: number[]; degrees: PdfRotationDegrees; outputPath: string }
    result: void
  }
  reorder_pages: {
    args: {
      docId: string
      newOrder: number[]
      outputPath: string
      acknowledgeSignatureInvalidation?: boolean
    }
    result: DocumentInfo | null
  }
  extract_pages: {
    args: { docId: string; pageIndices: number[]; outputPath: string }
    result: void
  }
  duplicate_pages: {
    args: { docId: string; pageIndices: number[]; outputPath: string }
    result: void
  }
  insert_blank_pages: {
    args: {
      docId: string
      afterPageIndex: number | null
      count: number
      width: number | null
      height: number | null
      outputPath: string
    }
    result: void
  }
  insert_pdf_pages: {
    args: {
      docId: string
      sourcePath: string
      sourcePageIndices: number[] | null
      afterPageIndex: number | null
      outputPath: string
    }
    result: void
  }
  replace_pages_from_pdf: {
    args: {
      docId: string
      targetPageIndices: number[]
      sourcePath: string
      sourcePageIndices: number[] | null
      outputPath: string
    }
    result: void
  }
  crop_pages: {
    args: { docId: string; pageIndices: number[]; margins: PdfCropMargins; outputPath: string }
    result: void
  }
  apply_direct_content_edits: {
    args: {
      docId: string
      additions: PdfDirectEditAddition[]
      linkDeletions: PdfDirectEditLinkDeletion[]
      outputPath: string
    }
    result: PdfDirectEditResult
  }
  replace_direct_text: {
    args: {
      docId: string
      pageIndex: number
      bounds: PdfDirectEditBounds | null
      searchText: string
      replacementText: string
      outputPath: string
      fontPath?: string
    }
    result: PdfDirectTextEditResult
  }
  edit_direct_page_object: {
    args: {
      docId: string
      pageIndex: number
      objectId: string
      outputPath: string
    } & ({ action: 'transform'; bounds: PdfDirectEditBounds } | { action: 'delete'; bounds: null })
    result: PdfDirectTextEditResult
  }
  apply_direct_object_edits: {
    args: { docId: string; edits: PdfDirectObjectEdit[]; outputPath: string }
    result: PdfDirectTextEditResult
  }
  inspect_direct_page_objects: {
    args: { docId: string; pageIndex: number }
    result: PdfDirectPageObjectInspection
  }
  get_form_fields: {
    args: { docId: string }
    result: PdfFormField[]
  }
  save_filled_form: {
    args: { docId: string; values: PdfFormValueUpdate[]; outputPath: string }
    result: PdfFormSaveResult
  }
  flatten_pdf: {
    args: {
      docId: string
      placements: PdfFlattenPlacement[]
      annotations: PdfFlattenAnnotation[]
      headerFooter: PdfHeaderFooterOptions | null
      bates: PdfBatesNumberingOptions | null
      outputPath: string
    }
    result: PdfFlattenResult
  }
  search_document: {
    args: { docId: string; query: string; caseSensitive: boolean; requestSequence?: number }
    result: SearchResult[]
  }
  extract_page_text: {
    args: { docId: string; pageIndex: number }
    result: string
  }
  extract_page_text_layer: {
    args: { docId: string; pageIndex: number }
    result: PageTextLayer
  }
  compare_pdfs: {
    args: { leftPath: string; rightPath: string; dpi: number | null }
    result: PdfCompareSummary
  }
  inspect_ocr_availability: {
    args: undefined
    result: OcrAvailability
  }
  analyze_ocr_pages: {
    args: { docId: string; minTextChars: number | null }
    result: OcrAnalysisResult
  }
  ocr_page_text: {
    args: OcrPageTextRequest
    result: OcrPageTextResult
  }
  export_ocr_text: {
    args: OcrTextExportRequest
    result: OcrTextExportResult
  }
  export_ocr_searchable_pdf: {
    args: OcrSearchablePdfExportRequest
    result: OcrSearchablePdfResult
  }
  cancel_ocr_searchable_pdf: {
    args: { jobId: string }
    result: boolean
  }
  apply_redactions: {
    args: { docId: string; marks: PdfRedactionMark[]; outputPath: string }
    result: PdfApplyRedactionsResult
  }
  search_redaction_targets: {
    args: {
      docId: string
      kind: PdfRedactionSearchKind
      pattern: string
      caseSensitive: boolean
    }
    result: PdfRedactionSearchHit[]
  }
  inspect_document_metadata: {
    args: { docId: string }
    result: PdfDocumentMetadata
  }
  update_document_metadata: {
    args: { docId: string; updates: PdfMetadataUpdates; outputPath: string }
    result: PdfMetadataWriteResult
  }
  scrub_document_metadata: {
    args: { docId: string; outputPath: string }
    result: PdfMetadataWriteResult
  }
  password_protect_pdf: {
    args: { docId: string; options: PdfPasswordProtectionOptions; outputPath: string }
    result: PdfSecurityOperationResult
  }
  remove_pdf_password: {
    args: { docId: string; ownerPassword: string | null; outputPath: string }
    result: PdfSecurityOperationResult
  }
  change_pdf_password: {
    args: {
      docId: string
      currentOwnerPassword: string | null
      options: PdfPasswordProtectionOptions
      outputPath: string
    }
    result: PdfSecurityOperationResult
  }
  export_page_as_image: {
    args: {
      docId: string
      pageIndex: number
      format: PdfImageExportFormat
      dpi: number
      outputPath: string
    }
    result: string
  }
  export_pages_as_image_batch: {
    args: {
      docId: string
      pageIndices: number[] | null
      format: PdfImageExportFormat
      dpi: number
      outputDir: string
      filePrefix: string | null
    }
    result: PdfImageBatchExportResult
  }
  export_text: {
    args: { docId: string; outputPath: string; includeHiddenText?: boolean }
    result: string
  }
  export_text_as_format: {
    args: {
      docId: string
      format: PdfTextExportFormat
      outputPath: string
      includeHiddenText?: boolean
    }
    result: string
  }
  export_tables_to_csv: {
    args: {
      docId: string
      pageIndices: number[] | null
      outputPath: string
      includeHiddenText?: boolean
    }
    result: PdfTableCsvExportResult
  }
  preview_pdf_tables: {
    args: PdfTableReviewOptions
    result: PdfTablePreview
  }
  save_reviewed_tables: {
    args: PdfTableReviewOptions & {
      expected: PdfTablePreview
      outputPath: string
      format?: 'csv' | 'xlsx'
    }
    result: void
  }
  convert_images_to_pdf: {
    args: { inputPaths: string[]; outputPath: string }
    result: PdfFileConversionResult
  }
  convert_text_file_to_pdf: {
    args: { inputPath: string; inputFormat: PdfTextPdfInputFormat; outputPath: string }
    result: PdfFileConversionResult
  }
  optimize_pdf_lossless: {
    args: { docId: string; outputPath: string }
    result: PdfOptimizationResult
  }
  export_pdf_to_docx: {
    args: { docId: string; outputPath: string; includeHiddenText?: boolean } & (
      | { ocrLanguage?: never; jobId?: never; recognizeMixedPages?: never }
      | { ocrLanguage: string; jobId: string; recognizeMixedPages?: boolean }
    )
    result: PdfDocxExportResult
  }
  inspect_pdf_signatures: {
    args: { docId: string }
    result: PdfSignatureInspectionResult
  }
  check_pdfa: {
    args: { docId: string }
    result: PdfaCheckResult
  }
  export_pdfa: {
    args: { docId: string; outputPath: string } & (
      | { searchable?: boolean; preserveText?: false; language?: never }
      | { searchable: true; preserveText?: false; language: string }
      | { searchable?: false; preserveText?: boolean; language?: never }
    )
    result: PdfaResult
  }
  run_batch_job: {
    args: { job: PdfBatchJob; protectedPaths?: string[] }
    result: PdfBatchJobResult
  }
  run_batch_plan: {
    args: { plan: PdfBatchPlan; options: PdfBatchRunOptions | null }
    result: PdfBatchRunResult
  }
}

export const PDF_COMMANDS = [
  'open_file',
  'close_document',
  'save_file',
  'get_recent_files',
  'get_outline',
  'render_page',
  'render_thumbnail',
  'get_page_dimensions',
  'inspect_pdf_accessibility',
  'inspect_pdf_tag_tree',
  'inspect_page_boxes',
  'measure_pdf_geometry',
  'merge_pdfs',
  'split_pdf',
  'delete_pages',
  'rotate_pages',
  'reorder_pages',
  'extract_pages',
  'duplicate_pages',
  'insert_blank_pages',
  'insert_pdf_pages',
  'replace_pages_from_pdf',
  'crop_pages',
  'apply_direct_content_edits',
  'replace_direct_text',
  'edit_direct_page_object',
  'apply_direct_object_edits',
  'inspect_direct_page_objects',
  'get_form_fields',
  'save_filled_form',
  'flatten_pdf',
  'search_document',
  'extract_page_text',
  'extract_page_text_layer',
  'compare_pdfs',
  'inspect_ocr_availability',
  'analyze_ocr_pages',
  'ocr_page_text',
  'export_ocr_text',
  'export_ocr_searchable_pdf',
  'cancel_ocr_searchable_pdf',
  'apply_redactions',
  'search_redaction_targets',
  'inspect_document_metadata',
  'update_document_metadata',
  'scrub_document_metadata',
  'password_protect_pdf',
  'remove_pdf_password',
  'change_pdf_password',
  'export_page_as_image',
  'export_pages_as_image_batch',
  'export_text',
  'export_text_as_format',
  'export_tables_to_csv',
  'preview_pdf_tables',
  'save_reviewed_tables',
  'convert_images_to_pdf',
  'convert_text_file_to_pdf',
  'optimize_pdf_lossless',
  'export_pdf_to_docx',
  'inspect_pdf_signatures',
  'check_pdfa',
  'export_pdfa',
  'run_batch_job',
  'run_batch_plan',
] as const satisfies readonly (keyof PdfApiCommandMap)[]
