import { open as openDialog, save as saveDialog } from '@tauri-apps/plugin-dialog'
import {
  applyDirectContentEdits,
  convertImagesToPdf,
  convertTextFileToPdf,
  exportPagesAsImageBatch,
  exportPdfToDocx,
  exportPageAsImage,
  exportTablesToCsv,
  exportText,
  exportTextAsFormat,
  inspectDirectPageObjects,
  optimizePdfLossless,
  replaceDirectText,
  rotatePages,
  type ApplyDirectContentEditsRequest,
  type PdfImageExportFormat,
  type PdfDirectEditShapeKind,
  type PdfTextExportFormat,
  type PdfTextPdfInputFormat,
} from '$lib/api/pdf/index.js'
import { getErrorTranslationKey } from '$lib/api/error-i18n.js'
import { toApiError } from '$lib/api/core/errors.js'
import type { TranslationKey } from '$lib/i18n/index.js'
import {
  PRINT_CLEANUP_EVENT,
  PRINT_PREPARE_EVENT,
  PRINT_READY_EVENT,
  type PrintReadyDetail,
} from '../print-events.js'

type ActiveToolbarDocument = {
  docId: string
  fileName?: string | null
}

type ToolbarDocumentStore = {
  activeDocument: ActiveToolbarDocument | null
  currentPage: number
  pageCount?: number
}

type ToolbarShellStore = {
  setLoading(key: string): void
  clearLoading(key: string): void
}

type ToolbarToastStore = {
  toastError(message: string): void
  toastSuccess(message: string): void
}

export type ToolbarSettingsStore = {
  effectiveTheme: 'light' | 'dark'
  setTheme(theme: 'light' | 'dark'): void | Promise<void>
}

type ToolbarTranslate = (key: TranslationKey) => string
type OpenDialogOptions = NonNullable<Parameters<typeof openDialog>[0]>
type SaveDialogOptions = NonNullable<Parameters<typeof saveDialog>[0]>

type ToolbarFeedbackContext = {
  toastStore: ToolbarToastStore
  t: ToolbarTranslate
}

export type ToolbarActionContext = ToolbarFeedbackContext & {
  documentStore: ToolbarDocumentStore
  shellStore: ToolbarShellStore
  settingsStore: ToolbarSettingsStore
  isExporting(): boolean
  setExporting(next: boolean): void
}

export type ToolbarExportActionContext = Pick<
  ToolbarActionContext,
  'documentStore' | 'shellStore' | 'toastStore' | 't' | 'isExporting' | 'setExporting'
>
export type ToolbarRotateActionContext = Pick<
  ToolbarActionContext,
  'documentStore' | 'toastStore' | 't'
>
export type ToolbarDirectEditActionContext = Pick<
  ToolbarActionContext,
  'documentStore' | 'shellStore' | 'toastStore' | 't' | 'isExporting' | 'setExporting'
>
export type ToolbarThemeActionContext = Pick<
  ToolbarActionContext,
  'settingsStore' | 'toastStore' | 't'
>
export type PrintFitMode = 'fit-page' | 'fit-width' | 'actual-size' | 'custom-scale'

export type PrintPageRange = {
  start: number
  end: number
}

export type PrintOptions = {
  pageRanges: PrintPageRange[]
  fitMode: PrintFitMode
  scalePercent: number
}

const DEFAULT_PRINTABLE_WIDTH_PX = 720
const DEFAULT_PRINTABLE_HEIGHT_PX = 960
const PRINT_IDLE_TIMEOUT_MS = 8000

type ToolbarExportWorkflowOptions = {
  loadingKey: string
  dialogOptions: SaveDialogOptions
  dialogLogLabel: string
  failureLogLabel: string
  run(outputPath: string): Promise<unknown>
}

export function getExportBaseName(fileName?: string | null): string {
  const baseName = fileName?.replace(/\.pdf$/i, '').trim()
  return baseName || 'document'
}

export function getPathBaseName(path: string): string {
  const fileName = path.split(/[\\/]/).pop()?.trim() || 'document'
  return fileName.replace(/\.[^.]+$/i, '') || 'document'
}

