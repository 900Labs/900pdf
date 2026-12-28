import {
  ANNOTATION_STATUS_LITERALS,
  ANNOTATION_TYPE_LITERALS,
  type Annotation,
  type AnnotationBounds,
  type AnnotationInput,
  type AnnotationReply,
  type AnnotationReplyInput,
  type AnnotationUpdate,
} from '../../../../contracts/commands/annotations.js'
import type { Bookmark } from '../../../../contracts/commands/bookmarks.js'
import { PDF_IMAGE_EXPORT_FORMATS } from '../../../../contracts/pdf/types.js'
import type {
  DocumentInfo,
  OcrAnalysisResult,
  OcrAvailability,
  OcrPageAnalysis,
  OcrPageTextResult,
  OcrSearchablePdfResult,
  OcrTextExportResult,
  OcrWordBox,
  OutlineEntry,
  PageDimensions,
  PdfFormField,
  PdfFormFieldOption,
  PdfFormFieldWidget,
  PdfFormRect,
  PdfFormSaveResult,
  PdfFormValueUpdate,
  PageRange,
  PageRender,
  PageTextLayer,
  PageTextSpan,
  PdfBatchJob,
  PdfBatchJobResult,
  PdfBatchOperation,
  PdfBatchPlan,
  PdfBatchRunOptions,
  PdfBatchRunResult,
  PdfComparePageSummary,
  PdfCompareSummary,
  PdfBatesNumberingOptions,
  PdfApplyRedactionsResult,
  PdfDocumentMetadata,
  PdfDirectEditAddition,
  PdfDirectEditBounds,
  PdfDirectEditLinkDeletion,
  PdfDirectPageObject,
  PdfDirectPageObjectInspection,
  PdfDirectEditResult,
  PdfDirectEditTextStyle,
  PdfDirectTextEditResult,
  PdfAccessibilityIssue,
  PdfAccessibilityReport,
  PdfFileConversionResult,
  PdfFlattenAnnotation,
  PdfFlattenBounds,
  PdfFlattenPlacement,
  PdfFlattenResult,
  PdfHeaderFooterOptions,
  PdfMetadataUpdates,
  PdfMetadataWriteResult,
  PdfMeasurementPoint,
  PdfMeasurementResult,
  PdfImageBatchExportResult,
  PdfOptimizationResult,
  PdfPageAccessibilitySummary,
  PdfPageBox,
  PdfPageBoxInspection,
  PdfPasswordProtectionOptions,
  PdfRedactionMark,
  PdfRedactionSearchHit,
  PdfSecurityOperationResult,
  PdfTagTreeInspection,
  PdfTagTreeNode,
  PdfTableCsvExportResult,
  PdfTablePreview,
  PdfTablePreviewRow,
  PdfDocxExportResult,
  PdfSignatureInspectionResult,
  RecentFile,
  SearchResult,
  TextBounds,
} from '../../../../contracts/pdf/types.js'
import {
  hasShape,
  hasStrictShape,
  isArrayOf,
  isBoolean,
  isNullableString,
  isNumber,
  isOneOf,
  isString,
  isUuid,
  type RuntimeValidator,
} from '../../guards.js'

export function isStringRecord(value: unknown): value is Record<string, string> {
  return hasShape(value, {}) && Object.values(value).every(isString)
}

export function isAnnotationBounds(value: unknown): value is AnnotationBounds {
  return hasShape(value, {
    x: isNumber,
    y: isNumber,
    width: isNumber,
    height: isNumber,
  })
}

export function isAnnotationReply(value: unknown): value is AnnotationReply {
  return hasShape(value, {
    id: isString,
    annotationId: isString,
    author: isString,
    content: isString,
    createdAt: isString,
  })
}

const isStrokePoint = (value: unknown) => hasShape(value, { x: isNumber, y: isNumber })
const isStroke = (value: unknown) => isArrayOf(value, isStrokePoint)

export function isAnnotation(value: unknown): value is Annotation {
  return hasShape(
    value,
    {
      id: isString,
      docId: isString,
      pageIndex: isNumber,
      annotationType: isOneOf(...ANNOTATION_TYPE_LITERALS),
      status: isOneOf(...ANNOTATION_STATUS_LITERALS),
      color: isString,
      content: isNullableString,
      bounds: isAnnotationBounds,
      replies: candidate => isArrayOf(candidate, isAnnotationReply),
      createdAt: isString,
      updatedAt: isString,
    },
    { stroke: candidate => candidate === null || isStroke(candidate) }
  )
}

export function isAnnotationInput(value: unknown): value is AnnotationInput {
  return hasShape(
    value,
    {
      pageIndex: isNumber,
      annotationType: isOneOf(...ANNOTATION_TYPE_LITERALS),
      bounds: isAnnotationBounds,
    },
    {
      status: isOneOf(...ANNOTATION_STATUS_LITERALS),
      color: isString,
      content: isString,
      stroke: isStroke,
    }
  )
}

