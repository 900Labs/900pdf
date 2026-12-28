import {
  assertBoundaryContractVersion,
  BOUNDARY_CONTRACT_VERSIONS,
} from '$lib/contracts/governance/index.js'

export interface DocumentInfo {
  docId: string
  pageCount: number
  title: string
  author: string
  fileName: string
  fileSize: number
  hasForms: boolean
  hasDigitalSignatures: boolean
  isEncrypted: boolean
  pdfVersion: string
}

export interface RecentFile {
  path: string
  title: string
  lastOpened: string
  pageCount: number
}

export interface PageRange {
  start: number
  end: number
}

export interface PageRender {
  data: string
  width: number
  height: number
}

export interface PageDimensions {
  width: number
  height: number
}

export interface TextBounds {
  x: number
  y: number
  width: number
  height: number
}

export interface PageTextSpan {
  text: string
  bounds: TextBounds
}

export interface PageTextLayer {
  pageIndex: number
  /** Clockwise content orientation. Bounds are already in displayed page points. */
  rotation?: 0 | 90 | 180 | 270
  spans: PageTextSpan[]
}

export interface PdfComparePageSummary {
  pageIndex: number
  leftImageHash: string | null
  rightImageHash: string | null
  imageEqual: boolean
  leftTextHash: string | null
  rightTextHash: string | null
  textEqual: boolean
  leftTextChars: number
  rightTextChars: number
}

export interface PdfCompareSummary {
  leftPath: string
  rightPath: string
  leftPageCount: number
  rightPageCount: number
  comparedPages: number
  pageCountEqual: boolean
  imageEqualPages: number
  textEqualPages: number
  differentPages: number[]
  pages: PdfComparePageSummary[]
}

export type PdfFormFieldType =
  | 'text'
  | 'checkbox'
  | 'radio'
  | 'choice'
  | 'signature'
  | 'unsupported'

export interface PdfFormRect {
  left: number
  bottom: number
  right: number
  top: number
}

export interface PdfFormFieldWidget {
  pageIndex: number
  /** Bounds only cover the visible part of a cropped widget. */
  clipped?: boolean
  /** Clockwise content orientation. Bounds are already in displayed page points. */
  rotation?: 0 | 90 | 180 | 270
  rect: PdfFormRect
  exportValue: string | null
}

export interface PdfFormFieldOption {
  label: string
  value: string
  selected: boolean
}

export interface PdfFormField {
  name: string
  label: string
  fieldType: PdfFormFieldType
  value: string
  readOnly: boolean
  required: boolean
  multiline: boolean
  maxLength: number | null
  options: PdfFormFieldOption[]
  widgets: PdfFormFieldWidget[]
}

export interface PdfFormValueUpdate {
  fieldName: string
  value: string
}

export interface PdfFormSaveResult {
  outputPath: string
  fieldCount: number
}

export interface PdfFlattenBounds {
  x: number
  y: number
  width: number
  height: number
}

export type PdfFlattenPlacementKind =
  | 'signatureText'
  | 'signatureImage'
  | 'initialsText'
  | 'initialsImage'
  | 'stamp'
  | 'watermark'
  | 'text'

export interface PdfFlattenPlacement {
  id: string
  pageIndex: number
  kind: PdfFlattenPlacementKind
  bounds: PdfFlattenBounds
  text: string | null
  imageData: string | null
  color: string | null
  opacity: number | null
}

export type PdfFlattenAnnotationType =
  | 'Highlight'
  | 'Underline'
  | 'Strikethrough'
  | 'FreehandDraw'
  | 'TextNote'
  | 'Rectangle'
  | 'Circle'
  | 'Arrow'
  | 'Stamp'

export interface PdfFlattenAnnotation {
  id: string
  pageIndex: number
  annotationType: PdfFlattenAnnotationType
  color: string
  content: string | null
  bounds: PdfFlattenBounds
  stroke?: { x: number; y: number }[] | null
}

export interface PdfHeaderFooterOptions {
  headerLeft: string | null
  headerCenter: string | null
  headerRight: string | null
  footerLeft: string | null
  footerCenter: string | null
  footerRight: string | null
  includePageNumbers: boolean
  pageNumberFormat: string | null
  fontSize: number
  color: string
  margin: number
}

export type PdfBatesPosition = 'top-left' | 'top-right' | 'bottom-left' | 'bottom-right'