const IMAGE_EXPORT_FILTERS = {
  png: { name: 'PNG Image', extensions: ['png'] },
  jpeg: { name: 'JPEG Image', extensions: ['jpg', 'jpeg'] },
  tiff: { name: 'TIFF Image', extensions: ['tiff', 'tif'] },
} satisfies Partial<Record<PdfImageExportFormat, { name: string; extensions: string[] }>>

export type ImageOutputFormat = keyof typeof IMAGE_EXPORT_FILTERS

export function inferImageExportFormat(
  outputPath: string,
  fallback: ImageOutputFormat = 'png'
): ImageOutputFormat {
  const normalized = outputPath.toLowerCase()
  if (normalized.endsWith('.tif') || normalized.endsWith('.tiff')) return 'tiff'
  if (normalized.endsWith('.jpg') || normalized.endsWith('.jpeg')) return 'jpeg'
  return normalized.endsWith('.png') ? 'png' : fallback
}

async function promptForOutputPath(
  context: ToolbarFeedbackContext,
  options: SaveDialogOptions,
  logLabel: string
): Promise<string | null> {
  try {
    return await saveDialog(options)
  } catch (error) {
    console.error(`[Toolbar] Failed to open ${logLabel} dialog:`, error)
    context.toastStore.toastError(context.t('errors.saveDialogFailed'))
    return null
  }
}

async function promptForOpenSelection(
  context: ToolbarFeedbackContext,
  options: OpenDialogOptions,
  logLabel: string
): Promise<string | string[] | null> {
  try {
    return await openDialog(options)
  } catch (error) {
    console.error(`[Toolbar] Failed to open ${logLabel} dialog:`, error)
    context.toastStore.toastError(context.t('errors.saveDialogFailed'))
    return null
  }
}

function normalizeSelectedPaths(selection: string | string[] | null): string[] {
  if (!selection) return []
  return Array.isArray(selection) ? selection : [selection]
}

function toastApiError(context: ToolbarFeedbackContext, error: unknown, logLabel: string): void {
  const apiError = toApiError(error)
  console.error(`[Toolbar] Failed to ${logLabel}:`, apiError)
  context.toastStore.toastError(context.t(getErrorTranslationKey(apiError.code)))
  return
}

async function runToolbarExportWorkflow(
  context: ToolbarExportActionContext,
  options: ToolbarExportWorkflowOptions
): Promise<void> {
  if (context.isExporting()) return

  const outputPath = await promptForOutputPath(
    context,
    options.dialogOptions,
    options.dialogLogLabel
  )
  if (!outputPath) return

  context.setExporting(true)
  context.shellStore.setLoading(options.loadingKey)

  try {
    await options.run(outputPath)
    context.toastStore.toastSuccess(context.t('export.exportSuccess'))
  } catch (error) {
    toastApiError(context, error, options.failureLogLabel)
  } finally {
    context.setExporting(false)
    context.shellStore.clearLoading(options.loadingKey)
  }
}

export async function exportCurrentPageAsImage(
  context: ToolbarExportActionContext,
  format: ImageOutputFormat = 'png'
): Promise<void> {
  const activeDoc = context.documentStore.activeDocument
  if (!activeDoc) return

  const baseName = getExportBaseName(activeDoc.fileName)
  const page = context.documentStore.currentPage
  const filter = IMAGE_EXPORT_FILTERS[format]
  await runToolbarExportWorkflow(context, {
    loadingKey: 'export-page-image',
    dialogLogLabel: 'image export',
    failureLogLabel: 'export page as image',
    dialogOptions: {
      filters: [filter, ...Object.values(IMAGE_EXPORT_FILTERS).filter(item => item !== filter)],
      defaultPath: `${baseName}_page_${page}.${filter.extensions[0]}`,
    },
    run: outputPath =>
      exportPageAsImage({
        docId: activeDoc.docId,
        pageIndex: Math.max(page - 1, 0),
        format: inferImageExportFormat(outputPath, format),
        dpi: 144,
        outputPath,
      }),
  })
}