export function isAnnotationUpdate(value: unknown): value is AnnotationUpdate {
  return hasShape(
    value,
    {},
    {
      status: isOneOf(...ANNOTATION_STATUS_LITERALS),
      color: isString,
      content: isNullableString,
      bounds: isAnnotationBounds,
      stroke: isStroke,
    }
  )
}

export function isAnnotationReplyInput(value: unknown): value is AnnotationReplyInput {
  return hasShape(value, { content: isString }, { author: isString })
}

export function isBookmark(value: unknown): value is Bookmark {
  return hasShape(value, {
    id: isString,
    docId: isString,
    pageIndex: isNumber,
    label: isString,
    createdAt: isString,
  })
}

export function isDocumentInfo(value: unknown): value is DocumentInfo {
  return hasShape(value, {
    docId: isString,
    pageCount: isNumber,
    title: isString,
    author: isString,
    fileName: isString,
    fileSize: isNumber,
    hasForms: isBoolean,
    hasDigitalSignatures: isBoolean,
    isEncrypted: isBoolean,
    pdfVersion: isString,
  })
}

export function isRecentFile(value: unknown): value is RecentFile {
  return hasShape(value, {
    path: isString,
    title: isString,
    lastOpened: isString,
    pageCount: isNumber,
  })
}

export function isPageRender(value: unknown): value is PageRender {
  return hasShape(value, {
    data: isString,
    width: isNumber,
    height: isNumber,
  })
}

export function isPageDimensions(value: unknown): value is PageDimensions {
  return hasShape(value, {
    width: isNumber,
    height: isNumber,
  })
}

export function isTextBounds(value: unknown): value is TextBounds {
  return hasShape(value, {
    x: isNumber,
    y: isNumber,
    width: isNumber,
    height: isNumber,
  })
}

export function isPageTextSpan(value: unknown): value is PageTextSpan {
  return hasShape(value, {
    text: isString,
    bounds: isTextBounds,
  })
}

export function isPageTextLayer(value: unknown): value is PageTextLayer {
  return hasShape(
    value,
    {
      pageIndex: isNumber,
      spans: (candidate): candidate is PageTextSpan[] => isArrayOf(candidate, isPageTextSpan),
    },
    { rotation: isOneOf(0, 90, 180, 270) }
  )
}

export function isPdfComparePageSummary(value: unknown): value is PdfComparePageSummary {
  return hasShape(value, {
    pageIndex: isNumber,
    leftImageHash: candidate => candidate === null || isString(candidate),
    rightImageHash: candidate => candidate === null || isString(candidate),
    imageEqual: isBoolean,
    leftTextHash: candidate => candidate === null || isString(candidate),
    rightTextHash: candidate => candidate === null || isString(candidate),
    textEqual: isBoolean,
    leftTextChars: isNumber,
    rightTextChars: isNumber,
  })
}

export function isPdfCompareSummary(value: unknown): value is PdfCompareSummary {
  return hasShape(value, {
    leftPath: isString,
    rightPath: isString,
    leftPageCount: isNumber,
    rightPageCount: isNumber,
    comparedPages: isNumber,
    pageCountEqual: isBoolean,
    imageEqualPages: isNumber,
    textEqualPages: isNumber,
    differentPages: candidate => isArrayOf(candidate, isNumber),
    pages: candidate => isArrayOf(candidate, isPdfComparePageSummary),
  })
}

export function isPdfFormRect(value: unknown): value is PdfFormRect {
  return hasShape(value, {
    left: isNumber,
    bottom: isNumber,
    right: isNumber,
    top: isNumber,
  })
}

export function isPdfFormFieldWidget(value: unknown): value is PdfFormFieldWidget {
  return hasShape(
    value,
    {
      pageIndex: isNumber,
      rect: isPdfFormRect,
      exportValue: candidate => candidate === null || isString(candidate),
    },
    { rotation: isOneOf(0, 90, 180, 270), clipped: isBoolean }
  )
}

export function isPdfFormFieldOption(value: unknown): value is PdfFormFieldOption {
  return hasShape(value, {
    label: isString,
    value: isString,
    selected: isBoolean,
  })
}

export function isPdfFormField(value: unknown): value is PdfFormField {
  return hasShape(value, {
    name: isString,
    label: isString,
    fieldType: isOneOf('text', 'checkbox', 'radio', 'choice', 'signature', 'unsupported'),
    value: isString,
    readOnly: isBoolean,
    required: isBoolean,
    multiline: isBoolean,
    maxLength: candidate => candidate === null || isNumber(candidate),
    options: candidate => isArrayOf(candidate, isPdfFormFieldOption),
    widgets: candidate => isArrayOf(candidate, isPdfFormFieldWidget),
  })
}

export function isPdfFormValueUpdate(value: unknown): value is PdfFormValueUpdate {
  return hasShape(value, {
    fieldName: isString,
    value: isString,
  })
}

export function isPdfFormSaveResult(value: unknown): value is PdfFormSaveResult {
  return hasShape(value, {
    outputPath: isString,
    fieldCount: isNumber,
  })
}