export interface PdfBatesNumberingOptions {
  enabled: boolean
  prefix: string
  suffix: string
  startNumber: number
  digits: number
  position: PdfBatesPosition
  fontSize: number
  color: string
  margin: number
  pageIndices: number[] | null
}

export interface PdfFlattenResult {
  outputPath: string
  placementCount: number
  annotationCount: number
  pageCount: number
}

export interface PdfRedactionBounds {
  x: number
  y: number
  width: number
  height: number
}

export interface PdfRedactionMark {
  pageIndex: number
  bounds: PdfRedactionBounds
}

export interface PdfApplyRedactionsResult {
  outputPath: string
  pageCount: number
  redactedPageCount: number
  redactionCount: number
  rasterizedPageCount: number
}

export type PdfRedactionSearchKind = 'exactText' | 'email' | 'phoneLike' | 'customRegex'

export interface PdfRedactionSearchHit {
  pageIndex: number
  text: string
  bounds: PdfRedactionBounds
}

export interface PdfDocumentMetadata {
  title: string | null
  author: string | null
  subject: string | null
  creator: string | null
  producer: string | null
  creationDate: string | null
  modificationDate: string | null
  pageCount: number
  fileSizeBytes: number
  isEncrypted: boolean
  hasForms: boolean
  pdfVersion: string
}

export interface PdfMetadataUpdates {
  title?: string
  author?: string
  subject?: string
  creator?: string
  producer?: string
  creationDate?: string
  modificationDate?: string
}

export interface PdfMetadataWriteResult {
  outputPath: string
  scrubbed: boolean
  removedObjectCount: number
}

export interface PdfPasswordProtectionOptions {
  userPassword: string | null
  ownerPassword: string | null
  allowPrinting: boolean
  allowCopying: boolean
  allowModification: boolean
}

export interface PdfSecurityOperationResult {
  outputPath: string
  supported: boolean
}

export interface OcrAvailability {
  engine: string
  supported: boolean
  path: string | null
  version: string | null
  languages: string[]
  reason: string | null
}

export type OcrPageClassification = 'text' | 'nearZeroText' | 'imageOnly'

export interface OcrPageAnalysis {
  pageIndex: number
  textCharCount: number
  textWordCount: number
  classification: OcrPageClassification
  needsOcr: boolean
}

export interface OcrAnalysisResult {
  pageCount: number
  minTextChars: number
  scannedPageCount: number
  pages: OcrPageAnalysis[]
}

export interface OcrWordBox {
  text: string
  left: number
  top: number
  width: number
  height: number
  confidence: number | null
}

export interface OcrPageTextResult {
  pageIndex: number
  text: string
  words: OcrWordBox[]
  meanConfidence: number | null
  language: string
  pageSegmentationMode: number | null
  dpi: number
  warnings: string[]
}

export interface OcrTextExportResult {
  outputPath: string
  pageCount: number
  totalCharCount: number
  language: string
  pageSegmentationMode: number | null
}

export interface OcrSearchablePdfResult {
  canceled?: boolean
  outputPath: string | null
  supported: boolean
  reason: string
}

export const PDF_IMAGE_EXPORT_FORMATS = ['png', 'jpeg', 'jpg', 'tiff', 'tif'] as const
export type PdfImageExportFormat = (typeof PDF_IMAGE_EXPORT_FORMATS)[number]

export interface PdfImageBatchExportResult {
  outputDir: string
  files: string[]
  pageCount: number
  format: PdfImageExportFormat
  dpi: number
}

export interface PdfTableCsvExportResult {
  outputPath: string
  pageCount: number
  tableCount: number
  rowCount: number
  /** Original page numbers with no detected rows, in ascending order and counted from 1. */
  pagesWithoutTables: number[]
  bestEffort: boolean
  heuristic: string
}

export interface PdfTablePreviewRow {
  /** Original page, table on that page, and row within that table, all counted from 1. */
  page: number
  table: number
  row: number
  cells: string[]
  uncertain: boolean[]
}

export interface PdfTablePreview {
  /** Opaque identifier of the revision the preview was generated from. */
  sourceRevision: string
  pageCount: number
  rows: PdfTablePreviewRow[]
  pagesWithoutTables: number[]
}

export interface PdfDirectEditBounds {
  x: number
  y: number
  width: number
  height: number
}

export const MAX_PDF_DIRECT_OBJECT_EDITS = 512