export async function exportDocumentText(context: ToolbarExportActionContext): Promise<void> {
  await exportDocumentTextFormat(context, 'txt')
}

export async function exportDocumentTextFormat(
  context: ToolbarExportActionContext,
  format: PdfTextExportFormat
): Promise<void> {
  const activeDoc = context.documentStore.activeDocument
  if (!activeDoc) return

  const baseName = getExportBaseName(activeDoc.fileName)
  const extension = format === 'txt' ? 'txt' : format
  const filterName =
    format === 'rtf'
      ? 'Rich Text File'
      : format === 'html'
        ? 'HTML File'
        : format === 'xml'
          ? 'XML File'
          : 'Text File'

  await runToolbarExportWorkflow(context, {
    loadingKey: 'export-document-text',
    dialogLogLabel: `${format} export`,
    failureLogLabel: `export document ${format}`,
    dialogOptions: {
      filters: [{ name: filterName, extensions: [extension] }],
      defaultPath: `${baseName}.${extension}`,
    },
    run: outputPath =>
      format === 'txt'
        ? exportText(activeDoc.docId, outputPath)
        : exportTextAsFormat(activeDoc.docId, format, outputPath),
  })
}

export async function exportDocumentImageBatch(
  context: ToolbarExportActionContext,
  format: ImageOutputFormat = 'png'
): Promise<void> {
  const activeDoc = context.documentStore.activeDocument
  if (!activeDoc || context.isExporting()) return

  const outputDir = await promptForOpenSelection(
    context,
    {
      directory: true,
      multiple: false,
      title: 'Choose folder for page images',
    },
    'image batch export'
  )
  if (typeof outputDir !== 'string') return

  context.setExporting(true)
  context.shellStore.setLoading('export-image-batch')

  try {
    const result = await exportPagesAsImageBatch({
      docId: activeDoc.docId,
      pageIndices: null,
      format,
      dpi: 144,
      outputDir,
      filePrefix: getExportBaseName(activeDoc.fileName),
    })
    context.toastStore.toastSuccess(
      `Exported ${result.pageCount} page image${result.pageCount === 1 ? '' : 's'}.`
    )
  } catch (error) {
    toastApiError(context, error, 'export document image batch')
  } finally {
    context.setExporting(false)
    context.shellStore.clearLoading('export-image-batch')
  }
}

export async function exportDocumentTablesCsv(context: ToolbarExportActionContext): Promise<void> {
  const activeDoc = context.documentStore.activeDocument
  if (!activeDoc) return

  const baseName = getExportBaseName(activeDoc.fileName)
  await runToolbarExportWorkflow(context, {
    loadingKey: 'export-tables-csv',
    dialogLogLabel: 'table CSV export',
    failureLogLabel: 'export tables as CSV',
    dialogOptions: {
      filters: [{ name: 'CSV File', extensions: ['csv'] }],
      defaultPath: `${baseName}_tables.csv`,
    },
    run: outputPath =>
      exportTablesToCsv({
        docId: activeDoc.docId,
        pageIndices: null,
        outputPath,
      }),
  })
}

export async function optimizeCurrentPdfLossless(
  context: ToolbarExportActionContext
): Promise<void> {
  const activeDoc = context.documentStore.activeDocument
  if (!activeDoc) return

  const baseName = getExportBaseName(activeDoc.fileName)
  await runToolbarExportWorkflow(context, {
    loadingKey: 'optimize-pdf-lossless',
    dialogLogLabel: 'lossless optimization',
    failureLogLabel: 'optimize PDF losslessly',
    dialogOptions: {
      filters: [{ name: 'PDF Document', extensions: ['pdf'] }],
      defaultPath: `${baseName}_optimized.pdf`,
    },
    run: outputPath =>
      optimizePdfLossless({
        docId: activeDoc.docId,
        outputPath,
      }),
  })
}

