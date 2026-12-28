import type {
  PdfApiCommandMap,
  PdfImageExportFormat,
  PdfTextExportFormat,
  PdfTextPdfInputFormat,
} from '../contracts/commands/pdf.js'
import { createCommandHandler, type ApiCommandRunner } from '../protocol/client.js'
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
  PdfAccessibilityReport,
  PdfBatchJob,
  PdfBatchJobResult,
  PdfBatchPlan,
  PdfBatchRunOptions,
  PdfBatchRunResult,
  PdfDocumentMetadata,
  PdfFlattenResult,
  PdfFormField,
  PdfFormSaveResult,
  PdfFormValueUpdate,
  PdfMetadataWriteResult,
  PageTextLayer,
  PageRange,
  PageRender,
  PdfCompareSummary,
  PdfMeasurementResult,
  PdfPageBoxInspection,
  PdfFileConversionResult,
  PdfImageBatchExportResult,
  PdfOptimizationResult,
  PdfTagTreeInspection,
  PdfTableCsvExportResult,
  PdfTablePreview,
  PdfDocxExportResult,
  PdfaResult,
  PdfSignatureInspectionResult,
  PdfaCheckResult,
  RecentFile,
  SearchResult,
} from './types.js'

export type { PdfImageExportFormat, PdfTextExportFormat, PdfTextPdfInputFormat }
export type RotatePagesRequest = PdfApiCommandMap['rotate_pages']['args']
export type InsertBlankPagesRequest = PdfApiCommandMap['insert_blank_pages']['args']
export type InsertPdfPagesRequest = PdfApiCommandMap['insert_pdf_pages']['args']
export type ReplacePagesFromPdfRequest = PdfApiCommandMap['replace_pages_from_pdf']['args']
export type CropPagesRequest = PdfApiCommandMap['crop_pages']['args']
export type ApplyDirectContentEditsRequest = PdfApiCommandMap['apply_direct_content_edits']['args']
export type ApplyDirectObjectEditsRequest = PdfApiCommandMap['apply_direct_object_edits']['args']
export type ReplaceDirectTextRequest = PdfApiCommandMap['replace_direct_text']['args']
export type EditDirectPageObjectRequest = PdfApiCommandMap['edit_direct_page_object']['args']
export type InspectDirectPageObjectsRequest =
  PdfApiCommandMap['inspect_direct_page_objects']['args']
export type InspectPageBoxesRequest = PdfApiCommandMap['inspect_page_boxes']['args']
export type MeasurePdfGeometryRequest = PdfApiCommandMap['measure_pdf_geometry']['args']
export type SaveFilledFormRequest = PdfApiCommandMap['save_filled_form']['args']
export type FlattenPdfRequest = PdfApiCommandMap['flatten_pdf']['args']
export type ApplyRedactionsRequest = PdfApiCommandMap['apply_redactions']['args']
export type SearchRedactionTargetsRequest = PdfApiCommandMap['search_redaction_targets']['args']
export type UpdateDocumentMetadataRequest = PdfApiCommandMap['update_document_metadata']['args']
export type PasswordProtectPdfRequest = PdfApiCommandMap['password_protect_pdf']['args']
export type RemovePdfPasswordRequest = PdfApiCommandMap['remove_pdf_password']['args']
export type ChangePdfPasswordRequest = PdfApiCommandMap['change_pdf_password']['args']
export type ExportPageAsImageRequest = PdfApiCommandMap['export_page_as_image']['args']
export type ExportPagesAsImageBatchRequest = PdfApiCommandMap['export_pages_as_image_batch']['args']
export type ExportTablesToCsvRequest = PdfApiCommandMap['export_tables_to_csv']['args']
export type PreviewPdfTablesRequest = PdfApiCommandMap['preview_pdf_tables']['args']
export type SaveReviewedTablesRequest = PdfApiCommandMap['save_reviewed_tables']['args']
export type ConvertImagesToPdfRequest = PdfApiCommandMap['convert_images_to_pdf']['args']
export type ConvertTextFileToPdfRequest = PdfApiCommandMap['convert_text_file_to_pdf']['args']
export type OptimizePdfLosslessRequest = PdfApiCommandMap['optimize_pdf_lossless']['args']
export type InspectPdfSignaturesRequest = PdfApiCommandMap['inspect_pdf_signatures']['args']
export type CheckPdfaRequest = PdfApiCommandMap['check_pdfa']['args']
export type ExportPdfaRequest = PdfApiCommandMap['export_pdfa']['args']
export type ExportPdfToDocxRequest = PdfApiCommandMap['export_pdf_to_docx']['args']
export type OcrPageTextRequest = PdfApiCommandMap['ocr_page_text']['args']
export type OcrTextExportRequest = PdfApiCommandMap['export_ocr_text']['args']
export type OcrSearchablePdfExportRequest = PdfApiCommandMap['export_ocr_searchable_pdf']['args']
export type ComparePdfsRequest = PdfApiCommandMap['compare_pdfs']['args']
export type RunBatchJobRequest = PdfApiCommandMap['run_batch_job']['args']
export type RunBatchPlanRequest = PdfApiCommandMap['run_batch_plan']['args']