export function isPdfFlattenBounds(value: unknown): value is PdfFlattenBounds {
  return hasShape(value, {
    x: isNumber,
    y: isNumber,
    width: isNumber,
    height: isNumber,
  })
}

export function isPdfFlattenPlacement(value: unknown): value is PdfFlattenPlacement {
  return hasShape(value, {
    id: isString,
    pageIndex: isNumber,
    kind: isOneOf(
      'signatureText',
      'signatureImage',
      'initialsText',
      'initialsImage',
      'stamp',
      'watermark',
      'text'
    ),
    bounds: isPdfFlattenBounds,
    text: candidate => candidate === null || isString(candidate),
    imageData: candidate => candidate === null || isString(candidate),
    color: candidate => candidate === null || isString(candidate),
    opacity: candidate => candidate === null || isNumber(candidate),
  })
}

export function isPdfFlattenAnnotation(value: unknown): value is PdfFlattenAnnotation {
  return hasShape(
    value,
    {
      id: isString,
      pageIndex: isNumber,
      annotationType: isOneOf(
        'Highlight',
        'Underline',
        'Strikethrough',
        'FreehandDraw',
        'TextNote',
        'Rectangle',
        'Circle',
        'Arrow',
        'Stamp'
      ),
      color: isString,
      content: candidate => candidate === null || isString(candidate),
      bounds: isPdfFlattenBounds,
    },
    { stroke: candidate => candidate === null || isStroke(candidate) }
  )
}

export function isPdfDirectEditBounds(value: unknown): value is PdfDirectEditBounds {
  return hasShape(value, {
    x: isNumber,
    y: isNumber,
    width: isNumber,
    height: isNumber,
  })
}

export function isPdfDirectEditTextStyle(value: unknown): value is PdfDirectEditTextStyle {
  return hasShape(
    value,
    {
      fontSize: isNumber,
      color: isString,
    },
    { fontPath: isNullableString }
  )
}

export function isPdfDirectEditAddition(value: unknown): value is PdfDirectEditAddition {
  return (
    hasShape(value, {
      kind: isOneOf('textBox'),
      pageIndex: isNumber,
      bounds: isPdfDirectEditBounds,
      text: isString,
      style: isPdfDirectEditTextStyle,
    }) ||
    hasShape(value, {
      kind: isOneOf('image'),
      pageIndex: isNumber,
      bounds: isPdfDirectEditBounds,
      imageData: candidate => candidate === null || isString(candidate),
      imagePath: candidate => candidate === null || isString(candidate),
      altText: candidate => candidate === null || isString(candidate),
    }) ||
    hasShape(value, {
      kind: isOneOf('shape'),
      pageIndex: isNumber,
      bounds: isPdfDirectEditBounds,
      shape: isOneOf('rectangle', 'ellipse', 'line'),
      strokeColor: isString,
      fillColor: candidate => candidate === null || isString(candidate),
      lineWidth: isNumber,
    }) ||
    hasShape(value, {
      kind: isOneOf('link'),
      pageIndex: isNumber,
      bounds: isPdfDirectEditBounds,
      url: isString,
    })
  )
}

export function isPdfDirectEditLinkDeletion(value: unknown): value is PdfDirectEditLinkDeletion {
  return hasShape(value, {
    pageIndex: isNumber,
    bounds: isPdfDirectEditBounds,
    url: candidate => candidate === null || isString(candidate),
  })
}

export function isPdfDirectEditResult(value: unknown): value is PdfDirectEditResult {
  return hasShape(value, {
    outputPath: isString,
    addedContentObjectCount: isNumber,
    addedLinkAnnotationCount: isNumber,
    deletedLinkAnnotationCount: isNumber,
    unsupportedDeletionCount: isNumber,
    warnings: candidate => isArrayOf(candidate, isString),
  })
}

export function isPdfDirectTextEditResult(value: unknown): value is PdfDirectTextEditResult {
  return hasShape(value, {
    outputPath: candidate => candidate === null || isString(candidate),
    supported: isBoolean,
    reason: isString,
  })
}

export function isPdfDirectPageObject(value: unknown): value is PdfDirectPageObject {
  return hasShape(
    value,
    {
      kind: isOneOf('text', 'image', 'shape', 'link'),
      pageIndex: isNumber,
      bounds: candidate => candidate === null || isPdfDirectEditBounds(candidate),
      label: candidate => candidate === null || isString(candidate),
      fontName: candidate => candidate === null || isString(candidate),
      fontSize: candidate => candidate === null || isNumber(candidate),
      color: candidate => candidate === null || isString(candidate),
      target: candidate => candidate === null || isString(candidate),
    },
    { objectId: isNullableString }
  )
}

export function isPdfDirectPageObjectInspection(
  value: unknown
): value is PdfDirectPageObjectInspection {
  return hasShape(value, {
    pageIndex: isNumber,
    pageWidth: isNumber,
    pageHeight: isNumber,
    objects: candidate => isArrayOf(candidate, isPdfDirectPageObject),
    warnings: candidate => isArrayOf(candidate, isString),
  })
}