export type PdfDirectObjectEdit = {
  pageIndex: number
  objectId: string
} & (
  | { action: 'transform'; bounds: PdfDirectEditBounds }
  | { action: 'delete' }
  | { action: 'replace'; searchText: string; replacementText: string; fontPath?: string }
)

export interface PdfDirectEditTextStyle {
  fontPath?: string | null
  fontSize: number
  color: string
}

export type PdfDirectEditShapeKind = 'rectangle' | 'ellipse' | 'line'

export type PdfDirectEditAddition =
  | {
      kind: 'textBox'
      pageIndex: number
      bounds: PdfDirectEditBounds
      text: string
      style: PdfDirectEditTextStyle
    }
  | {
      kind: 'image'
      pageIndex: number
      bounds: PdfDirectEditBounds
      imageData: string | null
      imagePath: string | null
      altText: string | null
    }
  | {
      kind: 'shape'
      pageIndex: number
      bounds: PdfDirectEditBounds
      shape: PdfDirectEditShapeKind
      strokeColor: string
      fillColor: string | null
      lineWidth: number
    }
  | {
      kind: 'link'
      pageIndex: number
      bounds: PdfDirectEditBounds
      url: string
    }

export interface PdfDirectEditLinkDeletion {
  pageIndex: number
  bounds: PdfDirectEditBounds
  url: string | null
}

export interface PdfDirectEditResult {
  outputPath: string
  addedContentObjectCount: number
  addedLinkAnnotationCount: number
  deletedLinkAnnotationCount: number
  unsupportedDeletionCount: number
  warnings: string[]
}

export interface PdfDirectTextEditResult {
  outputPath: string | null
  supported: boolean
  reason: string
}

export type PdfDirectPageObjectKind = 'text' | 'image' | 'shape' | 'link'

export interface PdfDirectPageObject {
  objectId?: string | null
  kind: PdfDirectPageObjectKind
  pageIndex: number
  bounds: PdfDirectEditBounds | null
  label: string | null
  fontName: string | null
  fontSize: number | null
  color: string | null
  target: string | null
}

export interface PdfDirectPageObjectInspection {
  pageIndex: number
  pageWidth: number
  pageHeight: number
  objects: PdfDirectPageObject[]
  warnings: string[]
}

export type PdfAccessibilityIssueSeverity = 'info' | 'warning' | 'error'

export interface PdfAccessibilityIssue {
  severity: PdfAccessibilityIssueSeverity
  category: string
  message: string
  pageIndex: number | null
  objectKind: string | null
}

export interface PdfPageAccessibilitySummary {
  pageIndex: number
  width: number
  height: number
  textObjectCount: number
  imageObjectCount: number
  imagesWithAltTextCount: number
  linkAnnotationCount: number
  hasCropBox: boolean
  hasBleedBox: boolean
  hasTrimBox: boolean
  hasArtBox: boolean
  warnings: string[]
}

export interface PdfTagTreeNode {
  role: string
  title: string | null
  altText: string | null
  actualText: string | null
  pageIndex: number | null
  childCount: number
  children: PdfTagTreeNode[]
}

export interface PdfTagTreeInspection {
  isTagged: boolean
  hasStructTreeRoot: boolean
  root: PdfTagTreeNode | null
  warnings: string[]
}

export interface PdfAccessibilityReport {
  docId: string
  pageCount: number
  isTagged: boolean
  hasLanguage: boolean
  hasTitle: boolean
  outlineItemCount: number
  linkAnnotationCount: number
  imageObjectCount: number
  imagesWithAltTextCount: number
  pages: PdfPageAccessibilitySummary[]
  issues: PdfAccessibilityIssue[]
  tagTree: PdfTagTreeInspection
  warnings: string[]
}

export interface PdfPageBox {
  name: string
  x: number
  y: number
  width: number
  height: number
  inherited: boolean
}

export interface PdfPageBoxInspection {
  pageIndex: number
  rotation: number
  mediaBox: PdfPageBox | null
  cropBox: PdfPageBox | null
  bleedBox: PdfPageBox | null
  trimBox: PdfPageBox | null
  artBox: PdfPageBox | null
  warnings: string[]
}

export type PdfMeasurementKind = 'distance' | 'perimeter' | 'area'

export interface PdfMeasurementPoint {
  x: number
  y: number
}