export interface PdfApiClient {
  openFile(path: string, password?: string): Promise<DocumentInfo>
  closeDocument(docId: string): Promise<void>
  saveFile(
    docId: string,
    outputPath: string,
    acknowledgeSignatureInvalidation?: boolean
  ): Promise<string>
  getRecentFiles(): Promise<RecentFile[]>
  getOutline(docId: string): Promise<OutlineEntry[]>
  renderPage(docId: string, pageIndex: number, dpi: number): Promise<PageRender>
  renderThumbnail(
    docId: string,
    pageIndex: number,
    maxWidth: number,
    omitFormData?: boolean
  ): Promise<string>
  getPageDimensions(docId: string, pageIndex: number): Promise<PageDimensions>
  inspectPdfAccessibility(docId: string): Promise<PdfAccessibilityReport>
  inspectPdfTagTree(docId: string): Promise<PdfTagTreeInspection>
  inspectPageBoxes(request: InspectPageBoxesRequest): Promise<PdfPageBoxInspection>
  measurePdfGeometry(request: MeasurePdfGeometryRequest): Promise<PdfMeasurementResult>
  mergePdfs(paths: string[], outputPath: string): Promise<string>
  splitPdf(path: string, ranges: PageRange[], outputDir: string): Promise<string[]>
  deletePages(docId: string, pageIndices: number[], outputPath: string): Promise<void>
  rotatePages(request: RotatePagesRequest): Promise<void>
  reorderPages(
    docId: string,
    newOrder: number[],
    outputPath: string,
    acknowledgeSignatureInvalidation?: boolean
  ): Promise<DocumentInfo | null>
  extractPages(docId: string, pageIndices: number[], outputPath: string): Promise<void>
  duplicatePages(docId: string, pageIndices: number[], outputPath: string): Promise<void>
  insertBlankPages(request: InsertBlankPagesRequest): Promise<void>
  insertPdfPages(request: InsertPdfPagesRequest): Promise<void>
  replacePagesFromPdf(request: ReplacePagesFromPdfRequest): Promise<void>
  cropPages(request: CropPagesRequest): Promise<void>
  applyDirectContentEdits(
    request: ApplyDirectContentEditsRequest
  ): Promise<PdfApiCommandMap['apply_direct_content_edits']['result']>
  applyDirectObjectEdits(
    request: ApplyDirectObjectEditsRequest
  ): Promise<PdfApiCommandMap['apply_direct_object_edits']['result']>
  replaceDirectText(
    request: ReplaceDirectTextRequest
  ): Promise<PdfApiCommandMap['replace_direct_text']['result']>
  editDirectPageObject(
    request: EditDirectPageObjectRequest
  ): Promise<PdfApiCommandMap['edit_direct_page_object']['result']>
  inspectDirectPageObjects(
    request: InspectDirectPageObjectsRequest
  ): Promise<PdfApiCommandMap['inspect_direct_page_objects']['result']>
  getFormFields(docId: string): Promise<PdfFormField[]>
  saveFilledForm(
    docId: string,
    values: PdfFormValueUpdate[],
    outputPath: string
  ): Promise<PdfFormSaveResult>
  flattenPdf(request: FlattenPdfRequest): Promise<PdfFlattenResult>
  applyRedactions(request: ApplyRedactionsRequest): Promise<PdfApplyRedactionsResult>
  searchRedactionTargets(
    request: SearchRedactionTargetsRequest
  ): Promise<PdfApiCommandMap['search_redaction_targets']['result']>
  inspectDocumentMetadata(docId: string): Promise<PdfDocumentMetadata>
  updateDocumentMetadata(request: UpdateDocumentMetadataRequest): Promise<PdfMetadataWriteResult>
  scrubDocumentMetadata(docId: string, outputPath: string): Promise<PdfMetadataWriteResult>
  passwordProtectPdf(
    request: PasswordProtectPdfRequest
  ): Promise<PdfApiCommandMap['password_protect_pdf']['result']>
  removePdfPassword(
    request: RemovePdfPasswordRequest
  ): Promise<PdfApiCommandMap['remove_pdf_password']['result']>
  changePdfPassword(
    request: ChangePdfPasswordRequest
  ): Promise<PdfApiCommandMap['change_pdf_password']['result']>
  searchDocument(
    docId: string,
    query: string,
    caseSensitive?: boolean,
    requestSequence?: number
  ): Promise<SearchResult[]>
  extractPageText(docId: string, pageIndex: number): Promise<string>
  extractPageTextLayer(docId: string, pageIndex: number): Promise<PageTextLayer>
  comparePdfs(request: ComparePdfsRequest): Promise<PdfCompareSummary>
  inspectOcrAvailability(): Promise<OcrAvailability>
  analyzeOcrPages(docId: string, minTextChars?: number | null): Promise<OcrAnalysisResult>
  ocrPageText(request: OcrPageTextRequest): Promise<OcrPageTextResult>
  exportOcrText(request: OcrTextExportRequest): Promise<OcrTextExportResult>
  exportOcrSearchablePdf(request: OcrSearchablePdfExportRequest): Promise<OcrSearchablePdfResult>
  cancelOcrSearchablePdf(jobId: string): Promise<boolean>
  exportPageAsImage(request: ExportPageAsImageRequest): Promise<string>
  exportPagesAsImageBatch(
    request: ExportPagesAsImageBatchRequest
  ): Promise<PdfImageBatchExportResult>
  exportText(docId: string, outputPath: string, includeHiddenText?: boolean): Promise<string>
  exportTextAsFormat(
    docId: string,
    format: PdfTextExportFormat,
    outputPath: string,
    includeHiddenText?: boolean
  ): Promise<string>
  exportTablesToCsv(request: ExportTablesToCsvRequest): Promise<PdfTableCsvExportResult>
  previewPdfTables(request: PreviewPdfTablesRequest): Promise<PdfTablePreview>
  saveReviewedTables(request: SaveReviewedTablesRequest): Promise<void>
  convertImagesToPdf(request: ConvertImagesToPdfRequest): Promise<PdfFileConversionResult>
  convertTextFileToPdf(request: ConvertTextFileToPdfRequest): Promise<PdfFileConversionResult>
  optimizePdfLossless(request: OptimizePdfLosslessRequest): Promise<PdfOptimizationResult>
  exportPdfToDocx(request: ExportPdfToDocxRequest): Promise<PdfDocxExportResult>
  inspectPdfSignatures(request: InspectPdfSignaturesRequest): Promise<PdfSignatureInspectionResult>
  checkPdfa(request: CheckPdfaRequest): Promise<PdfaCheckResult>
  exportPdfa(request: ExportPdfaRequest): Promise<PdfaResult>
  runBatchJob(job: PdfBatchJob, protectedPaths?: string[]): Promise<PdfBatchJobResult>
  runBatchPlan(plan: PdfBatchPlan, options?: PdfBatchRunOptions | null): Promise<PdfBatchRunResult>
}