export async function exportPdfToDocxUnsupported(
  context: ToolbarExportActionContext
): Promise<void> {
  const activeDoc = context.documentStore.activeDocument
  if (!activeDoc || context.isExporting()) return

  const baseName = getExportBaseName(activeDoc.fileName)
  const outputPath = await promptForOutputPath(
    context,
    {
      filters: [{ name: 'Word Document', extensions: ['docx'] }],
      defaultPath: `${baseName}.docx`,
    },
    'DOCX export support'
  )
  if (!outputPath) return

  context.setExporting(true)
  context.shellStore.setLoading('export-docx-unsupported')

  try {
    const result = await exportPdfToDocx({
      docId: activeDoc.docId,
      outputPath,
    })
    if (result.supported) {
      context.toastStore.toastSuccess(context.t('export.exportSuccess'))
    } else {
      context.toastStore.toastError(result.reason)
    }
  } catch (error) {
    toastApiError(context, error, 'check DOCX export support')
  } finally {
    context.setExporting(false)
    context.shellStore.clearLoading('export-docx-unsupported')
  }
}

export async function convertImageFilesToPdf(context: ToolbarExportActionContext): Promise<void> {
  if (context.isExporting()) return

  const selection = await promptForOpenSelection(
    context,
    {
      multiple: true,
      filters: [{ name: 'Image Files', extensions: ['png', 'jpg', 'jpeg'] }],
      title: 'Choose PNG or JPEG files',
    },
    'image import'
  )
  const inputPaths = normalizeSelectedPaths(selection)
  if (inputPaths.length === 0) return

  const outputPath = await promptForOutputPath(
    context,
    {
      filters: [{ name: 'PDF Document', extensions: ['pdf'] }],
      defaultPath: `${getPathBaseName(inputPaths[0])}_images.pdf`,
    },
    'image to PDF export'
  )
  if (!outputPath) return

  context.setExporting(true)
  context.shellStore.setLoading('convert-images-to-pdf')

  try {
    const result = await convertImagesToPdf({ inputPaths, outputPath })
    context.toastStore.toastSuccess(
      `Created ${result.pageCount} page PDF from ${result.sourceCount} image${
        result.sourceCount === 1 ? '' : 's'
      }.`
    )
  } catch (error) {
    toastApiError(context, error, 'convert images to PDF')
  } finally {
    context.setExporting(false)
    context.shellStore.clearLoading('convert-images-to-pdf')
  }
}

function textInputDialogOptions(inputFormat: PdfTextPdfInputFormat): OpenDialogOptions {
  if (inputFormat === 'html') {
    return {
      multiple: false,
      filters: [{ name: 'HTML File', extensions: ['html', 'htm'] }],
      title: 'Choose HTML file',
    }
  }
  if (inputFormat === 'markdown') {
    return {
      multiple: false,
      filters: [{ name: 'Markdown File', extensions: ['md', 'markdown'] }],
      title: 'Choose Markdown file',
    }
  }
  return {
    multiple: false,
    filters: [{ name: 'Text File', extensions: ['txt'] }],
    title: 'Choose text file',
  }
}

export async function convertTextLikeFileToPdf(
  context: ToolbarExportActionContext,
  inputFormat: PdfTextPdfInputFormat
): Promise<void> {
  if (context.isExporting()) return

  const selection = await promptForOpenSelection(
    context,
    textInputDialogOptions(inputFormat),
    `${inputFormat} import`
  )
  if (typeof selection !== 'string') return

  const outputPath = await promptForOutputPath(
    context,
    {
      filters: [{ name: 'PDF Document', extensions: ['pdf'] }],
      defaultPath: `${getPathBaseName(selection)}.pdf`,
    },
    `${inputFormat} to PDF export`
  )
  if (!outputPath) return

  context.setExporting(true)
  context.shellStore.setLoading('convert-text-to-pdf')

  try {
    const result = await convertTextFileToPdf({
      inputPath: selection,
      inputFormat,
      outputPath,
    })
    const warningSuffix = result.warnings.length > 0 ? ` ${result.warnings[0]}` : ''
    context.toastStore.toastSuccess(
      `Created ${result.pageCount} page PDF from ${inputFormat}.${warningSuffix}`
    )
  } catch (error) {
    const apiError = toApiError(error)
    if (apiError.code === 'InvalidInput' && apiError.message.trim()) {
      console.error(`[Toolbar] Failed to convert ${inputFormat} to PDF:`, apiError)
      context.toastStore.toastError(apiError.message)
    } else {
      toastApiError(context, apiError, `convert ${inputFormat} to PDF`)
    }
  } finally {
    context.setExporting(false)
    context.shellStore.clearLoading('convert-text-to-pdf')
  }
}