export function isPdfAccessibilityIssue(value: unknown): value is PdfAccessibilityIssue {
  return hasShape(value, {
    severity: isOneOf('info', 'warning', 'error'),
    category: isString,
    message: isString,
    pageIndex: candidate => candidate === null || isNumber(candidate),
    objectKind: candidate => candidate === null || isString(candidate),
  })
}

export function isPdfPageAccessibilitySummary(
  value: unknown
): value is PdfPageAccessibilitySummary {
  return hasShape(value, {
    pageIndex: isNumber,
    width: isNumber,
    height: isNumber,
    textObjectCount: isNumber,
    imageObjectCount: isNumber,
    imagesWithAltTextCount: isNumber,
    linkAnnotationCount: isNumber,
    hasCropBox: isBoolean,
    hasBleedBox: isBoolean,
    hasTrimBox: isBoolean,
    hasArtBox: isBoolean,
    warnings: candidate => isArrayOf(candidate, isString),
  })
}

export function isPdfTagTreeNode(value: unknown): value is PdfTagTreeNode {
  if (
    !hasShape(value, {
      role: isString,
      title: candidate => candidate === null || isString(candidate),
      altText: candidate => candidate === null || isString(candidate),
      actualText: candidate => candidate === null || isString(candidate),
      pageIndex: candidate => candidate === null || isNumber(candidate),
      childCount: isNumber,
    })
  ) {
    return false
  }

  return isArrayOf(value.children, isPdfTagTreeNode)
}

export function isPdfTagTreeInspection(value: unknown): value is PdfTagTreeInspection {
  return hasShape(value, {
    isTagged: isBoolean,
    hasStructTreeRoot: isBoolean,
    root: candidate => candidate === null || isPdfTagTreeNode(candidate),
    warnings: candidate => isArrayOf(candidate, isString),
  })
}

export function isPdfAccessibilityReport(value: unknown): value is PdfAccessibilityReport {
  return hasShape(value, {
    docId: isString,
    pageCount: isNumber,
    isTagged: isBoolean,
    hasLanguage: isBoolean,
    hasTitle: isBoolean,
    outlineItemCount: isNumber,
    linkAnnotationCount: isNumber,
    imageObjectCount: isNumber,
    imagesWithAltTextCount: isNumber,
    pages: candidate => isArrayOf(candidate, isPdfPageAccessibilitySummary),
    issues: candidate => isArrayOf(candidate, isPdfAccessibilityIssue),
    tagTree: isPdfTagTreeInspection,
    warnings: candidate => isArrayOf(candidate, isString),
  })
}

export function isPdfPageBox(value: unknown): value is PdfPageBox {
  return hasShape(value, {
    name: isString,
    x: isNumber,
    y: isNumber,
    width: isNumber,
    height: isNumber,
    inherited: isBoolean,
  })
}

export function isPdfPageBoxInspection(value: unknown): value is PdfPageBoxInspection {
  return hasShape(value, {
    pageIndex: isNumber,
    rotation: isNumber,
    mediaBox: candidate => candidate === null || isPdfPageBox(candidate),
    cropBox: candidate => candidate === null || isPdfPageBox(candidate),
    bleedBox: candidate => candidate === null || isPdfPageBox(candidate),
    trimBox: candidate => candidate === null || isPdfPageBox(candidate),
    artBox: candidate => candidate === null || isPdfPageBox(candidate),
    warnings: candidate => isArrayOf(candidate, isString),
  })
}

export function isPdfMeasurementPoint(value: unknown): value is PdfMeasurementPoint {
  return hasShape(value, {
    x: isNumber,
    y: isNumber,
  })
}

export function isPdfMeasurementResult(value: unknown): value is PdfMeasurementResult {
  return hasShape(value, {
    kind: isOneOf('distance', 'perimeter', 'area'),
    pointCount: isNumber,
    distancePoints: candidate => candidate === null || isNumber(candidate),
    distanceInches: candidate => candidate === null || isNumber(candidate),
    distanceMillimeters: candidate => candidate === null || isNumber(candidate),
    areaSquarePoints: candidate => candidate === null || isNumber(candidate),
    areaSquareInches: candidate => candidate === null || isNumber(candidate),
    areaSquareMillimeters: candidate => candidate === null || isNumber(candidate),
    perimeterPoints: candidate => candidate === null || isNumber(candidate),
    perimeterInches: candidate => candidate === null || isNumber(candidate),
    perimeterMillimeters: candidate => candidate === null || isNumber(candidate),
  })
}

export function isPdfHeaderFooterOptions(value: unknown): value is PdfHeaderFooterOptions {
  const nullableString = (candidate: unknown): candidate is string | null =>
    candidate === null || isString(candidate)
  return hasShape(value, {
    headerLeft: nullableString,
    headerCenter: nullableString,
    headerRight: nullableString,
    footerLeft: nullableString,
    footerCenter: nullableString,
    footerRight: nullableString,
    includePageNumbers: isBoolean,
    pageNumberFormat: nullableString,
    fontSize: isNumber,
    color: isString,
    margin: isNumber,
  })
}