export function createPdfApiClient(runner?: ApiCommandRunner): PdfApiClient {
  return {
    openFile: createCommandHandler(
      'open_file',
      (path: string, password?: string) => ({ path, password: password ?? null }),
      runner
    ),
    closeDocument: createCommandHandler('close_document', (docId: string) => ({ docId }), runner),
    saveFile: createCommandHandler(
      'save_file',
      (docId: string, outputPath: string, acknowledgeSignatureInvalidation?: boolean) => ({
        docId,
        outputPath,
        ...(acknowledgeSignatureInvalidation ? { acknowledgeSignatureInvalidation } : {}),
      }),
      runner
    ),
    getRecentFiles: createCommandHandler('get_recent_files', () => undefined, runner),
    getOutline: createCommandHandler('get_outline', (docId: string) => ({ docId }), runner),
    renderPage: createCommandHandler(
      'render_page',
      (docId: string, pageIndex: number, dpi: number) => ({ docId, pageIndex, dpi }),
      runner
    ),
    renderThumbnail: createCommandHandler(
      'render_thumbnail',
      (docId: string, pageIndex: number, maxWidth: number, omitFormData?: boolean) => ({
        docId,
        pageIndex,
        maxWidth,
        ...(omitFormData ? { omitFormData } : {}),
      }),
      runner
    ),
    getPageDimensions: createCommandHandler(
      'get_page_dimensions',
      (docId: string, pageIndex: number) => ({ docId, pageIndex }),
      runner
    ),
    inspectPdfAccessibility: createCommandHandler(
      'inspect_pdf_accessibility',
      (docId: string) => ({ docId }),
      runner
    ),
    inspectPdfTagTree: createCommandHandler(
      'inspect_pdf_tag_tree',
      (docId: string) => ({ docId }),
      runner
    ),
    inspectPageBoxes: createCommandHandler(
      'inspect_page_boxes',
      (request: InspectPageBoxesRequest) => request,
      runner
    ),
    measurePdfGeometry: createCommandHandler(
      'measure_pdf_geometry',
      (request: MeasurePdfGeometryRequest) => request,
      runner
    ),
    mergePdfs: createCommandHandler(
      'merge_pdfs',
      (paths: string[], outputPath: string) => ({ paths, outputPath }),
      runner
    ),
    splitPdf: createCommandHandler(
      'split_pdf',
      (path: string, ranges: PageRange[], outputDir: string) => ({ path, ranges, outputDir }),
      runner
    ),
    deletePages: createCommandHandler(
      'delete_pages',
      (docId: string, pageIndices: number[], outputPath: string) => ({
        docId,
        pageIndices,
        outputPath,
      }),
      runner
    ),
    rotatePages: createCommandHandler(
      'rotate_pages',
      (request: RotatePagesRequest) => request,
      runner
    ),
    reorderPages: createCommandHandler(
      'reorder_pages',
      (
        docId: string,
        newOrder: number[],
        outputPath: string,
        acknowledgeSignatureInvalidation?: boolean
      ) => ({
        docId,
        newOrder,
        outputPath,
        ...(acknowledgeSignatureInvalidation ? { acknowledgeSignatureInvalidation } : {}),
      }),
      runner
    ),
    extractPages: createCommandHandler(
      'extract_pages',
      (docId: string, pageIndices: number[], outputPath: string) => ({
        docId,
        pageIndices,
        outputPath,
      }),
      runner
    ),
    duplicatePages: createCommandHandler(
      'duplicate_pages',
      (docId: string, pageIndices: number[], outputPath: string) => ({
        docId,
        pageIndices,
        outputPath,
      }),
      runner
    ),
    insertBlankPages: createCommandHandler(
      'insert_blank_pages',
      (request: InsertBlankPagesRequest) => request,
      runner
    ),
    insertPdfPages: createCommandHandler(
      'insert_pdf_pages',
      (request: InsertPdfPagesRequest) => request,
      runner
    ),
    replacePagesFromPdf: createCommandHandler(
      'replace_pages_from_pdf',
      (request: ReplacePagesFromPdfRequest) => request,
      runner
    ),
    cropPages: createCommandHandler('crop_pages', (request: CropPagesRequest) => request, runner),
    applyDirectContentEdits: createCommandHandler(
      'apply_direct_content_edits',
      (request: ApplyDirectContentEditsRequest) => request,
      runner
    ),
    applyDirectObjectEdits: createCommandHandler(
      'apply_direct_object_edits',
      (request: ApplyDirectObjectEditsRequest) => request,
      runner
    ),
    replaceDirectText: createCommandHandler(
      'replace_direct_text',
      (request: ReplaceDirectTextRequest) => request,
      runner
    ),
    editDirectPageObject: createCommandHandler(
      'edit_direct_page_object',
      (request: EditDirectPageObjectRequest) => request,
      runner
    ),
    inspectDirectPageObjects: createCommandHandler(
      'inspect_direct_page_objects',
      (request: InspectDirectPageObjectsRequest) => request,
      runner
    ),
    getFormFields: createCommandHandler('get_form_fields', (docId: string) => ({ docId }), runner),
    saveFilledForm: createCommandHandler(
      'save_filled_form',
      (docId: string, values: PdfFormValueUpdate[], outputPath: string) => ({
        docId,
        values,
        outputPath,
      }),
      runner
    ),
    flattenPdf: createCommandHandler(
      'flatten_pdf',
      (request: FlattenPdfRequest) => request,
      runner
    ),
    applyRedactions: createCommandHandler(
      'apply_redactions',
      (request: ApplyRedactionsRequest) => request,
      runner
    ),
    searchRedactionTargets: createCommandHandler(
      'search_redaction_targets',
      (request: SearchRedactionTargetsRequest) => request,
      runner
    ),
    inspectDocumentMetadata: createCommandHandler(
      'inspect_document_metadata',
      (docId: string) => ({ docId }),
      runner
    ),
    updateDocumentMetadata: createCommandHandler(
      'update_document_metadata',
      (request: UpdateDocumentMetadataRequest) => request,
      runner
    ),
    scrubDocumentMetadata: createCommandHandler(
      'scrub_document_metadata',
      (docId: string, outputPath: string) => ({ docId, outputPath }),
      runner
    ),
    passwordProtectPdf: createCommandHandler(
      'password_protect_pdf',
      (request: PasswordProtectPdfRequest) => request,
      runner
    ),
    removePdfPassword: createCommandHandler(
      'remove_pdf_password',
      (request: RemovePdfPasswordRequest) => request,
      runner
    ),
    changePdfPassword: createCommandHandler(
      'change_pdf_password',
      (request: ChangePdfPasswordRequest) => request,
      runner
    ),
    searchDocument: createCommandHandler(
      'search_document',
      (docId: string, query: string, caseSensitive = false, requestSequence?: number) => ({
        docId,
        query,
        caseSensitive,
        ...(requestSequence === undefined ? {} : { requestSequence }),
      }),
      runner
    ),
    extractPageText: createCommandHandler(
      'extract_page_text',
      (docId: string, pageIndex: number) => ({ docId, pageIndex }),
      runner
    ),
    extractPageTextLayer: createCommandHandler(
      'extract_page_text_layer',
      (docId: string, pageIndex: number) => ({ docId, pageIndex }),
      runner
    ),
    comparePdfs: createCommandHandler(
      'compare_pdfs',
      (request: ComparePdfsRequest) => request,
      runner
    ),
    inspectOcrAvailability: createCommandHandler(
      'inspect_ocr_availability',
      () => undefined,
      runner
    ),
    analyzeOcrPages: createCommandHandler(
      'analyze_ocr_pages',
      (docId: string, minTextChars: number | null = null) => ({ docId, minTextChars }),
      runner
    ),
    ocrPageText: createCommandHandler(
      'ocr_page_text',
      (request: OcrPageTextRequest) => request,
      runner
    ),
    exportOcrText: createCommandHandler(
      'export_ocr_text',
      (request: OcrTextExportRequest) => request,
      runner
    ),
    exportOcrSearchablePdf: createCommandHandler(
      'export_ocr_searchable_pdf',
      (request: OcrSearchablePdfExportRequest) => request,
      runner
    ),
    cancelOcrSearchablePdf: createCommandHandler(
      'cancel_ocr_searchable_pdf',
      (jobId: string) => ({ jobId }),
      runner
    ),
    exportPageAsImage: createCommandHandler(
      'export_page_as_image',
      (request: ExportPageAsImageRequest) => request,
      runner
    ),
    exportPagesAsImageBatch: createCommandHandler(
      'export_pages_as_image_batch',
      (request: ExportPagesAsImageBatchRequest) => request,
      runner
    ),
    exportText: createCommandHandler(
      'export_text',
      (docId: string, outputPath: string, includeHiddenText?: boolean) => ({
        docId,
        outputPath,
        ...(includeHiddenText === undefined ? {} : { includeHiddenText }),
      }),
      runner
    ),
    exportTextAsFormat: createCommandHandler(
      'export_text_as_format',
      (
        docId: string,
        format: PdfTextExportFormat,
        outputPath: string,
        includeHiddenText?: boolean
      ) => ({
        docId,
        format,
        outputPath,
        ...(includeHiddenText === undefined ? {} : { includeHiddenText }),
      }),
      runner
    ),
    exportTablesToCsv: createCommandHandler(
      'export_tables_to_csv',
      ({ includeHiddenText, ...request }: ExportTablesToCsvRequest) => ({
        ...request,
        ...(includeHiddenText === undefined ? {} : { includeHiddenText }),
      }),
      runner
    ),
    previewPdfTables: createCommandHandler(
      'preview_pdf_tables',
      (request: PreviewPdfTablesRequest) => request,
      runner
    ),
    saveReviewedTables: createCommandHandler(
      'save_reviewed_tables',
      (request: SaveReviewedTablesRequest) => request,
      runner
    ),
    convertImagesToPdf: createCommandHandler(
      'convert_images_to_pdf',
      (request: ConvertImagesToPdfRequest) => request,
      runner
    ),
    convertTextFileToPdf: createCommandHandler(
      'convert_text_file_to_pdf',
      (request: ConvertTextFileToPdfRequest) => request,
      runner
    ),
    optimizePdfLossless: createCommandHandler(
      'optimize_pdf_lossless',
      (request: OptimizePdfLosslessRequest) => request,
      runner
    ),
    exportPdfToDocx: createCommandHandler(
      'export_pdf_to_docx',
      (request: ExportPdfToDocxRequest) => request,
      runner
    ),
    inspectPdfSignatures: createCommandHandler(
      'inspect_pdf_signatures',
      (request: InspectPdfSignaturesRequest) => request,
      runner
    ),
    checkPdfa: createCommandHandler('check_pdfa', (request: CheckPdfaRequest) => request, runner),
    exportPdfa: createCommandHandler(
      'export_pdfa',
      (request: ExportPdfaRequest) => request,
      runner
    ),
    runBatchJob: createCommandHandler(
      'run_batch_job',
      (job: PdfBatchJob, protectedPaths?: string[]) =>
        protectedPaths === undefined ? { job } : { job, protectedPaths },
      runner
    ),
    runBatchPlan: createCommandHandler(
      'run_batch_plan',
      (plan: PdfBatchPlan, options: PdfBatchRunOptions | null = null) => ({ plan, options }),
      runner
    ),
  }
}