async function runDirectEditCopy(
  context: ToolbarDirectEditActionContext,
  request: Omit<ApplyDirectContentEditsRequest, 'docId' | 'outputPath'>,
  suffix: string,
  successMessage: string
): Promise<void> {
  const activeDoc = context.documentStore.activeDocument
  if (!activeDoc || context.isExporting()) return

  const outputPath = await promptForOutputPath(
    context,
    {
      filters: [{ name: 'PDF Document', extensions: ['pdf'] }],
      defaultPath: `${getExportBaseName(activeDoc.fileName)}_${suffix}.pdf`,
    },
    'direct content edit'
  )
  if (!outputPath) return

  context.setExporting(true)
  context.shellStore.setLoading('direct-content-edit')
  try {
    const result = await applyDirectContentEdits({
      docId: activeDoc.docId,
      ...request,
      outputPath,
    })
    const warningSuffix = result.warnings.length > 0 ? ` ${result.warnings[0]}` : ''
    context.toastStore.toastSuccess(`${successMessage}${warningSuffix}`)
  } catch (error) {
    toastApiError(context, error, 'apply direct content edit')
  } finally {
    context.setExporting(false)
    context.shellStore.clearLoading('direct-content-edit')
  }
}

export async function addDirectTextBoxToCurrentPage(
  context: ToolbarDirectEditActionContext
): Promise<void> {
  const text = window.prompt('Text box content', 'New text')
  const trimmedText = text?.trim()
  if (!trimmedText) return
  if (Array.from(trimmedText).some(character => character.charCodeAt(0) > 0x7f)) {
    context.toastStore.toastError('Direct text boxes currently support ASCII text only.')
    return
  }

  await runDirectEditCopy(
    context,
    {
      additions: [
        {
          kind: 'textBox',
          pageIndex: Math.max(context.documentStore.currentPage - 1, 0),
          bounds: { x: 72, y: 72, width: 240, height: 48 },
          text: trimmedText,
          style: { fontSize: 14, color: '#111111' },
        },
      ],
      linkDeletions: [],
    },
    'text_box',
    'Saved PDF copy with direct text box.'
  )
}

export async function addDirectShapeToCurrentPage(
  context: ToolbarDirectEditActionContext,
  shape: PdfDirectEditShapeKind
): Promise<void> {
  await runDirectEditCopy(
    context,
    {
      additions: [
        {
          kind: 'shape',
          pageIndex: Math.max(context.documentStore.currentPage - 1, 0),
          bounds:
            shape === 'line'
              ? { x: 72, y: 144, width: 180, height: 72 }
              : { x: 72, y: 144, width: 180, height: 96 },
          shape,
          strokeColor: '#1d4ed8',
          fillColor: shape === 'line' ? null : '#dbeafe',
          lineWidth: 2,
        },
      ],
      linkDeletions: [],
    },
    `${shape}_object`,
    'Saved PDF copy with direct shape.'
  )
}

export async function addDirectLinkToCurrentPage(
  context: ToolbarDirectEditActionContext
): Promise<void> {
  const url = window.prompt('Link URL (http, https, or mailto)', 'https://example.com')
  if (!url?.trim()) return

  await runDirectEditCopy(
    context,
    {
      additions: [
        {
          kind: 'link',
          pageIndex: Math.max(context.documentStore.currentPage - 1, 0),
          bounds: { x: 72, y: 72, width: 240, height: 36 },
          url: url.trim(),
        },
      ],
      linkDeletions: [],
    },
    'link',
    'Saved PDF copy with link annotation.'
  )
}