export interface PdfMeasurementResult {
  kind: PdfMeasurementKind
  pointCount: number
  distancePoints: number | null
  distanceInches: number | null
  distanceMillimeters: number | null
  areaSquarePoints: number | null
  areaSquareInches: number | null
  areaSquareMillimeters: number | null
  perimeterPoints: number | null
  perimeterInches: number | null
  perimeterMillimeters: number | null
}

export interface PdfFileConversionResult {
  outputPath: string
  pageCount: number
  sourceCount: number
  warnings: string[]
}

export interface PdfOptimizationResult {
  outputPath: string
  quality: string
  beforeBytes: number
  afterBytes: number
  bytesSaved: number
  supported: boolean
  warnings: string[]
}

export interface PdfSignatureInspectionEntry {
  integrity: 'valid' | 'invalid' | 'unsupported'
  coverage: 'entireFile' | 'earlierRevision' | 'unknown'
  certificate: 'current' | 'expired' | 'notYetValid' | 'unknown'
  trust: 'pinned' | 'untrusted' | 'notChecked'
}

export interface PdfSignatureInspectionResult {
  status: 'unsigned' | 'unsupported' | 'unavailable' | 'failed' | 'checked'
  signatures: PdfSignatureInspectionEntry[]
}

export interface PdfaResult {
  status:
    | 'compliant'
    | 'nonCompliant'
    | 'unavailable'
    | 'failed'
    | 'unsupported'
    | 'noText'
    | 'ocrUnavailable'
    | 'preserveUnavailable'
  findings: string[]
  outputPath: string | null
  pageCount: number
}

export type PdfaCheckResult = Omit<PdfaResult, 'status'> & {
  status: Exclude<PdfaResult['status'], 'noText' | 'ocrUnavailable' | 'preserveUnavailable'>
}

export interface PdfDocxExportResult {
  outputPath: string | null
  supported: boolean
  reason: string
  pageCount: number
  pagesWithoutText: number
  pictureCount: number
  ocrPageCount: number
}

export type PdfBatchOperation =
  | {
      kind: 'merge'
      paths: string[]
      outputPath: string
    }
  | {
      kind: 'split'
      path: string
      ranges: PageRange[]
      outputDir: string
    }
  | {
      kind: 'optimize'
      inputPath: string
      outputPath: string
    }
  | {
      kind: 'exportImages'
      inputPath: string
      pageIndices: number[] | null
      format: PdfImageExportFormat
      dpi: number
      outputDir: string
      filePrefix: string | null
    }
  | {
      kind: 'exportText'
      inputPath: string
      format: 'txt' | 'rtf' | 'html' | 'xml' | null
      outputPath: string
      includeHiddenText?: boolean
    }
  | {
      kind: 'exportTables'
      inputPath: string
      pageIndices: number[] | null
      outputPath: string
      includeHiddenText?: boolean
    }
  | {
      kind: 'ocrText'
      inputPath: string
      pageIndices: number[] | null
      language: string | null
      pageSegmentationMode: number | null
      dpi: number | null
      outputPath: string
    }
  | {
      kind: 'redact'
      inputPath: string
      marks: PdfRedactionMark[]
      outputPath: string
    }

export interface PdfBatchJob {
  id: string
  label: string | null
  operation: PdfBatchOperation
}

export interface PdfBatchPlan {
  name: string | null
  jobs: PdfBatchJob[]
}

export interface PdfBatchRunOptions {
  stopOnError: boolean
}

export type PdfBatchJobStatus =
  | 'pending'
  | 'running'
  | 'succeeded'
  | 'failed'
  | 'skipped'
  | 'cancelled'

export interface PdfBatchJobResult {
  id: string
  label: string | null
  kind: string
  status: PdfBatchJobStatus
  outputPaths: string[]
  message: string
  warnings: string[]
  startedAt: string | null
  completedAt: string | null
  durationMs: number
}

export interface PdfBatchRunResult {
  name: string | null
  total: number
  succeeded: number
  failed: number
  skipped: number
  outputPaths: string[]
  jobs: PdfBatchJobResult[]
}

export interface SearchResult {
  pageIndex: number
  text: string
  bounds: TextBounds[]
}

export interface OutlineEntry {
  title: string
  pageIndex: number | null
  level: number
  children: OutlineEntry[]
}

export const PDF_IPC_CONTRACT_VERSION = BOUNDARY_CONTRACT_VERSIONS.apiPdf

export function assertPdfContractVersion(version: number): void {
  assertBoundaryContractVersion('pdf', PDF_IPC_CONTRACT_VERSION, version)
}