const pdfApiClient = createPdfApiClient()

export const {
  closeDocument,
  cropPages,
  deletePages,
  duplicatePages,
  applyRedactions,
  applyDirectContentEdits,
  applyDirectObjectEdits,
  changePdfPassword,
  convertImagesToPdf,
  convertTextFileToPdf,
  exportPageAsImage,
  exportPagesAsImageBatch,
  exportPdfToDocx,
  inspectPdfSignatures,
  checkPdfa,
  exportPdfa,
  exportText,
  exportTextAsFormat,
  exportTablesToCsv,
  previewPdfTables,
  saveReviewedTables,
  exportOcrSearchablePdf,
  cancelOcrSearchablePdf,
  exportOcrText,
  extractPages,
  extractPageText,
  extractPageTextLayer,
  comparePdfs,
  flattenPdf,
  inspectDocumentMetadata,
  getOutline,
  getFormFields,
  getPageDimensions,
  getRecentFiles,
  inspectPdfAccessibility,
  inspectPdfTagTree,
  inspectPageBoxes,
  editDirectPageObject,
  inspectDirectPageObjects,
  inspectOcrAvailability,
  measurePdfGeometry,
  mergePdfs,
  analyzeOcrPages,
  ocrPageText,
  openFile,
  optimizePdfLossless,
  renderPage,
  renderThumbnail,
  reorderPages,
  insertBlankPages,
  insertPdfPages,
  replacePagesFromPdf,
  replaceDirectText,
  passwordProtectPdf,
  removePdfPassword,
  rotatePages,
  runBatchJob,
  runBatchPlan,
  saveFile,
  saveFilledForm,
  searchDocument,
  searchRedactionTargets,
  scrubDocumentMetadata,
  splitPdf,
  updateDocumentMetadata,
} = pdfApiClient