export function isPdfBatesNumberingOptions(value: unknown): value is PdfBatesNumberingOptions {
  return hasShape(value, {
    enabled: isBoolean,
    prefix: isString,
    suffix: isString,
    startNumber: isNumber,
    digits: isNumber,
    position: isOneOf('top-left', 'top-right', 'bottom-left', 'bottom-right'),
    fontSize: isNumber,
    color: isString,
    margin: isNumber,
    pageIndices: candidate => candidate === null || isArrayOf(candidate, isNumber),
  })
}

export function isPdfFlattenResult(value: unknown): value is PdfFlattenResult {
  return hasShape(value, {
    outputPath: isString,
    placementCount: isNumber,
    annotationCount: isNumber,
    pageCount: isNumber,
  })
}

export function isPdfRedactionMark(value: unknown): value is PdfRedactionMark {
  return hasShape(value, {
    pageIndex: isNumber,
    bounds: isPdfFlattenBounds,
  })
}

export function isPdfApplyRedactionsResult(value: unknown): value is PdfApplyRedactionsResult {
  return hasShape(value, {
    outputPath: isString,
    pageCount: isNumber,
    redactedPageCount: isNumber,
    redactionCount: isNumber,
    rasterizedPageCount: isNumber,
  })
}

export function isPdfRedactionSearchHit(value: unknown): value is PdfRedactionSearchHit {
  return hasShape(value, {
    pageIndex: isNumber,
    text: isString,
    bounds: isPdfFlattenBounds,
  })
}

export function isPdfDocumentMetadata(value: unknown): value is PdfDocumentMetadata {
  const nullableString = (candidate: unknown): candidate is string | null =>
    candidate === null || isString(candidate)
  return hasShape(value, {
    title: nullableString,
    author: nullableString,
    subject: nullableString,
    creator: nullableString,
    producer: nullableString,
    creationDate: nullableString,
    modificationDate: nullableString,
    pageCount: isNumber,
    fileSizeBytes: isNumber,
    isEncrypted: isBoolean,
    hasForms: isBoolean,
    pdfVersion: isString,
  })
}

export function isPdfMetadataUpdates(value: unknown): value is PdfMetadataUpdates {
  return hasShape(
    value,
    {},
    {
      title: isString,
      author: isString,
      subject: isString,
      creator: isString,
      producer: isString,
      creationDate: isString,
      modificationDate: isString,
    }
  )
}

export function isPdfMetadataWriteResult(value: unknown): value is PdfMetadataWriteResult {
  return hasShape(value, {
    outputPath: isString,
    scrubbed: isBoolean,
    removedObjectCount: isNumber,
  })
}

export function isPdfPasswordProtectionOptions(
  value: unknown
): value is PdfPasswordProtectionOptions {
  return hasShape(value, {
    userPassword: candidate => candidate === null || isString(candidate),
    ownerPassword: candidate => candidate === null || isString(candidate),
    allowPrinting: isBoolean,
    allowCopying: isBoolean,
    allowModification: isBoolean,
  })
}

export function isPdfSecurityOperationResult(value: unknown): value is PdfSecurityOperationResult {
  return hasShape(value, {
    outputPath: isString,
    supported: isBoolean,
  })
}

export function isOcrAvailability(value: unknown): value is OcrAvailability {
  return hasShape(value, {
    engine: isString,
    supported: isBoolean,
    path: candidate => candidate === null || isString(candidate),
    version: candidate => candidate === null || isString(candidate),
    languages: candidate => isArrayOf(candidate, isString),
    reason: candidate => candidate === null || isString(candidate),
  })
}

export function isOcrPageAnalysis(value: unknown): value is OcrPageAnalysis {
  return hasShape(value, {
    pageIndex: isNumber,
    textCharCount: isNumber,
    textWordCount: isNumber,
    classification: isOneOf('text', 'nearZeroText', 'imageOnly'),
    needsOcr: isBoolean,
  })
}

export function isOcrAnalysisResult(value: unknown): value is OcrAnalysisResult {
  return hasShape(value, {
    pageCount: isNumber,
    minTextChars: isNumber,
    scannedPageCount: isNumber,
    pages: candidate => isArrayOf(candidate, isOcrPageAnalysis),
  })
}

export function isOcrWordBox(value: unknown): value is OcrWordBox {
  return hasShape(value, {
    text: isString,
    left: isNumber,
    top: isNumber,
    width: isNumber,
    height: isNumber,
    confidence: candidate => candidate === null || isNumber(candidate),
  })
}

export function isOcrPageTextResult(value: unknown): value is OcrPageTextResult {
  return hasShape(value, {
    pageIndex: isNumber,
    text: isString,
    words: candidate => isArrayOf(candidate, isOcrWordBox),
    meanConfidence: candidate => candidate === null || isNumber(candidate),
    language: isString,
    pageSegmentationMode: candidate => candidate === null || isNumber(candidate),
    dpi: isNumber,
    warnings: candidate => isArrayOf(candidate, isString),
  })
}