export async function addDirectImageToCurrentPage(
  context: ToolbarDirectEditActionContext
): Promise<void> {
  if (context.isExporting()) return
  const selection = await promptForOpenSelection(
    context,
    {
      multiple: false,
      filters: [{ name: 'Image Files', extensions: ['png', 'jpg', 'jpeg'] }],
      title: 'Choose PNG or JPEG image',
    },
    'direct image insertion'
  )
  if (typeof selection !== 'string') return

  await runDirectEditCopy(
    context,
    {
      additions: [
        {
          kind: 'image',
          pageIndex: Math.max(context.documentStore.currentPage - 1, 0),
          bounds: { x: 72, y: 72, width: 180, height: 120 },
          imageData: null,
          imagePath: selection,
          altText: getPathBaseName(selection),
        },
      ],
      linkDeletions: [],
    },
    'image',
    'Saved PDF copy with direct image.'
  )
}

export async function reportDirectTextReplacementUnsupported(
  context: ToolbarDirectEditActionContext
): Promise<void> {
  const activeDoc = context.documentStore.activeDocument
  if (!activeDoc) return

  try {
    const result = await replaceDirectText({
      docId: activeDoc.docId,
      pageIndex: Math.max(context.documentStore.currentPage - 1, 0),
      bounds: null,
      searchText: '',
      replacementText: '',
      outputPath: '',
    })
    context.toastStore.toastError(result.reason)
  } catch (error) {
    toastApiError(context, error, 'check direct text replacement support')
  }
}

export async function inspectDirectObjectsOnCurrentPage(
  context: ToolbarDirectEditActionContext
): Promise<void> {
  const activeDoc = context.documentStore.activeDocument
  if (!activeDoc) return

  context.shellStore.setLoading('direct-object-inspector')
  try {
    const inspection = await inspectDirectPageObjects({
      docId: activeDoc.docId,
      pageIndex: Math.max(context.documentStore.currentPage - 1, 0),
    })
    const counts = inspection.objects.reduce(
      (next, object) => {
        next[object.kind] += 1
        return next
      },
      { text: 0, image: 0, shape: 0, link: 0 }
    )
    const warningSuffix = inspection.warnings.length > 0 ? ` ${inspection.warnings[0]}` : ''
    context.toastStore.toastSuccess(
      `Page objects: ${counts.text} text, ${counts.image} image, ${counts.shape} shape, ${counts.link} link.${warningSuffix}`
    )
  } catch (error) {
    toastApiError(context, error, 'inspect direct page objects')
  } finally {
    context.shellStore.clearLoading('direct-object-inspector')
  }
}

async function rotateCurrentPage(
  context: ToolbarRotateActionContext,
  degrees: 90 | 270
): Promise<void> {
  const activeDoc = context.documentStore.activeDocument
  if (!activeDoc) return

  const outputPath = await promptForOutputPath(
    context,
    {
      filters: [{ name: 'PDF Document', extensions: ['pdf'] }],
      defaultPath: `${activeDoc.fileName ?? 'document'}_rotated.pdf`,
    },
    'rotate page'
  )
  if (!outputPath) return

  try {
    await rotatePages({
      docId: activeDoc.docId,
      pageIndices: [Math.max(context.documentStore.currentPage - 1, 0)],
      degrees,
      outputPath,
    })
    context.toastStore.toastSuccess(context.t('toolbar.rotateSuccess'))
  } catch (error) {
    toastApiError(context, error, 'rotate current page')
  }
}

export async function rotateCurrentPageClockwise(
  context: ToolbarRotateActionContext
): Promise<void> {
  await rotateCurrentPage(context, 90)
}

export async function rotateCurrentPageCounterClockwise(
  context: ToolbarRotateActionContext
): Promise<void> {
  await rotateCurrentPage(context, 270)
}

export function parsePrintPageRanges(input: string, pageCount: number): PrintPageRange[] | null {
  const trimmedInput = input.trim()
  if (!trimmedInput || trimmedInput.toLowerCase() === 'all') {
    return [{ start: 1, end: pageCount }]
  }

  const ranges: PrintPageRange[] = []
  for (const token of trimmedInput.split(',')) {
    const trimmed = token.trim()
    if (!trimmed) continue
    const [startRaw, endRaw] = trimmed.split('-')
    const start = Number(startRaw)
    const end = endRaw === undefined ? start : Number(endRaw)
    if (
      !Number.isInteger(start) ||
      !Number.isInteger(end) ||
      start < 1 ||
      end < 1 ||
      start > pageCount ||
      end > pageCount
    ) {
      return null
    }
    ranges.push({ start: Math.min(start, end), end: Math.max(start, end) })
  }

  return ranges.length > 0 ? ranges : null
}