export function isOcrTextExportResult(value: unknown): value is OcrTextExportResult {
  return hasShape(value, {
    outputPath: isString,
    pageCount: isNumber,
    totalCharCount: isNumber,
    language: isString,
    pageSegmentationMode: candidate => candidate === null || isNumber(candidate),
  })
}

export function isOcrSearchablePdfResult(value: unknown): value is OcrSearchablePdfResult {
  return hasShape(
    value,
    {
      outputPath: candidate => candidate === null || isString(candidate),
      supported: isBoolean,
      reason: isString,
    },
    { canceled: isBoolean }
  )
}

export function isPdfImageBatchExportResult(value: unknown): value is PdfImageBatchExportResult {
  return hasShape(value, {
    outputDir: isString,
    files: candidate => isArrayOf(candidate, isString),
    pageCount: isNumber,
    format: isOneOf(...PDF_IMAGE_EXPORT_FORMATS),
    dpi: isNumber,
  })
}

function isCount(candidate: unknown): candidate is number {
  return isNumber(candidate) && Number.isSafeInteger(candidate) && candidate >= 0
}

function isAscendingPageNumbers(candidate: unknown): candidate is number[] {
  if (!Array.isArray(candidate)) return false
  let previous = 0
  for (const page of candidate) {
    if (!Number.isSafeInteger(page) || page <= previous) return false
    previous = page
  }
  return true
}

export function isPdfTableCsvExportResult(value: unknown): value is PdfTableCsvExportResult {
  if (
    !hasShape(value, {
      outputPath: isString,
      pageCount: isCount,
      tableCount: isCount,
      rowCount: isCount,
      pagesWithoutTables: isAscendingPageNumbers,
      bestEffort: isBoolean,
      heuristic: isString,
    })
  )
    return false
  const result = value as unknown as PdfTableCsvExportResult
  const pagesWithTables = result.pageCount - result.pagesWithoutTables.length
  if (pagesWithTables < 0) return false
  return pagesWithTables === 0
    ? result.tableCount === 0 && result.rowCount === 0
    : result.tableCount >= pagesWithTables && result.rowCount >= result.tableCount
}

const MAX_TABLE_PREVIEW_PAGES = 1_000
const MAX_TABLE_PREVIEW_ROWS = 5_000
const MAX_TABLE_PREVIEW_COLUMNS = 128
const MAX_TABLE_PREVIEW_CELL_BYTES = 4_096
const MAX_TABLE_PREVIEW_TEXT_BYTES = 2 * 1024 * 1024

function isPositiveInteger(value: unknown): value is number {
  return isCount(value) && value > 0
}

function isTablePreviewRow(value: unknown): value is PdfTablePreviewRow {
  if (
    !hasStrictShape(value, {
      page: isPositiveInteger,
      table: isPositiveInteger,
      row: isPositiveInteger,
      cells: Array.isArray,
      uncertain: Array.isArray,
    })
  )
    return false

  const { cells, uncertain } = value as unknown as PdfTablePreviewRow
  if (
    cells.length < 2 ||
    cells.length > MAX_TABLE_PREVIEW_COLUMNS ||
    cells.length !== uncertain.length
  )
    return false

  for (let column = 0; column < cells.length; column++) {
    const cell = cells[column]
    if (
      !isString(cell) ||
      cell.length > MAX_TABLE_PREVIEW_CELL_BYTES ||
      !isBoolean(uncertain[column])
    )
      return false
  }
  return true
}

export function isPdfTablePreview(value: unknown): value is PdfTablePreview {
  if (
    !hasStrictShape(value, {
      sourceRevision: isUuid,
      pageCount: (candidate): candidate is number =>
        isPositiveInteger(candidate) && candidate <= MAX_TABLE_PREVIEW_PAGES,
      rows: (candidate): candidate is unknown[] =>
        Array.isArray(candidate) && candidate.length <= MAX_TABLE_PREVIEW_ROWS,
      pagesWithoutTables: (candidate): candidate is number[] =>
        Array.isArray(candidate) &&
        candidate.length <= MAX_TABLE_PREVIEW_PAGES &&
        isAscendingPageNumbers(candidate),
    })
  )
    return false

  const { pageCount, rows, pagesWithoutTables } = value as unknown as PdfTablePreview
  const missing = new Set(pagesWithoutTables)
  if (pagesWithoutTables.some(page => page > pageCount)) return false

  const encoder = new TextEncoder()
  let textBytes = 0
  let pagesWithTables = 0
  let previousPage = 0
  let previousTable = 0
  let previousRow = 0

  for (const entry of rows) {
    if (!isTablePreviewRow(entry)) return false
    const { page, table, row, cells } = entry
    if (page < previousPage || page > pageCount) return false
    if (page !== previousPage) {
      if (missing.has(page) || table !== 1 || row !== 1) return false
      pagesWithTables++
    } else if (table !== previousTable) {
      if (table !== previousTable + 1 || row !== 1) return false
    } else if (row !== previousRow + 1) {
      return false
    }
    previousPage = page
    previousTable = table
    previousRow = row

    for (const cell of cells) {
      const bytes = cell.length === 0 ? 0 : encoder.encode(cell).length
      textBytes += bytes
      if (bytes > MAX_TABLE_PREVIEW_CELL_BYTES || textBytes > MAX_TABLE_PREVIEW_TEXT_BYTES)
        return false
    }
  }

  return pagesWithTables + missing.size === pageCount
}