function elementDimension(element: HTMLElement, dimension: 'width' | 'height'): number {
  const rect = element.getBoundingClientRect()
  const rectValue = dimension === 'width' ? rect.width : rect.height
  if (Number.isFinite(rectValue) && rectValue > 0) return rectValue

  const inlineValue = Number.parseFloat(element.style[dimension])
  if (Number.isFinite(inlineValue) && inlineValue > 0) return inlineValue

  const computedValue = Number.parseFloat(window.getComputedStyle(element)[dimension])
  return Number.isFinite(computedValue) && computedValue > 0 ? computedValue : 0
}

function resolvePrintScale(options: PrintOptions, printableFrames: HTMLElement[]): number {
  if (options.fitMode === 'custom-scale') {
    return options.scalePercent / 100
  }
  if (options.fitMode === 'actual-size' || printableFrames.length === 0) {
    return 1
  }

  const maxWidth = Math.max(...printableFrames.map(frame => elementDimension(frame, 'width')))
  const maxHeight = Math.max(...printableFrames.map(frame => elementDimension(frame, 'height')))
  if (maxWidth <= 0 || maxHeight <= 0) return 1

  const widthScale = Math.min(1, DEFAULT_PRINTABLE_WIDTH_PX / maxWidth)
  if (options.fitMode === 'fit-width') return widthScale

  const heightScale = Math.min(1, DEFAULT_PRINTABLE_HEIGHT_PX / maxHeight)
  return Math.min(widthScale, heightScale)
}

function pageIndicesFromPrintRanges(ranges: readonly PrintPageRange[]): number[] {
  const pageIndices = new Set<number>()
  for (const range of ranges) {
    for (let pageNumber = range.start; pageNumber <= range.end; pageNumber += 1) {
      pageIndices.add(pageNumber - 1)
    }
  }
  return [...pageIndices].sort((a, b) => a - b)
}

function createPrintRequestId(): string {
  const randomId =
    typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function'
      ? crypto.randomUUID()
      : `${Date.now()}-${Math.random()}`
  return `print-${randomId}`
}

async function prepareViewerPagesForPrint(
  pageIndices: readonly number[],
  pageWrappers: readonly HTMLElement[],
  signal?: AbortSignal
): Promise<Pick<PrintReadyDetail, 'ok' | 'error'>> {
  const wrapperByPageIndex = new Map<number, HTMLElement>()
  for (const wrapper of pageWrappers) {
    const pageIndex = Number(wrapper.dataset.pageIndex)
    if (Number.isInteger(pageIndex)) {
      wrapperByPageIndex.set(pageIndex, wrapper)
    }
  }

  const needsPreparation = pageIndices.some(pageIndex => {
    const wrapper = wrapperByPageIndex.get(pageIndex)
    return !wrapper?.querySelector('.page-print-image')
  })
  if (!needsPreparation) return { ok: true }

  const requestId = createPrintRequestId()
  return await new Promise(resolve => {
    let settled = false
    let timeout: number | undefined
    const finish = (ok: boolean, error?: PrintReadyDetail['error']) => {
      if (settled) return
      settled = true
      window.clearTimeout(timeout)
      signal?.removeEventListener('abort', onAbort)
      window.removeEventListener(PRINT_READY_EVENT, onReady)
      resolve({ ok, error })
    }
    const onAbort = () => {
      finish(false)
      window.dispatchEvent(new Event(PRINT_CLEANUP_EVENT))
    }
    const onReady = (event: Event) => {
      const detail = (event as CustomEvent<PrintReadyDetail>).detail
      if (detail?.requestId !== requestId) return
      finish(detail.ok, detail.error)
    }
    // The viewer rasterizes one page at a time. Bound stalls, not the
    // total time taken by a long selection on slower hardware.
    const resetIdleTimer = () => {
      if (settled) return
      window.clearTimeout(timeout)
      timeout = window.setTimeout(() => finish(false), PRINT_IDLE_TIMEOUT_MS)
    }

    resetIdleTimer()
    signal?.addEventListener('abort', onAbort, { once: true })
    window.addEventListener(PRINT_READY_EVENT, onReady)
    const handled = !window.dispatchEvent(
      new CustomEvent(PRINT_PREPARE_EVENT, {
        cancelable: true,
        detail: {
          requestId,
          pageIndices: [...pageIndices],
          onPageRendered: resetIdleTimer,
        },
      })
    )
    if (!handled) finish(false)
  })
}

export async function printDocument(
  context: ToolbarFeedbackContext,
  options: PrintOptions,
  signal?: AbortSignal
): Promise<boolean> {
  if (signal?.aborted) return false
  if (typeof window === 'undefined' || typeof window.print !== 'function') {
    context.toastStore.toastError(context.t('errors.unknown'))
    return false
  }

  if (options.pageRanges.length === 0 || options.scalePercent < 25 || options.scalePercent > 400) {
    context.toastStore.toastError(context.t('errors.invalidInput'))
    return false
  }

  const root = window.document.documentElement
  let pageWrappers = Array.from(
    window.document.querySelectorAll<HTMLElement>('.page-wrapper[data-page-index]')
  )
  const printablePageIndices = pageIndicesFromPrintRanges(options.pageRanges)
  const prepared = await prepareViewerPagesForPrint(printablePageIndices, pageWrappers, signal)
  if (!prepared.ok || signal?.aborted) {
    // An abort during rendering already cleared the viewer synchronously.
    if (prepared.ok || !signal?.aborted) window.dispatchEvent(new Event(PRINT_CLEANUP_EVENT))
    if (!signal?.aborted) {
      context.toastStore.toastError(context.t(prepared.error ?? 'errors.renderFailed'))
    }
    return false
  }

  pageWrappers = Array.from(
    window.document.querySelectorAll<HTMLElement>('.page-wrapper[data-page-index]')
  )

  const printableFrames: HTMLElement[] = []

  root.dataset.printFit = options.fitMode

  for (const wrapper of pageWrappers) {
    const pageIndex = Number(wrapper.dataset.pageIndex)
    const pageNumber = pageIndex + 1
    const shouldPrint = options.pageRanges.some(
      range => pageNumber >= range.start && pageNumber <= range.end
    )
    wrapper.dataset.printHidden = shouldPrint ? 'false' : 'true'
    if (shouldPrint) {
      const frame =
        wrapper.querySelector<HTMLElement>('.print-page-frame') ??
        wrapper.querySelector<HTMLElement>('.page-frame')
      if (frame) printableFrames.push(frame)
    }
  }

  root.style.setProperty('--print-scale', String(resolvePrintScale(options, printableFrames)))

  let cleaned = false
  let cleanupTimer: number | undefined
  const cleanup = () => {
    if (cleaned) return
    cleaned = true
    window.clearTimeout(cleanupTimer)
    window.dispatchEvent(new Event(PRINT_CLEANUP_EVENT))
    delete root.dataset.printFit
    root.style.removeProperty('--print-scale')
    for (const wrapper of pageWrappers) {
      delete wrapper.dataset.printHidden
    }
    window.removeEventListener('afterprint', cleanup)
  }
  window.addEventListener('afterprint', cleanup, { once: true })
  try {
    window.print()
  } catch (error) {
    cleanup()
    throw error
  }
  if (!cleaned) cleanupTimer = window.setTimeout(cleanup, 1000)
  return true
}

export async function toggleTheme(context: ToolbarThemeActionContext): Promise<void> {
  const next = context.settingsStore.effectiveTheme === 'dark' ? 'light' : 'dark'

  try {
    await context.settingsStore.setTheme(next)
  } catch (error) {
    toastApiError(context, error, 'toggle theme')
  }
}