export function isPdfFileConversionResult(value: unknown): value is PdfFileConversionResult {
  return hasShape(value, {
    outputPath: isString,
    pageCount: isNumber,
    sourceCount: isNumber,
    warnings: candidate => isArrayOf(candidate, isString),
  })
}

export function isPdfOptimizationResult(value: unknown): value is PdfOptimizationResult {
  return hasShape(value, {
    outputPath: isString,
    quality: isString,
    beforeBytes: isNumber,
    afterBytes: isNumber,
    bytesSaved: isNumber,
    supported: isBoolean,
    warnings: candidate => isArrayOf(candidate, isString),
  })
}

export function isPdfSignatureInspectionResult(
  value: unknown
): value is PdfSignatureInspectionResult {
  if (
    !hasStrictShape(value, {
      status: isOneOf('unsigned', 'unsupported', 'unavailable', 'failed', 'checked'),
      signatures: (candidate): candidate is PdfSignatureInspectionResult['signatures'] =>
        Array.isArray(candidate) &&
        candidate.length <= 8 &&
        isArrayOf(candidate, entry =>
          hasStrictShape(entry, {
            integrity: isOneOf('valid', 'invalid', 'unsupported'),
            coverage: isOneOf('entireFile', 'earlierRevision', 'unknown'),
            certificate: isOneOf('current', 'expired', 'notYetValid', 'unknown'),
            trust: isOneOf('pinned', 'untrusted', 'notChecked'),
          })
        ),
    })
  )
    return false
  const result = value as unknown as PdfSignatureInspectionResult
  return result.status === 'checked'
    ? result.signatures.length >= 1 &&
        result.signatures.every(entry => {
          if (entry.integrity === 'valid')
            return entry.coverage !== 'unknown' && entry.certificate !== 'unknown'
          if (entry.integrity === 'invalid') return entry.trust === 'notChecked'
          return entry.certificate === 'unknown' && entry.trust === 'notChecked'
        })
    : result.signatures.length === 0
}

export function isPdfDocxExportResult(value: unknown): value is PdfDocxExportResult {
  if (
    !hasShape(value, {
      outputPath: candidate => candidate === null || isString(candidate),
      supported: isBoolean,
      reason: isString,
      pageCount: isCount,
      pagesWithoutText: isCount,
      pictureCount: isCount,
      ocrPageCount: isCount,
    })
  )
    return false
  const result = value as unknown as PdfDocxExportResult
  const pagesWithText = result.pageCount - result.pagesWithoutText
  if (result.ocrPageCount > pagesWithText) return false
  return result.supported
    ? typeof result.outputPath === 'string' &&
        /\.docx$/i.test(result.outputPath) &&
        pagesWithText > 0
    : result.outputPath === null && result.pictureCount === 0 && result.ocrPageCount === 0
}

function isNullableArrayOfNumbers(value: unknown): value is number[] | null {
  return value === null || isArrayOf(value, isNumber)
}

function isPdfBatchOperation(value: unknown): value is PdfBatchOperation {
  if (!hasShape(value, { kind: isString })) return false

  switch (value.kind) {
    case 'merge':
      return hasShape(value, {
        kind: isOneOf('merge'),
        paths: candidate => isArrayOf(candidate, isString),
        outputPath: isString,
      })
    case 'split':
      return hasShape(value, {
        kind: isOneOf('split'),
        path: isString,
        ranges: candidate => isArrayOf(candidate, isPageRange),
        outputDir: isString,
      })
    case 'optimize':
      return hasShape(value, {
        kind: isOneOf('optimize'),
        inputPath: isString,
        outputPath: isString,
      })
    case 'exportImages':
      return hasShape(value, {
        kind: isOneOf('exportImages'),
        inputPath: isString,
        pageIndices: isNullableArrayOfNumbers,
        format: isOneOf(...PDF_IMAGE_EXPORT_FORMATS),
        dpi: isNumber,
        outputDir: isString,
        filePrefix: isNullableString,
      })
    case 'exportText':
      return hasShape(
        value,
        {
          kind: isOneOf('exportText'),
          inputPath: isString,
          format: candidate =>
            candidate === null || isOneOf('txt', 'rtf', 'html', 'xml')(candidate),
          outputPath: isString,
        },
        { includeHiddenText: isBoolean }
      )
    case 'exportTables':
      return hasShape(
        value,
        {
          kind: isOneOf('exportTables'),
          inputPath: isString,
          pageIndices: isNullableArrayOfNumbers,
          outputPath: isString,
        },
        { includeHiddenText: isBoolean }
      )
    case 'ocrText':
      return hasShape(value, {
        kind: isOneOf('ocrText'),
        inputPath: isString,
        pageIndices: isNullableArrayOfNumbers,
        language: isNullableString,
        pageSegmentationMode: candidate => candidate === null || isNumber(candidate),
        dpi: candidate => candidate === null || isNumber(candidate),
        outputPath: isString,
      })
    case 'redact':
      return hasShape(value, {
        kind: isOneOf('redact'),
        inputPath: isString,
        marks: candidate => isArrayOf(candidate, isPdfRedactionMark),
        outputPath: isString,
      })
    default:
      return false
  }
}

export function isPdfBatchJob(value: unknown): value is PdfBatchJob {
  return hasShape(value, {
    id: isString,
    label: isNullableString,
    operation: isPdfBatchOperation,
  })
}

export function isPdfBatchPlan(value: unknown): value is PdfBatchPlan {
  return hasShape(value, {
    name: isNullableString,
    jobs: candidate => isArrayOf(candidate, isPdfBatchJob),
  })
}

export function isPdfBatchRunOptions(value: unknown): value is PdfBatchRunOptions {
  return hasShape(value, {
    stopOnError: isBoolean,
  })
}

export function isPdfBatchJobResult(value: unknown): value is PdfBatchJobResult {
  return hasShape(value, {
    id: isString,
    label: isNullableString,
    kind: isString,
    status: isOneOf('pending', 'running', 'succeeded', 'failed', 'skipped', 'cancelled'),
    outputPaths: candidate => isArrayOf(candidate, isString),
    message: isString,
    warnings: candidate => isArrayOf(candidate, isString),
    startedAt: isNullableString,
    completedAt: isNullableString,
    durationMs: isNumber,
  })
}

export function isPdfBatchRunResult(value: unknown): value is PdfBatchRunResult {
  return hasShape(value, {
    name: isNullableString,
    total: isNumber,
    succeeded: isNumber,
    failed: isNumber,
    skipped: isNumber,
    outputPaths: candidate => isArrayOf(candidate, isString),
    jobs: candidate => isArrayOf(candidate, isPdfBatchJobResult),
  })
}

export function isSearchResult(value: unknown): value is SearchResult {
  return hasShape(value, {
    pageIndex: isNumber,
    text: isString,
    bounds: (candidate): candidate is TextBounds[] => isArrayOf(candidate, isTextBounds),
  })
}

export function isOutlineEntry(value: unknown): value is OutlineEntry {
  if (
    !hasShape(value, {
      title: isString,
      pageIndex: candidate => candidate === null || isNumber(candidate),
      level: isNumber,
    })
  ) {
    return false
  }

  return isArrayOf(value.children, isOutlineEntry)
}

export function isPageRange(value: unknown): value is PageRange {
  return hasShape(value, {
    start: isNumber,
    end: isNumber,
  })
}

export const isArrayOfNumbers: RuntimeValidator<number[]> = value => isArrayOf(value, isNumber)
export const isArrayOfStrings: RuntimeValidator<string[]> = value => isArrayOf(value, isString)
export const isArrayOfPageRanges: RuntimeValidator<PageRange[]> = value =>
  isArrayOf(value, isPageRange)
export const isArrayOfPdfFormFields: RuntimeValidator<PdfFormField[]> = value =>
  isArrayOf(value, isPdfFormField)
export const isArrayOfPdfFormValueUpdates: RuntimeValidator<PdfFormValueUpdate[]> = value =>
  isArrayOf(value, isPdfFormValueUpdate)
export const isArrayOfPdfFlattenPlacements: RuntimeValidator<PdfFlattenPlacement[]> = value =>
  isArrayOf(value, isPdfFlattenPlacement)
export const isArrayOfPdfFlattenAnnotations: RuntimeValidator<PdfFlattenAnnotation[]> = value =>
  isArrayOf(value, isPdfFlattenAnnotation)
export const isArrayOfPdfRedactionMarks: RuntimeValidator<PdfRedactionMark[]> = value =>
  isArrayOf(value, isPdfRedactionMark)
export const isArrayOfPdfRedactionSearchHits: RuntimeValidator<PdfRedactionSearchHit[]> = value =>
  isArrayOf(value, isPdfRedactionSearchHit)
export const isArrayOfPdfMeasurementPoints: RuntimeValidator<PdfMeasurementPoint[]> = value =>
  isArrayOf(value, isPdfMeasurementPoint)
export const isArrayOfAnnotations: RuntimeValidator<Annotation[]> = value =>
  isArrayOf(value, isAnnotation)
export const isArrayOfBookmarks: RuntimeValidator<Bookmark[]> = value =>
  isArrayOf(value, isBookmark)
export const isArrayOfRecentFiles: RuntimeValidator<RecentFile[]> = value =>
  isArrayOf(value, isRecentFile)
export const isArrayOfOutlineEntries: RuntimeValidator<OutlineEntry[]> = value =>
  isArrayOf(value, isOutlineEntry)
export const isArrayOfSearchResults: RuntimeValidator<SearchResult[]> = value =>
  isArrayOf(value, isSearchResult)
