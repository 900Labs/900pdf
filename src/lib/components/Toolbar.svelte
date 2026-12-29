<script lang="ts">
  import { onDestroy, onMount } from 'svelte'
  import PageEditor, { type PageEditorMode } from './toolbar/PageEditor.svelte'
  import SearchablePdf from './toolbar/SearchablePdf.svelte'
  import WordExport from './toolbar/WordExport.svelte'
  import TableReview from './toolbar/TableReview.svelte'
  import TextExport, { type TextExportMode } from './toolbar/TextExport.svelte'
  import PdfaDialog from './toolbar/PdfaDialog.svelte'
  import SignatureCheck from './toolbar/SignatureCheck.svelte'
  import PasswordCopy, { type PasswordMode } from './toolbar/PasswordCopy.svelte'
  import type { OpenDocument } from '$lib/domain/document/contracts.js'
  import { save as saveDialog } from '@tauri-apps/plugin-dialog'
  import { toApiError } from '$lib/api/core/errors.js'
  import type { AnnotationInput } from '$lib/api/annotations/index.js'
  import {
    applyRedactions,
    analyzeOcrPages,
    deletePages,
    exportOcrText,
    flattenPdf,
    getPageDimensions,
    inspectDocumentMetadata,
    inspectOcrAvailability,
    ocrPageText,
    scrubDocumentMetadata,
    searchRedactionTargets,
    updateDocumentMetadata,
  } from '$lib/api/pdf/index.js'
  import {
    convertImageFilesToPdf as runConvertImageFilesToPdf,
    convertTextLikeFileToPdf as runConvertTextLikeFileToPdf,
    exportCurrentPageAsImage as runExportCurrentPageAsImage,
    exportDocumentImageBatch as runExportDocumentImageBatch,
    optimizeCurrentPdfLossless as runOptimizeCurrentPdfLossless,
    isPendingRedactionError,
    parsePrintPageRanges,
    printDocument,
    rotateCurrentPageClockwise as runRotateCurrentPageClockwise,
    rotateCurrentPageCounterClockwise as runRotateCurrentPageCounterClockwise,
    toggleTheme as toggleToolbarTheme,
    type ImageOutputFormat,
    type ToolbarActionContext,
  } from './toolbar/actions.js'
  import {
    applyZoomPreset,
    commitPageInput,
    commitZoomInput,
    selectAnnotationColor,
    selectAnnotationTool,
  } from './toolbar/controls.js'
  import { annotationStore, documentStore } from '$lib/stores/app.js'
  import {
    ANNOTATION_COLORS,
    annotationToolStore,
    type AnnotationTool,
  } from '$lib/stores/annotations/annotationToolStore.js'
  import { searchStore, toastStore, shellStore } from '$lib/stores/ui/index.js'
  import { settingsStore } from '$lib/stores/settings/index.js'
  import { toErrorMessage } from '$lib/stores/core/operation.js'
  import { t } from '$lib/i18n/index.js'
  import { getAvailableLocales, isRegisteredLocaleCode } from '$lib/i18n/contracts/locales.js'
  import { settings as englishSettings } from '$lib/i18n/en.json'
  import { formatZoomPercent } from '$lib/utils/format/formatting.js'
  import { formatShortcut } from '$lib/utils/format/keyboard.js'
  import type {
    PdfBatesNumberingOptions,
    PdfHeaderFooterOptions,
    PdfRedactionSearchKind,
    PdfTextPdfInputFormat,
  } from '$lib/api/pdf/index.js'
  import {
    addLocalSignaturePreset,
    deleteLocalSignaturePreset,
    readLocalSignatureLibrary,
    type LocalSignatureKind,
    type LocalSignatureMode,
    type LocalSignaturePreset,
  } from '$lib/signatures/local-library.js'
  import {
    buildFlattenPdfRequest,
    type FlattenAnnotationScope,
  } from '$lib/signatures/flattening.js'
  import {
    encodeSignatureAnnotationContent,
    presetToSignaturePayload,
    textToSignaturePayload,
    type SignatureAnnotationPayload,
  } from '$lib/signatures/signature-content.js'

  interface Props {
    onOpenFile: () => void
    onSaveFile: () => void
    onCloseFile: () => void
    canEditPage?: boolean
    onPageEditorChange?: (open: boolean) => void
    annotationHistory?: {
      canUndo: boolean
      canRedo: boolean
      busy: boolean
      apply: (command: 'undo' | 'redo') => Promise<void>
    }
  }

  const {
    onOpenFile,
    onSaveFile,
    onCloseFile,
    canEditPage = true,
    onPageEditorChange,
    annotationHistory,
  }: Props = $props()

  const availableLocales = getAvailableLocales()

  const STAMP_PRESETS = [
    'Approved',
    'Final',
    'Draft',
    'Not Approved',
    'Not For Public Release',
    'Confidential',
  ] as const

  let pageInputValue = $state<string>('')
  let pageInputEditing = $state<boolean>(false)
  let zoomInputValue = $state<string>('')
  let zoomInputEditing = $state<boolean>(false)
  let isExporting = $state<boolean>(false)
  let imageOutputFormat = $state<ImageOutputFormat>('png')
  let isChangingLanguage = $state(false)
  let showPrintOptions = $state<boolean>(false)
  let printOptionsOpener = $state<HTMLButtonElement | null>(null)
  let printRangeInput = $state<string>('all')
  let printFitMode = $state<'fit-page' | 'fit-width' | 'actual-size' | 'custom-scale'>('fit-page')
  let printScalePercent = $state<number>(100)
  let printOptionsError = $state<string | null>(null)
  let activePrintPreparation = $state<AbortController | null>(null)
  const isPrintPreparing = $derived(activePrintPreparation !== null)
  let showSigningOptions = $state<boolean>(false)
  let signingOptionsOpener = $state<HTMLButtonElement | null>(null)
  let signatureLibrary = $state<LocalSignaturePreset[]>([])
  let signatureKind = $state<LocalSignatureKind>('signature')
  let signatureMode = $state<LocalSignatureMode>('text')
  let signatureLabel = $state<string>('Signature')
  let signatureText = $state<string>('')
  let signatureImageData = $state<string | null>(null)
  let signatureImageName = $state<string>('')
  let stampText = $state<string>('Approved')
  let watermarkText = $state<string>('Confidential')
  let flattenAnnotationScope = $state<FlattenAnnotationScope>('all')
  let headerLeft = $state<string>('')
  let headerCenter = $state<string>('')
  let headerRight = $state<string>('')
  let footerLeft = $state<string>('')
  let footerCenter = $state<string>('')
  let footerRight = $state<string>('')
  let includePageNumbers = $state<boolean>(true)
  let pageNumberFormat = $state<string>('Page {page} of {total}')
  let batesEnabled = $state<boolean>(false)
  let batesPrefix = $state<string>('BATES-')
  let batesSuffix = $state<string>('')
  let batesStartNumber = $state<number>(1)
  let batesDigits = $state<number>(6)
  let batesPosition = $state<PdfBatesNumberingOptions['position']>('bottom-right')
  let batesPages = $state<string>('')
  let signingOptionsError = $state<string | null>(null)
  let isFlattening = $state<boolean>(false)
  let pendingOverlayPlacements = $state(0)
  let isOcrRunning = $state<boolean>(false)
  let copyDialog = $state.raw<{
    mode:
      | 'ocr'
      | 'docx'
      | 'pdfa'
      | 'signatureCheck'
      | 'textExport'
      | 'tableReview'
      | PasswordMode
      | PageEditorMode
    textFormat?: TextExportMode
    source: Pick<OpenDocument, 'docId' | 'fileName' | 'filePath' | 'pageCount' | 'currentPage'>
    opener: HTMLButtonElement | null
  } | null>(null)

  onMount(() => {
    signatureLibrary = readLocalSignatureLibrary()
  })

  $effect(() => {
    if (!pageInputEditing) {
      pageInputValue = String(documentStore.currentPage)
    }
  })

  $effect(() => {
    if (!zoomInputEditing) {
      zoomInputValue = formatZoomPercent(documentStore.zoomLevel)
    }
  })

  const hasDoc = $derived(documentStore.hasDocument)
  const encrypted = $derived(documentStore.activeDocument?.isEncrypted)
  const canUseHistoryControls = $derived(!showPrintOptions && !showSigningOptions && !copyDialog)

  function createToolbarActionContext(): ToolbarActionContext {
    return {
      documentStore,
      shellStore,
      settingsStore,
      toastStore,
      t,
      isExporting: () => isExporting,
      setExporting: next => {
        isExporting = next
      },
    }
  }

  function setTool(tool: AnnotationTool) {
    selectAnnotationTool(annotationToolStore, annotationStore, tool)
  }

  function setActiveColor(colorHex: string): void {
    selectAnnotationColor(annotationToolStore, colorHex)
  }

  function commitPage() {
    pageInputEditing = false
    pageInputValue = commitPageInput(documentStore, pageInputValue)
  }

  function commitZoom() {
    zoomInputEditing = false
    zoomInputValue = commitZoomInput(documentStore, zoomInputValue)
  }

  function onZoomPresetChange(event: Event) {
    applyZoomPreset(documentStore, (event.target as HTMLSelectElement).value)
  }

  function disabledFeature(label: string): void {
    toastStore.toastError(t('toolbar.disabledFeature', { label }))
  }

  async function exportCurrentPageAsImage(): Promise<void> {
    await runExportCurrentPageAsImage(createToolbarActionContext(), imageOutputFormat)
  }

  async function exportDocumentImageBatch(): Promise<void> {
    await runExportDocumentImageBatch(createToolbarActionContext(), imageOutputFormat)
  }

  async function optimizeCurrentPdfLossless(): Promise<void> {
    await runOptimizeCurrentPdfLossless(createToolbarActionContext())
  }

  async function convertImageFilesToPdf(): Promise<void> {
    await runConvertImageFilesToPdf(createToolbarActionContext())
  }

  async function convertTextLikeFileToPdf(format: PdfTextPdfInputFormat): Promise<void> {
    await runConvertTextLikeFileToPdf(createToolbarActionContext(), format)
  }

  async function rotateCurrentPageClockwise(): Promise<void> {
    await runRotateCurrentPageClockwise(createToolbarActionContext())
  }

  async function rotateCurrentPageCounterClockwise(): Promise<void> {
    await runRotateCurrentPageCounterClockwise(createToolbarActionContext())
  }

  async function toggleTheme(): Promise<void> {
    await toggleToolbarTheme(createToolbarActionContext())
  }

  async function changeLanguage(event: Event): Promise<void> {
    const select = event.currentTarget as HTMLSelectElement
    const locale = select.value
    if (isChangingLanguage || !isRegisteredLocaleCode(locale)) {
      select.value = settingsStore.language
      return
    }
    if (locale === settingsStore.language) return

    isChangingLanguage = true
    try {
      await settingsStore.setLanguage(locale)
    } catch (error) {
      select.value = settingsStore.language
      toastStore.toastError(toErrorMessage(error))
    } finally {
      isChangingLanguage = false
    }
  }

  function optionsDialogOpener(event: MouseEvent): HTMLButtonElement | null {
    const button = event.currentTarget
    if (!(button instanceof HTMLButtonElement)) return null
    // The menu action can become hidden as soon as focus moves to the dialog.
    return button.closest('.menu-item')?.querySelector<HTMLButtonElement>('.menu-trigger') ?? button
  }

  function focusOptionsDialog(dialog: HTMLElement, opener: HTMLButtonElement | null) {
    dialog.focus({ preventScroll: true })
    return {
      destroy() {
        const { activeElement, body } = dialog.ownerDocument
        if (opener?.isConnected && (dialog.contains(activeElement) || activeElement === body)) {
          opener.focus({ preventScroll: true })
        }
      },
    }
  }

  function openPrintOptions(event: MouseEvent): void {
    if (showPrintOptions) return
    printOptionsOpener = optionsDialogOpener(event)
    printRangeInput = 'all'
    printFitMode = 'fit-page'
    printScalePercent = 100
    printOptionsError = null
    showPrintOptions = true
  }

  function closePrintOptions(): void {
    const preparation = activePrintPreparation
    activePrintPreparation = null
    showPrintOptions = false
    preparation?.abort()
  }

  onDestroy(closePrintOptions)

  function openSigningOptions(event: MouseEvent): void {
    signingOptionsOpener = optionsDialogOpener(event)
    signingOptionsError = null
    showSigningOptions = true
  }

  async function runPrintWithOptions(): Promise<void> {
    if (isPrintPreparing) return

    const ranges = parsePrintPageRanges(printRangeInput, documentStore.pageCount)
    if (!ranges) {
      printOptionsError = t('toolbar.printDialog.errorPages')
      return
    }
    if (!Number.isFinite(printScalePercent) || printScalePercent < 25 || printScalePercent > 400) {
      printOptionsError = t('toolbar.printDialog.errorScale')
      return
    }

    printOptionsError = null
    const preparation = new AbortController()
    activePrintPreparation = preparation
    try {
      const didPrint = await printDocument(
        createToolbarActionContext(),
        {
          pageRanges: ranges,
          fitMode: printFitMode,
          scalePercent: printFitMode === 'custom-scale' ? printScalePercent : 100,
        },
        preparation.signal
      )
      if (activePrintPreparation !== preparation) return
      if (didPrint) showPrintOptions = false
      else printOptionsError = t('toolbar.printDialog.errorPrepare')
    } catch (error) {
      if (activePrintPreparation !== preparation) return
      console.error('[Toolbar] Failed to prepare print:', error)
      printOptionsError = t('toolbar.printDialog.errorPrepare')
    } finally {
      if (activePrintPreparation === preparation) activePrintPreparation = null
    }
  }

  function activePageIndex(): number {
    return Math.max(documentStore.currentPage - 1, 0)
  }

  function guardDocument(docId: string): { isCurrent: () => boolean; dispose: () => void } {
    let changed = false
    const dispose = documentStore.subscribeActiveDocument(next => {
      if (next !== docId) changed = true
    })
    return {
      isCurrent: () =>
        !changed &&
        documentStore.activeDocument?.docId === docId &&
        annotationStore.currentDocId === docId,
      dispose,
    }
  }

  async function createLocalOverlay(
    payload: SignatureAnnotationPayload,
    options: { width?: number; height?: number; pageIndex?: number; color?: string } = {}
  ): Promise<void> {
    const activeDoc = documentStore.activeDocument
    if (!activeDoc || isFlattening || annotationStore.isReplayingHistory) return

    const { isCurrent, dispose } = guardDocument(activeDoc.docId)
    pendingOverlayPlacements += 1
    try {
      const pageIndex = options.pageIndex ?? activePageIndex()
      const page = await getPageDimensions(activeDoc.docId, pageIndex)
      if (!isCurrent() || annotationStore.isReplayingHistory) return
      const width = Math.min(options.width ?? 220, page.width * 0.84)
      const height = Math.min(options.height ?? 72, page.height * 0.36)

      await annotationStore.createAnnotation(
        {
          pageIndex,
          annotationType: 'Stamp',
          color: options.color ?? '#111111',
          content: encodeSignatureAnnotationContent(payload),
          bounds: {
            x: Math.max(0, (page.width - width) / 2),
            y: Math.max(0, (page.height - height) / 2),
            width,
            height,
          },
        },
        { expectedDocId: activeDoc.docId, isCurrent }
      )
    } finally {
      pendingOverlayPlacements -= 1
      dispose()
    }
  }

  async function addStamp(preset: (typeof STAMP_PRESETS)[number]): Promise<void> {
    await createLocalOverlay(
      textToSignaturePayload({ kind: 'stamp', label: preset, value: preset }),
      {
        width: 220,
        height: 72,
        color: annotationToolStore.activeColor,
      }
    )
  }

  async function addWatermark(): Promise<void> {
    const activeDoc = documentStore.activeDocument
    const text = watermarkText.trim()
    if (!text || !activeDoc || isFlattening || annotationStore.isReplayingHistory) return

    const { isCurrent, dispose } = guardDocument(activeDoc.docId)
    pendingOverlayPlacements += 1
    try {
      const pageCount = documentStore.pageCount
      const inputs: AnnotationInput[] = []
      for (let pageIndex = 0; pageIndex < pageCount; pageIndex += 1) {
        const dimensions = await getPageDimensions(activeDoc.docId, pageIndex)
        if (!isCurrent()) return
        inputs.push({
          pageIndex,
          annotationType: 'Stamp',
          color: '#555555',
          content: encodeSignatureAnnotationContent(
            textToSignaturePayload({ kind: 'watermark', label: text, value: text, opacity: 0.18 })
          ),
          bounds: {
            x: dimensions.width * 0.1,
            y: dimensions.height * 0.38,
            width: dimensions.width * 0.8,
            height: dimensions.height * 0.24,
          },
        })
      }
      if (isCurrent() && !annotationStore.isReplayingHistory)
        await annotationStore.createAnnotations(inputs, {
          expectedDocId: activeDoc.docId,
          isCurrent,
        })
    } finally {
      pendingOverlayPlacements -= 1
      dispose()
    }
  }

  async function placeSignaturePreset(preset: LocalSignaturePreset): Promise<void> {
    await createLocalOverlay(presetToSignaturePayload(preset), {
      width: preset.kind === 'initials' ? 120 : 260,
      height: preset.mode === 'image' ? 96 : 72,
      color: '#111111',
    })
  }

  async function placeDraftSignature(): Promise<void> {
    const value = signatureMode === 'image' ? signatureImageData : signatureText.trim()
    if (!value) {
      signingOptionsError = t('toolbar.signing.errorSignatureRequired')
      return
    }

    signingOptionsError = null
    await createLocalOverlay(
      {
        kind: signatureKind,
        mode: signatureMode,
        label:
          signatureLabel.trim() ||
          (signatureKind === 'initials'
            ? t('toolbar.signing.initials')
            : t('toolbar.signing.signature')),
        value,
        opacity: null,
      },
      {
        width: signatureKind === 'initials' ? 120 : 260,
        height: signatureMode === 'image' ? 96 : 72,
        color: '#111111',
      }
    )
  }

  function saveSignatureDraft(): void {
    const value = signatureMode === 'image' ? signatureImageData : signatureText.trim()
    if (!value) {
      signingOptionsError = t('toolbar.signing.errorSignatureRequired')
      return
    }

    try {
      signatureLibrary = addLocalSignaturePreset({
        kind: signatureKind,
        mode: signatureMode,
        label: signatureLabel,
        value,
      })
      signingOptionsError = null
      toastStore.toastSuccess(t('toolbar.signing.savedPreset'))
    } catch (error) {
      console.error('[Toolbar] Failed to save signature preset:', error)
      signingOptionsError = t('toolbar.signing.errorSavePreset')
    }
  }

  function removeSignaturePreset(id: string): void {
    signatureLibrary = deleteLocalSignaturePreset(id)
  }

  function onSignatureImageSelected(event: Event): void {
    const input = event.target as HTMLInputElement
    const file = input.files?.[0]
    if (!file) return
    if (!file.type.startsWith('image/')) {
      signingOptionsError = t('toolbar.signing.errorImageType')
      return
    }

    const reader = new FileReader()
    reader.onload = () => {
      signatureImageData = typeof reader.result === 'string' ? reader.result : null
      signatureImageName = file.name
      signingOptionsError = null
    }
    reader.onerror = () => {
      signingOptionsError = t('toolbar.signing.errorReadImage')
    }
    reader.readAsDataURL(file)
  }

  function nullableTrimmed(value: string): string | null {
    const trimmed = value.trim()
    return trimmed ? trimmed : null
  }

  function buildHeaderFooterOptions(): PdfHeaderFooterOptions | null {
    const options: PdfHeaderFooterOptions = {
      headerLeft: nullableTrimmed(headerLeft),
      headerCenter: nullableTrimmed(headerCenter),
      headerRight: nullableTrimmed(headerRight),
      footerLeft: nullableTrimmed(footerLeft),
      footerCenter: nullableTrimmed(footerCenter),
      footerRight: nullableTrimmed(footerRight),
      includePageNumbers,
      pageNumberFormat: nullableTrimmed(pageNumberFormat),
      fontSize: 9,
      color: '#111111',
      margin: 36,
    }

    const hasText =
      options.headerLeft ||
      options.headerCenter ||
      options.headerRight ||
      options.footerLeft ||
      options.footerCenter ||
      options.footerRight
    return hasText || includePageNumbers ? options : null
  }

  function buildBatesOptions(): PdfBatesNumberingOptions | null {
    if (!batesEnabled) return null
    if (
      !Number.isInteger(batesStartNumber) ||
      batesStartNumber < 0 ||
      !Number.isInteger(batesDigits) ||
      batesDigits < 1 ||
      batesDigits > 12
    ) {
      signingOptionsError = t('toolbar.signing.errorBatesIntegers')
      return null
    }

    const pageIndices = batesPages.trim()
      ? parseStrictPageList(batesPages, documentStore.pageCount)
      : null
    if (batesPages.trim() && !pageIndices) {
      signingOptionsError = t('toolbar.signing.errorBatesPages')
      return null
    }

    return {
      enabled: true,
      prefix: batesPrefix,
      suffix: batesSuffix,
      startNumber: batesStartNumber,
      digits: batesDigits,
      position: batesPosition,
      fontSize: 9,
      color: '#111111',
      margin: 36,
      pageIndices,
    }
  }

  async function flattenSignedCopy(): Promise<void> {
    const activeDoc = documentStore.activeDocument
    if (!activeDoc || isFlattening || pendingOverlayPlacements > 0) return

    signingOptionsError = null
    if (flattenAnnotationScope === 'selected' && !annotationStore.selectedId) {
      signingOptionsError = t('toolbar.signing.errorSelectMarkup')
      return
    }

    const bates = buildBatesOptions()
    if (signingOptionsError) return

    const request = buildFlattenPdfRequest({
      docId: activeDoc.docId,
      outputPath: '',
      annotations: annotationStore.items.map(annotation => ({
        ...annotation,
        bounds: { ...annotation.bounds },
        ...(annotation.stroke ? { stroke: annotation.stroke.map(point => ({ ...point })) } : {}),
      })),
      annotationScope: flattenAnnotationScope,
      selectedAnnotationId: annotationStore.selectedId,
      headerFooter: buildHeaderFooterOptions(),
      bates,
    })
    const { isCurrent, dispose } = guardDocument(activeDoc.docId)
    isFlattening = true
    let loading = false
    try {
      if (!isCurrent()) return
      const outputPath = await saveDialog({
        filters: [{ name: 'PDF Document', extensions: ['pdf'] }],
        defaultPath: `${(activeDoc.fileName ?? 'document').replace(/\.pdf$/i, '')}_flattened.pdf`,
      })
      if (!outputPath || !isCurrent()) return
      shellStore.setLoading('flatten-pdf')
      loading = true
      await flattenPdf({ ...request, outputPath })
      toastStore.toastSuccess(t('toolbar.signing.flattenedSaved'))
      showSigningOptions = false
    } catch (error) {
      console.error('[Toolbar] Failed to flatten signed PDF:', error)
      toastStore.toastError(t('toolbar.signing.errorFlatten'))
    } finally {
      dispose()
      isFlattening = false
      if (loading) shellStore.clearLoading('flatten-pdf')
    }
  }

  async function deleteSelectedPages(): Promise<void> {
    const activeDoc = documentStore.activeDocument
    if (!activeDoc) return

    const input = window.prompt(
      t('toolbar.pages.deletePagesPrompt'),
      String(documentStore.currentPage)
    )
    if (!input?.trim()) return

    const pageIndices = parsePageList(input, documentStore.pageCount)
    if (pageIndices.length === 0) {
      toastStore.toastError(t('toolbar.pages.noValidPages'))
      return
    }

    const outputPath = await saveDialog({
      filters: [{ name: 'PDF Document', extensions: ['pdf'] }],
      defaultPath: `${activeDoc.fileName ?? 'document'}_pages_deleted.pdf`,
    })
    if (!outputPath) return

    try {
      await deletePages(activeDoc.docId, pageIndices, outputPath)
      toastStore.toastSuccess(t('toolbar.pages.pagesDeleted'))
    } catch (error) {
      console.error('[Toolbar] Failed to delete pages:', error)
      toastStore.toastError(t('toolbar.pages.errorDeletePages'))
    }
  }

  function basePdfName(fileName: string | undefined, suffix: string): string {
    return `${(fileName ?? 'document').replace(/\.pdf$/i, '')}_${suffix}.pdf`
  }

  function redactionMarks(docId = documentStore.activeDocument?.docId) {
    return annotationStore.items
      .filter(annotation => annotation.docId === docId && annotation.annotationType === 'Redaction')
      .map(annotation => ({
        pageIndex: annotation.pageIndex,
        bounds: { ...annotation.bounds },
      }))
  }

  function markRedactionAreas(): void {
    setActiveColor('#111111')
    setTool('redaction')
    toastStore.toastSuccess(t('toolbar.protect.drawRedactionHint'))
  }

  async function searchAndMarkRedactions(): Promise<void> {
    const docId = documentStore.activeDocument?.docId
    if (!docId) return

    const mode = window.prompt(t('toolbar.protect.redactModePrompt'), 'email')?.trim().toLowerCase()
    if (!mode) return

    const kindMap: Record<string, PdfRedactionSearchKind> = {
      exact: 'exactText',
      email: 'email',
      phone: 'phoneLike',
      regex: 'customRegex',
    }
    const kind = kindMap[mode]
    if (!kind) {
      toastStore.toastError(t('toolbar.protect.errorRedactMode'))
      return
    }

    const pattern =
      kind === 'email' || kind === 'phoneLike'
        ? ''
        : window.prompt(
            kind === 'exactText'
              ? t('toolbar.protect.exactTextPrompt')
              : t('toolbar.protect.regexPrompt'),
            ''
          )
    if (pattern === null) return

    const { isCurrent, dispose } = guardDocument(docId)
    shellStore.setLoading('redaction-search')
    try {
      const hits = await searchRedactionTargets({
        docId,
        kind,
        pattern,
        caseSensitive: false,
      })
      if (!isCurrent() || annotationStore.isReplayingHistory) return
      const created = await annotationStore.createAnnotations(
        hits.map(hit => ({
          pageIndex: hit.pageIndex,
          annotationType: 'Redaction',
          color: '#111111',
          content: hit.text,
          bounds: hit.bounds,
        })),
        { select: false, expectedDocId: docId, isCurrent }
      )
      if (isCurrent()) {
        toastStore.toastSuccess(t('toolbar.protect.markedRedactions', { count: created.length }))
      }
    } catch (error) {
      console.error('[Toolbar] Failed to search redaction targets:', error)
      if (isCurrent()) toastStore.toastError(t('toolbar.protect.errorMarkRedactions'))
    } finally {
      dispose()
      shellStore.clearLoading('redaction-search')
    }
  }

  async function applyRedactionMarks(): Promise<void> {
    const activeDoc = documentStore.activeDocument
    if (!activeDoc) return

    const { docId, fileName } = activeDoc
    const marks = redactionMarks(docId)
    if (marks.length === 0) {
      toastStore.toastError(t('toolbar.protect.errorNoRedactionMarks'))
      return
    }

    const outputPath = await saveDialog({
      filters: [{ name: 'PDF Document', extensions: ['pdf'] }],
      defaultPath: basePdfName(fileName, 'redacted'),
    })
    if (!outputPath) return

    shellStore.setLoading('apply-redactions')
    try {
      const result = await applyRedactions({ docId, marks, outputPath })
      toastStore.toastSuccess(
        t('toolbar.protect.redactedSaved', { count: result.rasterizedPageCount })
      )
    } catch (error) {
      const apiError = toApiError(error)
      console.error('[Toolbar] Failed to apply redactions:', apiError)
      toastStore.toastError(apiError.message.trim() || t('toolbar.protect.errorApplyRedactions'))
    } finally {
      shellStore.clearLoading('apply-redactions')
    }
  }

  async function inspectMetadata(): Promise<void> {
    const activeDoc = documentStore.activeDocument
    if (!activeDoc) return
    try {
      const metadata = await inspectDocumentMetadata(activeDoc.docId)
      window.alert(
        [
          t('toolbar.protect.metaTitle', { value: metadata.title ?? '' }),
          t('toolbar.protect.metaAuthor', { value: metadata.author ?? '' }),
          t('toolbar.protect.metaSubject', { value: metadata.subject ?? '' }),
          t('toolbar.protect.metaCreator', { value: metadata.creator ?? '' }),
          t('toolbar.protect.metaProducer', { value: metadata.producer ?? '' }),
          t('toolbar.protect.metaCreated', { value: metadata.creationDate ?? '' }),
          t('toolbar.protect.metaModified', { value: metadata.modificationDate ?? '' }),
          t('toolbar.protect.metaEncrypted', {
            value: metadata.isEncrypted
              ? t('toolbar.protect.metaEncryptedYes')
              : t('toolbar.protect.metaEncryptedNo'),
          }),
        ].join('\n')
      )
    } catch (error) {
      console.error('[Toolbar] Failed to inspect metadata:', error)
      toastStore.toastError(t('toolbar.protect.errorInspectMetadata'))
    }
  }

  async function editMetadataCopy(): Promise<void> {
    const activeDoc = documentStore.activeDocument
    if (!activeDoc) return
    const current = await inspectDocumentMetadata(activeDoc.docId)
    const title =
      window.prompt(t('toolbar.protect.promptDocumentTitle'), current.title ?? '') ?? undefined
    if (title === undefined) return
    const author =
      window.prompt(t('toolbar.protect.promptAuthor'), current.author ?? '') ?? undefined
    if (author === undefined) return
    const subject =
      window.prompt(t('toolbar.protect.promptSubject'), current.subject ?? '') ?? undefined
    if (subject === undefined) return

    const outputPath = await saveDialog({
      filters: [{ name: 'PDF Document', extensions: ['pdf'] }],
      defaultPath: basePdfName(activeDoc.fileName, 'metadata'),
    })
    if (!outputPath) return

    try {
      await updateDocumentMetadata({
        docId: activeDoc.docId,
        updates: { title, author, subject },
        outputPath,
      })
      toastStore.toastSuccess(t('toolbar.protect.metadataUpdated'))
    } catch (error) {
      console.error('[Toolbar] Failed to update metadata:', error)
      toastStore.toastError(t('toolbar.protect.errorUpdateMetadata'))
    }
  }

  async function scrubMetadataCopy(): Promise<void> {
    const activeDoc = documentStore.activeDocument
    if (!activeDoc) return
    const outputPath = await saveDialog({
      filters: [{ name: 'PDF Document', extensions: ['pdf'] }],
      defaultPath: basePdfName(activeDoc.fileName, 'metadata_scrubbed'),
    })
    if (!outputPath) return

    try {
      await scrubDocumentMetadata(activeDoc.docId, outputPath)
      toastStore.toastSuccess(t('toolbar.protect.metadataScrubbed'))
    } catch (error) {
      console.error('[Toolbar] Failed to scrub metadata:', error)
      toastStore.toastError(t('toolbar.protect.errorScrubMetadata'))
    }
  }

  function promptOcrLanguage(): string | null {
    const language = window.prompt(t('toolbar.ocr.promptLanguage'), 'eng')
    if (language === null) return null
    const trimmed = language.trim()
    return trimmed || 'eng'
  }

  function promptOcrPageSegmentationMode(): number | null | undefined {
    const value = window.prompt(t('toolbar.ocr.promptPsm'), '')
    if (value === null) return undefined
    const trimmed = value.trim()
    if (!trimmed) return null
    const parsed = Number(trimmed)
    if (!Number.isInteger(parsed) || parsed < 0 || parsed > 13) {
      toastStore.toastError(t('toolbar.ocr.errorPsm'))
      return undefined
    }
    return parsed
  }

  function promptOcrDpi(): number | null | undefined {
    const value = window.prompt(t('toolbar.ocr.promptDpi'), '200')
    if (value === null) return undefined
    const trimmed = value.trim()
    if (!trimmed) return null
    const parsed = Number(trimmed)
    if (!Number.isFinite(parsed) || parsed < 100 || parsed > 300) {
      toastStore.toastError(t('toolbar.ocr.errorDpi'))
      return undefined
    }
    return parsed
  }

  async function checkOcrAvailability(): Promise<void> {
    shellStore.setLoading('ocr-availability')
    try {
      const availability = await inspectOcrAvailability()
      if (availability.supported) {
        const details = [
          t('toolbar.ocr.detailEngine', { value: availability.engine }),
          t('toolbar.ocr.detailVersion', { value: availability.version ?? '' }),
          t('toolbar.ocr.detailPath', { value: availability.path ?? '' }),
          t('toolbar.ocr.detailLanguages', {
            value: availability.languages.join(', ') || t('toolbar.ocr.languagesNotListed'),
          }),
        ]
        if (availability.reason) {
          details.push(t('toolbar.ocr.detailNote', { value: availability.reason }))
        }
        window.alert(details.join('\n'))
      } else {
        toastStore.toastError(availability.reason ?? t('toolbar.ocr.engineUnavailable'))
      }
    } catch (error) {
      console.error('[Toolbar] Failed to inspect OCR availability:', error)
      toastStore.toastError(t('toolbar.ocr.errorInspectAvailability'))
    } finally {
      shellStore.clearLoading('ocr-availability')
    }
  }

  async function analyzeScannedPages(): Promise<void> {
    const activeDoc = documentStore.activeDocument
    if (!activeDoc || isOcrRunning) return

    isOcrRunning = true
    shellStore.setLoading('ocr-analysis')
    try {
      const analysis = await analyzeOcrPages(activeDoc.docId, 12)
      const flaggedPages = analysis.pages
        .filter(page => page.needsOcr)
        .map(page => page.pageIndex + 1)
        .join(', ')
      window.alert(
        [
          t('toolbar.ocr.analysisPages', { value: analysis.pageCount }),
          t('toolbar.ocr.analysisNeedsOcr', { value: analysis.scannedPageCount }),
          t('toolbar.ocr.analysisThreshold', { value: analysis.minTextChars }),
          t('toolbar.ocr.analysisFlaggedPages', {
            value: flaggedPages || t('toolbar.ocr.analysisFlaggedNone'),
          }),
        ].join('\n')
      )
    } catch (error) {
      console.error('[Toolbar] Failed to analyze OCR pages:', error)
      toastStore.toastError(t('toolbar.ocr.errorAnalyzePages'))
    } finally {
      isOcrRunning = false
      shellStore.clearLoading('ocr-analysis')
    }
  }

  async function ocrCurrentPage(): Promise<void> {
    const activeDoc = documentStore.activeDocument
    if (!activeDoc || isOcrRunning) return

    const language = promptOcrLanguage()
    if (language === null) return
    const pageSegmentationMode = promptOcrPageSegmentationMode()
    if (pageSegmentationMode === undefined) return
    const dpi = promptOcrDpi()
    if (dpi === undefined) return

    isOcrRunning = true
    shellStore.setLoading('ocr-page')
    try {
      const result = await ocrPageText({
        docId: activeDoc.docId,
        pageIndex: activePageIndex(),
        language,
        pageSegmentationMode,
        dpi,
      })
      window.alert(
        [
          t('toolbar.ocr.resultPage', { value: result.pageIndex + 1 }),
          t('toolbar.ocr.resultLanguage', { value: result.language }),
          t('toolbar.ocr.resultWords', { value: result.words.length }),
          t('toolbar.ocr.resultConfidence', {
            value: result.meanConfidence?.toFixed(1) ?? t('toolbar.ocr.resultConfidenceNA'),
          }),
          '',
          result.text.trim() || t('toolbar.ocr.resultNoText'),
        ].join('\n')
      )
    } catch (error) {
      console.error('[Toolbar] Failed to OCR current page:', error)
      toastStore.toastError(t('toolbar.ocr.errorOcrPage'))
    } finally {
      isOcrRunning = false
      shellStore.clearLoading('ocr-page')
    }
  }

  async function exportOcrTextCopy(): Promise<void> {
    const activeDoc = documentStore.activeDocument
    if (!activeDoc || isOcrRunning) return

    const language = promptOcrLanguage()
    if (language === null) return
    const pageSegmentationMode = promptOcrPageSegmentationMode()
    if (pageSegmentationMode === undefined) return
    const dpi = promptOcrDpi()
    if (dpi === undefined) return
    const pagesInput = window.prompt(t('toolbar.ocr.promptPagesForExport'), '')
    if (pagesInput === null) return
    const pageIndices = pagesInput.trim()
      ? parseStrictPageList(pagesInput, documentStore.pageCount)
      : null
    if (pagesInput.trim() && !pageIndices) {
      toastStore.toastError(t('toolbar.ocr.errorPagesList'))
      return
    }

    let outputPath: string | null
    try {
      outputPath = await saveDialog({
        filters: [{ name: 'Text Document', extensions: ['txt'] }],
        defaultPath: `${(activeDoc.fileName ?? 'document').replace(/\.pdf$/i, '')}_ocr.txt`,
      })
    } catch {
      toastStore.toastError(t('errors.saveDialogFailed'))
      return
    }
    if (!outputPath) return

    isOcrRunning = true
    shellStore.setLoading('ocr-export-text')
    try {
      const result = await exportOcrText({
        docId: activeDoc.docId,
        pageIndices,
        language,
        pageSegmentationMode,
        dpi,
        outputPath,
      })
      toastStore.toastSuccess(t('toolbar.ocr.exportedOcrText', { count: result.pageCount }))
    } catch (error) {
      toastStore.toastError(
        t(
          isPendingRedactionError(toApiError(error))
            ? 'toolbar.export.pendingRedactions'
            : 'toolbar.ocr.errorExportText'
        )
      )
    } finally {
      isOcrRunning = false
      shellStore.clearLoading('ocr-export-text')
    }
  }

  function isPageEditorMode(
    mode:
      | 'ocr'
      | 'docx'
      | 'pdfa'
      | 'signatureCheck'
      | 'textExport'
      | 'tableReview'
      | PasswordMode
      | PageEditorMode
  ): mode is PageEditorMode {
    return (
      mode === 'add' ||
      mode === 'addImage' ||
      mode === 'addLink' ||
      mode === 'addRectangle' ||
      mode === 'addOval' ||
      mode === 'addLine' ||
      mode === 'objects' ||
      mode === 'replace'
    )
  }

  function openCopyDialog(
    event: MouseEvent,
    mode:
      | 'ocr'
      | 'docx'
      | 'pdfa'
      | 'signatureCheck'
      | 'textExport'
      | 'tableReview'
      | PasswordMode
      | PageEditorMode,
    textFormat?: TextExportMode
  ): void {
    const active = documentStore.activeDocument
    if (
      !active ||
      isOcrRunning ||
      copyDialog ||
      ((mode === 'docx' ||
        mode === 'pdfa' ||
        mode === 'signatureCheck' ||
        mode === 'textExport' ||
        mode === 'tableReview') &&
        isExporting)
    )
      return
    if (isPageEditorMode(mode)) {
      if (!canEditPage || documentStore.isOpening) return
      onPageEditorChange?.(true)
    }
    const { docId, fileName, filePath } = active
    copyDialog = {
      mode,
      textFormat,
      source: {
        docId,
        fileName,
        filePath,
        pageCount: documentStore.pageCount,
        currentPage: documentStore.currentPage,
      },
      opener: optionsDialogOpener(event),
    }
  }

  function parsePageList(input: string, pageCount: number): number[] {
    const indices = new Set<number>()
    for (const token of input.split(',')) {
      const trimmed = token.trim()
      if (!trimmed) continue
      const [startRaw, endRaw] = trimmed.split('-')
      const start = Number(startRaw)
      const end = endRaw === undefined ? start : Number(endRaw)
      if (!Number.isInteger(start) || !Number.isInteger(end)) continue
      const from = Math.max(1, Math.min(start, end))
      const to = Math.min(pageCount, Math.max(start, end))
      for (let page = from; page <= to; page += 1) {
        indices.add(page - 1)
      }
    }
    return [...indices].sort((a, b) => a - b)
  }

  function parseStrictPageList(input: string, pageCount: number): number[] | null {
    const indices = new Set<number>()
    for (const token of input.split(',')) {
      const trimmed = token.trim()
      if (!/^\d+(?:\s*-\s*\d+)?$/.test(trimmed)) return null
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
      const from = Math.min(start, end)
      const to = Math.max(start, end)
      for (let page = from; page <= to; page += 1) {
        indices.add(page - 1)
      }
    }
    return indices.size > 0 ? [...indices].sort((a, b) => a - b) : null
  }
</script>

<div class="toolbar menu-bar" role="toolbar" aria-label={t('accessibility.mainToolbar')}>
  <nav class="menu-strip" aria-label={t('aria.toolbar.menu')}>
    <div class="menu-item">
      <button class="menu-trigger" type="button">{t('toolbar.menu.file')}</button>
      <div class="menu-panel menu-panel-sm">
        <button class="menu-action primary" onclick={onOpenFile}>{t('toolbar.file.openPdf')}</button
        >
        <button class="menu-action" onclick={onSaveFile} disabled={!hasDoc}
          >{t('toolbar.file.saveAs')}</button
        >
        <button class="menu-action" onclick={onCloseFile} disabled={!hasDoc}
          >{t('toolbar.file.closePdf')}</button
        >
        <div class="menu-divider"></div>
        <button class="menu-action" onclick={openPrintOptions} disabled={!hasDoc}>
          {t('toolbar.print')}
        </button>
      </div>
    </div>

    <div class="menu-item">
      <button class="menu-trigger" type="button">{t('toolbar.menu.home')}</button>
      <div class="menu-panel menu-panel-sm">
        <button
          class="menu-action"
          class:active={annotationToolStore.activeTool === 'select'}
          onclick={() => setTool('select')}
          disabled={!hasDoc}
        >
          {t('toolbar.home.selectTool')}
        </button>
        <button
          class="menu-action"
          class:active={annotationToolStore.activeTool === 'hand'}
          onclick={() => setTool('hand')}
          disabled={!hasDoc}
        >
          {t('toolbar.home.handTool')}
        </button>
        <button
          class="menu-action"
          class:active={searchStore.search.isOpen}
          onclick={() =>
            searchStore.search.isOpen ? searchStore.closeSearch() : searchStore.openSearch()}
          disabled={!hasDoc}
        >
          {t('toolbar.search')}
        </button>
      </div>
    </div>

    <div class="menu-item">
      <button class="menu-trigger" type="button">{t('toolbar.menu.annotate')}</button>
      <div class="menu-panel menu-grid-panel">
        <section class="menu-section">
          <span class="menu-heading">{t('toolbar.annotate.markup')}</span>
          <button
            class="menu-action"
            class:active={annotationToolStore.activeTool === 'highlight'}
            onclick={() => setTool('highlight')}
            disabled={!hasDoc}
          >
            {t('toolbar.tools.highlight')}
          </button>
          <button
            class="menu-action"
            class:active={annotationToolStore.activeTool === 'underline'}
            onclick={() => setTool('underline')}
            disabled={!hasDoc}
          >
            {t('toolbar.tools.underline')}
          </button>
          <button
            class="menu-action"
            class:active={annotationToolStore.activeTool === 'strikethrough'}
            onclick={() => setTool('strikethrough')}
            disabled={!hasDoc}
          >
            {t('toolbar.tools.strikethrough')}
          </button>
          <button
            class="menu-action"
            class:active={annotationToolStore.activeTool === 'text-note'}
            onclick={() => setTool('text-note')}
            disabled={!hasDoc}
          >
            {t('toolbar.annotate.comment')}
          </button>
        </section>

        <section class="menu-section">
          <span class="menu-heading">{t('toolbar.annotate.shapes')}</span>
          <button
            class="menu-action"
            class:active={annotationToolStore.activeTool === 'rectangle'}
            onclick={() => setTool('rectangle')}
            disabled={!hasDoc}
          >
            {t('toolbar.tools.rectangle')}
          </button>
          <button
            class="menu-action"
            class:active={annotationToolStore.activeTool === 'circle'}
            onclick={() => setTool('circle')}
            disabled={!hasDoc}
          >
            {t('toolbar.annotate.oval')}
          </button>
          <button
            class="menu-action"
            class:active={annotationToolStore.activeTool === 'arrow'}
            onclick={() => setTool('arrow')}
            disabled={!hasDoc}
          >
            {t('toolbar.tools.arrow')}
          </button>
          <button
            class="menu-action"
            class:active={annotationToolStore.activeTool === 'draw'}
            onclick={() => setTool('draw')}
            disabled={!hasDoc}
          >
            {t('annotations.freehand')}
          </button>
        </section>

        <section class="menu-section">
          <span class="menu-heading">{t('toolbar.annotate.edit')}</span>
          <button
            class="menu-action"
            onclick={() => annotationStore.deleteSelected()}
            disabled={!hasDoc || !annotationStore.selectedId || annotationStore.isReplayingHistory}
          >
            {t('toolbar.annotate.deleteSelected')}
          </button>
          <span class="menu-heading color-heading">{t('toolbar.annotate.color')}</span>
          <div class="color-grid" aria-label={t('annotations.colorPicker')}>
            {#each ANNOTATION_COLORS as option (option.hex)}
              <button
                class="color-option-btn"
                class:active={annotationToolStore.activeColor === option.hex}
                aria-label={`${option.name} (${option.hex})`}
                title={option.name}
                style="background-color: {option.hex};"
                onclick={() => setActiveColor(option.hex)}
              ></button>
            {/each}
          </div>
        </section>
      </div>
    </div>

    <div class="menu-item">
      <button class="menu-trigger" type="button">{t('toolbar.menu.insert')}</button>
      <div class="menu-panel menu-grid-panel">
        <section class="menu-section">
          <span class="menu-heading">{t('toolbar.insert.objects')}</span>
          <button
            class="menu-action"
            aria-haspopup="dialog"
            onclick={event => openCopyDialog(event, 'add')}
            disabled={!hasDoc ||
              !canEditPage ||
              documentStore.isOpening ||
              isExporting ||
              isOcrRunning ||
              !!copyDialog}
          >
            {t('toolbar.insert.textBox')}
          </button>
          <button
            class="menu-action"
            aria-haspopup="dialog"
            onclick={event => openCopyDialog(event, 'addImage')}
            disabled={!hasDoc ||
              !canEditPage ||
              documentStore.isOpening ||
              isExporting ||
              isOcrRunning ||
              !!copyDialog}
          >
            {t('toolbar.insert.image')}
          </button>
          <button
            class="menu-action"
            aria-haspopup="dialog"
            onclick={event => openCopyDialog(event, 'addLink')}
            disabled={!hasDoc ||
              !canEditPage ||
              documentStore.isOpening ||
              isExporting ||
              isOcrRunning ||
              !!copyDialog}
          >
            {t('toolbar.insert.link')}
          </button>
          <button
            class="menu-action"
            aria-haspopup="dialog"
            onclick={event => openCopyDialog(event, 'objects')}
            disabled={!hasDoc ||
              !canEditPage ||
              documentStore.isOpening ||
              isExporting ||
              isOcrRunning ||
              !!copyDialog}
          >
            {t('toolbar.insert.inspectObjects')}
          </button>
          <button
            class="menu-action"
            aria-haspopup="dialog"
            onclick={event => openCopyDialog(event, 'replace')}
            disabled={!hasDoc ||
              !canEditPage ||
              documentStore.isOpening ||
              isExporting ||
              isOcrRunning ||
              !!copyDialog}
          >
            {t('toolbar.insert.replaceText')}
          </button>
          <button class="menu-action" onclick={openSigningOptions} disabled={!hasDoc}>
            {t('toolbar.insert.signInitials')}
          </button>
          <button class="menu-action" onclick={openSigningOptions} disabled={!hasDoc}>
            {t('toolbar.insert.watermark')}
          </button>
        </section>

        <section class="menu-section">
          <span class="menu-heading">{t('toolbar.insert.directShapes')}</span>
          <button
            class="menu-action"
            aria-haspopup="dialog"
            onclick={event => openCopyDialog(event, 'addRectangle')}
            disabled={!hasDoc ||
              !canEditPage ||
              documentStore.isOpening ||
              isExporting ||
              isOcrRunning ||
              !!copyDialog}
          >
            {t('toolbar.tools.rectangle')}
          </button>
          <button
            class="menu-action"
            aria-haspopup="dialog"
            onclick={event => openCopyDialog(event, 'addOval')}
            disabled={!hasDoc ||
              !canEditPage ||
              documentStore.isOpening ||
              isExporting ||
              isOcrRunning ||
              !!copyDialog}
          >
            {t('toolbar.annotate.oval')}
          </button>
          <button
            class="menu-action"
            aria-haspopup="dialog"
            onclick={event => openCopyDialog(event, 'addLine')}
            disabled={!hasDoc ||
              !canEditPage ||
              documentStore.isOpening ||
              isExporting ||
              isOcrRunning ||
              !!copyDialog}
          >
            {t('toolbar.insert.line')}
          </button>
        </section>

        <section class="menu-section stamp-section">
          <span class="menu-heading">{t('toolbar.insert.stamps')}</span>
          {#each STAMP_PRESETS as preset}
            <button
              class="menu-action"
              onclick={() => addStamp(preset)}
              disabled={!hasDoc || annotationStore.isReplayingHistory}
            >
              {preset}
            </button>
          {/each}
        </section>
      </div>
    </div>

    <div class="menu-item">
      <button class="menu-trigger" type="button">{t('toolbar.menu.pages')}</button>
      <div class="menu-panel menu-grid-panel">
        <section class="menu-section">
          <span class="menu-heading">{t('toolbar.pages.document')}</span>
          <button class="menu-action" onclick={() => shellStore.openModal('merge')}
            >{t('toolbar.pages.merge')}</button
          >
          <button class="menu-action" onclick={() => shellStore.openModal('batch')}>
            {t('toolbar.pages.batchQueue')}
          </button>
          <button
            class="menu-action"
            onclick={() => shellStore.openModal('split')}
            disabled={!hasDoc}
          >
            {t('toolbar.pages.split')}
          </button>
          <button
            class="menu-action"
            onclick={() => shellStore.openModal('reorder')}
            disabled={!hasDoc}
          >
            {t('toolbar.pages.reorder')}
          </button>
          <button class="menu-action" onclick={deleteSelectedPages} disabled={!hasDoc}>
            {t('toolbar.pages.deletePages')}
          </button>
        </section>

        <section class="menu-section">
          <span class="menu-heading">{t('toolbar.pages.page')}</span>
          <button
            class="menu-action"
            onclick={rotateCurrentPageCounterClockwise}
            disabled={!hasDoc}
          >
            {t('toolbar.pages.rotateLeft')}
          </button>
          <button class="menu-action" onclick={rotateCurrentPageClockwise} disabled={!hasDoc}>
            {t('toolbar.pages.rotateRight')}
          </button>
          <button
            class="menu-action"
            onclick={optimizeCurrentPdfLossless}
            disabled={!hasDoc || isExporting}
          >
            {t('toolbar.pages.losslessOptimize')}
          </button>
        </section>
      </div>
    </div>

    <div class="menu-item">
      <button class="menu-trigger" type="button">{t('toolbar.menu.protect')}</button>
      <div class="menu-panel menu-grid-panel">
        <section class="menu-section">
          <span class="menu-heading">{t('toolbar.protect.redaction')}</span>
          <button
            class="menu-action"
            class:active={annotationToolStore.activeTool === 'redaction'}
            onclick={markRedactionAreas}
            disabled={!hasDoc}
          >
            {t('toolbar.protect.markRedactionAreas')}
          </button>
          <button class="menu-action" onclick={searchAndMarkRedactions} disabled={!hasDoc}>
            {t('toolbar.protect.searchAndMark')}
          </button>
          <button
            class="menu-action danger"
            onclick={applyRedactionMarks}
            disabled={!hasDoc || redactionMarks().length === 0}
          >
            {t('toolbar.protect.applyRedactions')}
          </button>
        </section>
        <section class="menu-section">
          <span class="menu-heading">{t('toolbar.protect.metadata')}</span>
          <button class="menu-action" onclick={inspectMetadata} disabled={!hasDoc}>
            {t('toolbar.protect.inspectMetadata')}
          </button>
          <button class="menu-action" onclick={editMetadataCopy} disabled={!hasDoc}>
            {t('toolbar.protect.editMetadataCopy')}
          </button>
          <button class="menu-action" onclick={scrubMetadataCopy} disabled={!hasDoc}>
            {t('toolbar.protect.scrubMetadataCopy')}
          </button>
        </section>
        <div class="menu-divider"></div>
        <section class="menu-section">
          <span class="menu-heading">{t('toolbar.protect.security')}</span>
          <button
            class="menu-action"
            aria-haspopup="dialog"
            onclick={event => openCopyDialog(event, 'signatureCheck')}
            disabled={!hasDoc || isOcrRunning || isExporting || !!copyDialog}
          >
            {t('toolbar.signatureCheck.title')}
          </button>
          <button
            class="menu-action"
            aria-haspopup="dialog"
            onclick={event => openCopyDialog(event, encrypted ? 'change' : 'protect')}
            disabled={!hasDoc || isOcrRunning || !!copyDialog}
          >
            {encrypted ? t('security.changePassword') : t('security.passwordProtect')}
          </button>
          {#if encrypted}
            <button
              class="menu-action"
              aria-haspopup="dialog"
              onclick={event => openCopyDialog(event, 'remove')}
              disabled={isOcrRunning || !!copyDialog}
            >
              {t('security.removePassword')}
            </button>
          {/if}
        </section>
      </div>
    </div>

    <div class="menu-item">
      <button class="menu-trigger" type="button">{t('toolbar.menu.ocr')}</button>
      <div class="menu-panel menu-grid-panel">
        <section class="menu-section">
          <span class="menu-heading">{t('toolbar.ocr.engine')}</span>
          <button class="menu-action" onclick={checkOcrAvailability}>
            {t('toolbar.ocr.checkAvailability')}
          </button>
          <button class="menu-action" onclick={analyzeScannedPages} disabled={!hasDoc}>
            {t('toolbar.ocr.analyzeScannedPages')}
          </button>
        </section>

        <section class="menu-section">
          <span class="menu-heading">{t('toolbar.ocr.recognize')}</span>
          <button class="menu-action" onclick={ocrCurrentPage} disabled={!hasDoc || isOcrRunning}>
            {t('toolbar.ocr.currentPage')}
          </button>
          <button
            class="menu-action"
            onclick={exportOcrTextCopy}
            disabled={!hasDoc || isOcrRunning}
          >
            {t('toolbar.ocr.exportText')}
          </button>
        </section>

        <section class="menu-section">
          <span class="menu-heading">{t('toolbar.ocr.searchablePdf')}</span>
          <button
            class="menu-action"
            onclick={event => openCopyDialog(event, 'ocr')}
            disabled={!hasDoc || isOcrRunning || !!copyDialog}
            aria-haspopup="dialog"
          >
            {t('toolbar.ocr.saveSearchable')}
          </button>
        </section>
      </div>
    </div>

    <div class="menu-item">
      <button class="menu-trigger" type="button">{t('toolbar.menu.export')}</button>
      <div class="menu-panel menu-grid-panel align-right">
        <section class="menu-section">
          <span class="menu-heading">{t('toolbar.export.pdfExport')}</span>
          <label class="image-format">
            {t('toolbar.export.imageFormat')}
            <select
              class="quick-select"
              value={imageOutputFormat}
              onchange={event =>
                (imageOutputFormat = event.currentTarget.value as ImageOutputFormat)}
              disabled={!hasDoc || isExporting}
            >
              <option value="png">PNG</option>
              <option value="jpeg">JPEG</option>
              <option value="tiff">TIFF</option>
            </select>
          </label>
          <button
            class="menu-action"
            onclick={exportCurrentPageAsImage}
            disabled={!hasDoc || isExporting}
          >
            {t('toolbar.export.currentPageImage')}
          </button>
          <button
            class="menu-action"
            onclick={exportDocumentImageBatch}
            disabled={!hasDoc || isExporting}
          >
            {t('toolbar.export.imageBatch')}
          </button>
          <button
            class="menu-action"
            aria-haspopup="dialog"
            onclick={event => openCopyDialog(event, 'textExport', 'txt')}
            disabled={!hasDoc || isExporting || isOcrRunning || !!copyDialog}
          >
            {t('toolbar.export.txt')}
          </button>
          <button
            class="menu-action"
            aria-haspopup="dialog"
            onclick={event => openCopyDialog(event, 'textExport', 'rtf')}
            disabled={!hasDoc || isExporting || isOcrRunning || !!copyDialog}
          >
            {t('toolbar.export.rtf')}
          </button>
          <button
            class="menu-action"
            aria-haspopup="dialog"
            onclick={event => openCopyDialog(event, 'textExport', 'html')}
            disabled={!hasDoc || isExporting || isOcrRunning || !!copyDialog}
          >
            {t('toolbar.export.htmlText')}
          </button>
          <button
            class="menu-action"
            aria-haspopup="dialog"
            onclick={event => openCopyDialog(event, 'textExport', 'xml')}
            disabled={!hasDoc || isExporting || isOcrRunning || !!copyDialog}
          >
            {t('toolbar.export.xml')}
          </button>
          <button
            class="menu-action"
            aria-haspopup="dialog"
            onclick={event => openCopyDialog(event, 'textExport', 'csv')}
            disabled={!hasDoc || isExporting || isOcrRunning || !!copyDialog}
          >
            {t('toolbar.export.csvTables')}
          </button>
          <button
            class="menu-action"
            aria-haspopup="dialog"
            onclick={event => openCopyDialog(event, 'tableReview')}
            disabled={!hasDoc || isExporting || isOcrRunning || !!copyDialog}
            >{t('toolbar.tableReview.title')}</button
          >
          <button
            class="menu-action"
            onclick={optimizeCurrentPdfLossless}
            disabled={!hasDoc || isExporting}
          >
            {t('toolbar.export.losslessOptimize')}
          </button>
          <button
            class="menu-action"
            onclick={openSigningOptions}
            disabled={!hasDoc || isExporting || isFlattening}
          >
            {t('toolbar.export.flattenSignedPdf')}
          </button>
        </section>

        <section class="menu-section">
          <span class="menu-heading">{t('toolbar.export.createPdf')}</span>
          <button class="menu-action" onclick={convertImageFilesToPdf} disabled={isExporting}>
            {t('toolbar.export.imagesToPdf')}
          </button>
          <button
            class="menu-action"
            onclick={() => convertTextLikeFileToPdf('txt')}
            disabled={isExporting}
          >
            {t('toolbar.export.txtToPdf')}
          </button>
          <button
            class="menu-action"
            onclick={() => convertTextLikeFileToPdf('markdown')}
            disabled={isExporting}
          >
            {t('toolbar.export.markdownToPdf')}
          </button>
          <button
            class="menu-action"
            onclick={() => convertTextLikeFileToPdf('html')}
            disabled={isExporting}
          >
            {t('toolbar.export.htmlToPdf')}
          </button>
          <button
            class="menu-action"
            aria-haspopup="dialog"
            onclick={event => openCopyDialog(event, 'pdfa')}
            disabled={!hasDoc || isExporting}
          >
            {t('toolbar.pdfa.title')}
          </button>
          <button
            class="menu-action"
            onclick={event => openCopyDialog(event, 'docx')}
            disabled={!hasDoc || isExporting}
          >
            {t('toolbar.export.docx')}
          </button>
        </section>
      </div>
    </div>
    <label class="language-picker">
      <span>{t('settings.language')}</span>
      <select
        class="quick-select language-select"
        value={settingsStore.language}
        disabled={!settingsStore.loaded}
        aria-busy={isChangingLanguage}
        onchange={changeLanguage}
      >
        {#each availableLocales as locale (locale.code)}
          <option value={locale.code} lang={locale.code} dir={locale.direction}>
            {englishSettings.languageNative[locale.code]}
          </option>
        {/each}
      </select>
    </label>
  </nav>

  <div class="quick-controls" aria-label={t('aria.toolbar.quickControls')}>
    <button
      class="quick-btn"
      onclick={() => shellStore.toggleSidebar()}
      title={t('toolbar.quick.toggleSidebarTitle')}
    >
      {t('toolbar.quick.leftPane')}
    </button>
    <button
      class="quick-btn"
      class:active={searchStore.search.isOpen}
      onclick={() =>
        searchStore.search.isOpen ? searchStore.closeSearch() : searchStore.openSearch()}
      disabled={!hasDoc}
      title={t('toolbar.quick.searchTitle')}
    >
      {t('toolbar.search')}
    </button>
    <button
      class="quick-btn"
      type="button"
      onclick={() => void annotationHistory?.apply('undo')}
      disabled={!canUseHistoryControls || !annotationHistory?.canUndo}
      aria-label={t('annotations.undo')}
      aria-keyshortcuts="Control+Z Meta+Z"
      aria-busy={annotationHistory?.busy}
      title={`${t('annotations.undo')} (${formatShortcut('z', ['ctrl'])})`}
    >
      {t('toolbar.undo')}
    </button>
    <button
      class="quick-btn"
      type="button"
      onclick={() => void annotationHistory?.apply('redo')}
      disabled={!canUseHistoryControls || !annotationHistory?.canRedo}
      aria-label={t('annotations.redo')}
      aria-keyshortcuts="Control+Shift+Z Meta+Shift+Z Control+Y"
      aria-busy={annotationHistory?.busy}
      title={`${t('annotations.redo')} (${formatShortcut('z', ['ctrl', 'shift'])})`}
    >
      {t('toolbar.redo')}
    </button>
    <button
      class="quick-btn compact"
      onclick={() => documentStore.prevPage()}
      disabled={!hasDoc || documentStore.currentPage <= 1}
      title={t('toolbar.quick.previousPageTitle')}
    >
      {t('toolbar.quick.prev')}
    </button>
    <input
      class="quick-input page-input"
      type="text"
      inputmode="numeric"
      value={pageInputValue}
      disabled={!hasDoc}
      aria-label={t('toolbar.pageLabel')}
      onfocus={() => {
        pageInputEditing = true
        pageInputValue = String(documentStore.currentPage)
      }}
      oninput={e => {
        pageInputValue = (e.target as HTMLInputElement).value
      }}
      onblur={commitPage}
      onkeydown={e => {
        if (e.key === 'Enter') commitPage()
        if (e.key === 'Escape') {
          pageInputEditing = false
          pageInputValue = String(documentStore.currentPage)
        }
      }}
    />
    <span class="quick-meta">/ {documentStore.pageCount || '-'}</span>
    <button
      class="quick-btn compact"
      onclick={() => documentStore.nextPage()}
      disabled={!hasDoc || documentStore.currentPage >= documentStore.pageCount}
      title={t('toolbar.quick.nextPageTitle')}
    >
      {t('toolbar.quick.next')}
    </button>
    <button class="quick-btn compact" onclick={() => documentStore.zoomOut()} disabled={!hasDoc}>
      -
    </button>
    <input
      class="quick-input zoom-input"
      type="text"
      value={zoomInputValue}
      disabled={!hasDoc}
      aria-label={t('toolbar.zoomLevel')}
      onfocus={() => {
        zoomInputEditing = true
        zoomInputValue = formatZoomPercent(documentStore.zoomLevel)
      }}
      oninput={e => {
        zoomInputValue = (e.target as HTMLInputElement).value
      }}
      onblur={commitZoom}
      onkeydown={e => {
        if (e.key === 'Enter') commitZoom()
        if (e.key === 'Escape') zoomInputEditing = false
      }}
    />
    <button class="quick-btn compact" onclick={() => documentStore.zoomIn()} disabled={!hasDoc}>
      +
    </button>
    <select
      class="quick-select"
      disabled={!hasDoc}
      aria-label={t('toolbar.zoomPreset')}
      onchange={onZoomPresetChange}
    >
      <option value="fit-width" selected={documentStore.zoomMode === 'fit-width'}
        >{t('toolbar.quick.fitWidth')}</option
      >
      <option value="fit-page" selected={documentStore.zoomMode === 'fit-page'}
        >{t('toolbar.quick.fitPage')}</option
      >
      {#each [50, 75, 100, 125, 150, 200] as percent}
        <option
          value={String(percent)}
          selected={documentStore.zoomMode === 'custom' &&
            Math.round(documentStore.zoomLevel * 100) === percent}
        >
          {percent}%
        </option>
      {/each}
    </select>
    <button class="quick-btn" onclick={toggleTheme} title={t('toolbar.quick.themeTitle')}
      >{t('toolbar.quick.theme')}</button
    >
  </div>
</div>

{#if copyDialog?.mode === 'ocr'}
  <SearchablePdf
    source={copyDialog.source}
    opener={copyDialog.opener}
    parsePages={parseStrictPageList}
    onclose={() => (copyDialog = null)}
  />
{:else if copyDialog?.mode === 'signatureCheck'}
  <SignatureCheck
    source={copyDialog.source}
    opener={copyDialog.opener}
    onclose={() => (copyDialog = null)}
    onBusyChange={busy => (isExporting = busy)}
  />
{:else if copyDialog?.mode === 'pdfa'}
  <PdfaDialog
    source={copyDialog.source}
    opener={copyDialog.opener}
    onclose={() => (copyDialog = null)}
    onBusyChange={busy => (isExporting = busy)}
  />
{:else if copyDialog?.mode === 'textExport' && copyDialog.textFormat}
  <TextExport
    mode={copyDialog.textFormat}
    source={copyDialog.source}
    opener={copyDialog.opener}
    onclose={() => (copyDialog = null)}
    onBusyChange={busy => (isExporting = busy)}
  />
{:else if copyDialog?.mode === 'tableReview'}
  <TableReview
    source={copyDialog.source}
    opener={copyDialog.opener}
    onclose={() => (copyDialog = null)}
    onBusyChange={busy => (isExporting = busy)}
  />
{:else if copyDialog?.mode === 'docx'}
  <WordExport
    source={copyDialog.source}
    opener={copyDialog.opener}
    onclose={() => (copyDialog = null)}
    onBusyChange={busy => (isExporting = busy)}
  />
{:else if copyDialog && isPageEditorMode(copyDialog.mode)}
  <PageEditor
    mode={copyDialog.mode}
    source={copyDialog.source}
    opener={copyDialog.opener}
    onclose={() => {
      copyDialog = null
      onPageEditorChange?.(false)
    }}
  />
{:else if copyDialog && (copyDialog.mode === 'protect' || copyDialog.mode === 'change' || copyDialog.mode === 'remove')}
  <PasswordCopy
    mode={copyDialog.mode}
    source={copyDialog.source}
    opener={copyDialog.opener}
    onclose={() => (copyDialog = null)}
  />
{/if}

{#if showPrintOptions}
  <div
    class="modal-backdrop"
    role="dialog"
    aria-modal="true"
    tabindex="-1"
    aria-label={t('aria.toolbar.printOptions')}
    use:focusOptionsDialog={printOptionsOpener}
    onclick={event => {
      if (event.target === event.currentTarget) closePrintOptions()
    }}
    onkeydown={event => {
      if (event.key === 'Escape') {
        event.preventDefault()
        closePrintOptions()
      }
    }}
  >
    <div class="modal print-options-modal">
      <div class="modal-header">
        <h2 class="modal-title">{t('toolbar.print')}</h2>
        <button class="icon-btn" onclick={closePrintOptions} aria-label={t('actions.close')}>
          <svg width="14" height="14" viewBox="0 0 14 14" fill="none" aria-hidden="true">
            <path
              d="M2 2l10 10M12 2L2 12"
              stroke="currentColor"
              stroke-width="1.5"
              stroke-linecap="round"
            />
          </svg>
        </button>
      </div>

      <div class="modal-body print-options-body">
        <label class="field-label" for="print-range">{t('toolbar.printDialog.pages')}</label>
        <input
          id="print-range"
          class="form-input"
          value={printRangeInput}
          placeholder={t('toolbar.printDialog.pagesPlaceholder')}
          oninput={event => (printRangeInput = (event.target as HTMLInputElement).value)}
        />

        <label class="field-label" for="print-fit">{t('toolbar.printDialog.fit')}</label>
        <select
          id="print-fit"
          class="form-select"
          value={printFitMode}
          onchange={event =>
            (printFitMode = (event.target as HTMLSelectElement).value as typeof printFitMode)}
        >
          <option value="fit-page">{t('toolbar.printDialog.fitPage')}</option>
          <option value="fit-width">{t('toolbar.printDialog.fitWidth')}</option>
          <option value="actual-size">{t('toolbar.printDialog.actualSize')}</option>
          <option value="custom-scale">{t('toolbar.printDialog.customScale')}</option>
        </select>

        {#if printFitMode === 'custom-scale'}
          <label class="field-label" for="print-scale">{t('toolbar.printDialog.scale')}</label>
          <input
            id="print-scale"
            class="form-input"
            type="number"
            min="25"
            max="400"
            value={printScalePercent}
            oninput={event =>
              (printScalePercent = Number((event.target as HTMLInputElement).value))}
          />
        {/if}

        {#if printOptionsError}
          <div class="operation-error" role="alert">{printOptionsError}</div>
        {/if}
      </div>

      <div class="modal-footer">
        <button class="toolbar-btn" onclick={closePrintOptions}>{t('dialog.cancel')}</button>
        <button
          class="toolbar-btn primary"
          onclick={runPrintWithOptions}
          disabled={isPrintPreparing}
        >
          {isPrintPreparing ? t('toolbar.printDialog.preparing') : t('toolbar.print')}
        </button>
      </div>
    </div>
  </div>
{/if}

{#if showSigningOptions}
  <div
    class="modal-backdrop"
    role="dialog"
    aria-modal="true"
    tabindex="-1"
    aria-label={t('aria.toolbar.signingOptions')}
    use:focusOptionsDialog={signingOptionsOpener}
    onclick={event => {
      if (event.target === event.currentTarget) showSigningOptions = false
    }}
    onkeydown={event => {
      if (event.key === 'Escape') {
        event.preventDefault()
        showSigningOptions = false
      }
    }}
  >
    <div class="modal signing-options-modal">
      <div class="modal-header">
        <h2 class="modal-title">{t('toolbar.signing.title')}</h2>
        <button
          class="icon-btn"
          onclick={() => (showSigningOptions = false)}
          aria-label={t('actions.close')}
        >
          <svg width="14" height="14" viewBox="0 0 14 14" fill="none" aria-hidden="true">
            <path
              d="M2 2l10 10M12 2L2 12"
              stroke="currentColor"
              stroke-width="1.5"
              stroke-linecap="round"
            />
          </svg>
        </button>
      </div>

      <div class="modal-body signing-options-body">
        <section class="signing-panel">
          <h3 class="panel-title">{t('toolbar.signing.localLibrary')}</h3>
          <div class="form-grid two-col">
            <label class="field-label" for="signature-kind">{t('toolbar.signing.type')}</label>
            <select
              id="signature-kind"
              class="form-select"
              value={signatureKind}
              onchange={event =>
                (signatureKind = (event.target as HTMLSelectElement).value as LocalSignatureKind)}
            >
              <option value="signature">{t('toolbar.signing.signature')}</option>
              <option value="initials">{t('toolbar.signing.initials')}</option>
            </select>

            <label class="field-label" for="signature-mode">{t('toolbar.signing.source')}</label>
            <select
              id="signature-mode"
              class="form-select"
              value={signatureMode}
              onchange={event =>
                (signatureMode = (event.target as HTMLSelectElement).value as LocalSignatureMode)}
            >
              <option value="text">{t('toolbar.signing.text')}</option>
              <option value="image">{t('toolbar.signing.image')}</option>
            </select>
          </div>

          <label class="field-label" for="signature-label">{t('toolbar.signing.label')}</label>
          <input
            id="signature-label"
            class="form-input"
            value={signatureLabel}
            oninput={event => (signatureLabel = (event.target as HTMLInputElement).value)}
          />

          {#if signatureMode === 'text'}
            <label class="field-label" for="signature-text">{t('toolbar.signing.text')}</label>
            <input
              id="signature-text"
              class="form-input signature-text-input"
              value={signatureText}
              oninput={event => (signatureText = (event.target as HTMLInputElement).value)}
            />
          {:else}
            <label class="field-label" for="signature-image">{t('toolbar.signing.image')}</label>
            <input
              id="signature-image"
              class="form-input file-input"
              type="file"
              accept="image/png,image/jpeg"
              onchange={onSignatureImageSelected}
            />
            {#if signatureImageName}
              <div class="field-note">{signatureImageName}</div>
            {/if}
          {/if}

          <div class="button-row">
            <button class="toolbar-btn" onclick={saveSignatureDraft}
              >{t('toolbar.signing.savePreset')}</button
            >
            <button class="toolbar-btn primary" onclick={placeDraftSignature} disabled={!hasDoc}>
              {t('toolbar.signing.place')}
            </button>
          </div>

          <div class="library-list">
            {#if signatureLibrary.length === 0}
              <div class="empty-state">{t('toolbar.signing.noSavedPresets')}</div>
            {:else}
              {#each signatureLibrary as preset (preset.id)}
                <div class="library-row">
                  <div class="library-meta">
                    <strong>{preset.label}</strong>
                    <span>{preset.kind} · {preset.mode}</span>
                  </div>
                  <button
                    class="toolbar-btn compact"
                    onclick={() => placeSignaturePreset(preset)}
                    disabled={!hasDoc}
                  >
                    {t('toolbar.signing.place')}
                  </button>
                  <button
                    class="toolbar-btn compact"
                    onclick={() => removeSignaturePreset(preset.id)}
                  >
                    {t('toolbar.signing.delete')}
                  </button>
                </div>
              {/each}
            {/if}
          </div>
        </section>

        <section class="signing-panel">
          <h3 class="panel-title">{t('toolbar.signing.stamps')}</h3>
          <label class="field-label" for="stamp-text">{t('toolbar.signing.stampText')}</label>
          <input
            id="stamp-text"
            class="form-input"
            value={stampText}
            oninput={event => (stampText = (event.target as HTMLInputElement).value)}
          />
          <button
            class="toolbar-btn"
            onclick={() =>
              stampText.trim() &&
              createLocalOverlay(
                textToSignaturePayload({
                  kind: 'stamp',
                  label: stampText.trim(),
                  value: stampText.trim(),
                }),
                { width: 220, height: 72, color: annotationToolStore.activeColor }
              )}
            disabled={!hasDoc}
          >
            {t('toolbar.signing.placeStamp')}
          </button>

          <label class="field-label" for="watermark-text">{t('toolbar.signing.watermark')}</label>
          <input
            id="watermark-text"
            class="form-input"
            value={watermarkText}
            oninput={event => (watermarkText = (event.target as HTMLInputElement).value)}
          />
          <button class="toolbar-btn" onclick={addWatermark} disabled={!hasDoc}>
            {t('toolbar.signing.placeOnAllPages')}
          </button>
        </section>

        <section class="signing-panel flatten-panel">
          <h3 class="panel-title">{t('toolbar.signing.flattenCopy')}</h3>
          <div class="form-grid two-col">
            <label class="field-label" for="flatten-scope">{t('toolbar.signing.annotations')}</label
            >
            <select
              id="flatten-scope"
              class="form-select"
              value={flattenAnnotationScope}
              onchange={event =>
                (flattenAnnotationScope = (event.target as HTMLSelectElement)
                  .value as FlattenAnnotationScope)}
            >
              <option value="all">{t('toolbar.signing.allMarkups')}</option>
              <option value="selected">{t('toolbar.signing.selectedMarkup')}</option>
              <option value="none">{t('toolbar.signing.signaturesOnly')}</option>
            </select>

            <label class="field-label" for="page-number-format"
              >{t('toolbar.signing.pageNumbers')}</label
            >
            <input
              id="page-number-format"
              class="form-input"
              value={pageNumberFormat}
              disabled={!includePageNumbers}
              oninput={event => (pageNumberFormat = (event.target as HTMLInputElement).value)}
            />
          </div>

          <label class="checkbox-row">
            <input
              type="checkbox"
              checked={includePageNumbers}
              onchange={event => (includePageNumbers = (event.target as HTMLInputElement).checked)}
            />
            <span>{t('toolbar.signing.includePageNumbers')}</span>
          </label>

          <div class="header-footer-grid">
            <input
              class="form-input"
              placeholder={t('toolbar.signing.headerLeft')}
              value={headerLeft}
              oninput={event => (headerLeft = (event.target as HTMLInputElement).value)}
            />
            <input
              class="form-input"
              placeholder={t('toolbar.signing.headerCenter')}
              value={headerCenter}
              oninput={event => (headerCenter = (event.target as HTMLInputElement).value)}
            />
            <input
              class="form-input"
              placeholder={t('toolbar.signing.headerRight')}
              value={headerRight}
              oninput={event => (headerRight = (event.target as HTMLInputElement).value)}
            />
            <input
              class="form-input"
              placeholder={t('toolbar.signing.footerLeft')}
              value={footerLeft}
              oninput={event => (footerLeft = (event.target as HTMLInputElement).value)}
            />
            <input
              class="form-input"
              placeholder={t('toolbar.signing.footerCenter')}
              value={footerCenter}
              oninput={event => (footerCenter = (event.target as HTMLInputElement).value)}
            />
            <input
              class="form-input"
              placeholder={t('toolbar.signing.footerRight')}
              value={footerRight}
              oninput={event => (footerRight = (event.target as HTMLInputElement).value)}
            />
          </div>

          <label class="checkbox-row">
            <input
              type="checkbox"
              checked={batesEnabled}
              onchange={event => (batesEnabled = (event.target as HTMLInputElement).checked)}
            />
            <span>{t('toolbar.signing.batesNumbering')}</span>
          </label>

          {#if batesEnabled}
            <div class="form-grid bates-grid">
              <input
                class="form-input"
                aria-label={t('aria.toolbar.batesPrefix')}
                placeholder={t('toolbar.signing.prefix')}
                value={batesPrefix}
                oninput={event => (batesPrefix = (event.target as HTMLInputElement).value)}
              />
              <input
                class="form-input"
                aria-label={t('aria.toolbar.batesSuffix')}
                placeholder={t('toolbar.signing.suffix')}
                value={batesSuffix}
                oninput={event => (batesSuffix = (event.target as HTMLInputElement).value)}
              />
              <input
                class="form-input"
                aria-label={t('aria.toolbar.batesStart')}
                type="number"
                min="0"
                value={batesStartNumber}
                oninput={event =>
                  (batesStartNumber = Number((event.target as HTMLInputElement).value))}
              />
              <input
                class="form-input"
                aria-label={t('aria.toolbar.batesDigits')}
                type="number"
                min="1"
                max="12"
                value={batesDigits}
                oninput={event => (batesDigits = Number((event.target as HTMLInputElement).value))}
              />
              <select
                class="form-select"
                aria-label={t('aria.toolbar.batesPosition')}
                value={batesPosition}
                onchange={event =>
                  (batesPosition = (event.target as HTMLSelectElement)
                    .value as PdfBatesNumberingOptions['position'])}
              >
                <option value="bottom-right">{t('toolbar.signing.bottomRight')}</option>
                <option value="bottom-left">{t('toolbar.signing.bottomLeft')}</option>
                <option value="top-right">{t('toolbar.signing.topRight')}</option>
                <option value="top-left">{t('toolbar.signing.topLeft')}</option>
              </select>
              <input
                class="form-input"
                aria-label={t('aria.toolbar.batesPages')}
                placeholder={t('toolbar.signing.batesPagesPlaceholder')}
                value={batesPages}
                oninput={event => (batesPages = (event.target as HTMLInputElement).value)}
              />
            </div>
          {/if}

          {#if signingOptionsError}
            <div class="operation-error" role="alert">{signingOptionsError}</div>
          {/if}

          <button
            class="toolbar-btn primary wide"
            onclick={flattenSignedCopy}
            disabled={!hasDoc || isFlattening || pendingOverlayPlacements > 0}
          >
            {isFlattening
              ? t('toolbar.signing.flattening')
              : t('toolbar.signing.saveFlattenedCopy')}
          </button>
        </section>
      </div>
    </div>
  </div>
{/if}

<style>
  .print-options-modal {
    width: 360px;
    max-width: 92vw;
  }

  .signing-options-modal {
    width: min(980px, 94vw);
    max-height: min(86vh, 760px);
    overflow: hidden;
  }

  .print-options-body {
    display: grid;
    gap: var(--space-3);
    padding: var(--space-6);
  }

  .signing-options-body {
    display: grid;
    grid-template-columns: minmax(260px, 1fr) minmax(220px, 0.8fr) minmax(320px, 1.2fr);
    gap: var(--space-4);
    max-height: calc(min(86vh, 760px) - 64px);
    overflow: auto;
    padding: var(--space-5);
  }

  .signing-panel {
    display: flex;
    flex-direction: column;
    gap: var(--space-3);
    min-width: 0;
  }

  .flatten-panel {
    min-width: 320px;
  }

  .panel-title {
    color: var(--text-primary);
    font-size: var(--text-sm);
    font-weight: var(--weight-semibold);
    line-height: var(--leading-snug);
    margin: 0;
  }

  .form-grid {
    display: grid;
    gap: var(--space-2);
  }

  .two-col {
    grid-template-columns: auto minmax(0, 1fr);
    align-items: center;
  }

  .button-row {
    display: flex;
    gap: var(--space-2);
  }

  .toolbar-btn.compact {
    min-height: 26px;
    padding: 0 var(--space-2);
  }

  .toolbar-btn.wide {
    justify-content: center;
    width: 100%;
  }

  .signature-text-input {
    font-family: cursive;
    font-size: 18px;
  }

  .file-input {
    height: auto;
    padding-block: var(--space-2);
  }

  .field-note,
  .empty-state {
    color: var(--text-muted);
    font-size: var(--text-xs);
  }

  .library-list {
    display: grid;
    gap: var(--space-2);
    max-height: 220px;
    overflow: auto;
  }

  .library-row {
    display: grid;
    grid-template-columns: minmax(0, 1fr) auto auto;
    align-items: center;
    gap: var(--space-2);
    padding: var(--space-2);
    border: var(--border-width) solid var(--border-subtle);
    border-radius: var(--border-radius-sm);
  }

  .library-meta {
    display: flex;
    flex-direction: column;
    gap: 2px;
    min-width: 0;
  }

  .library-meta strong,
  .library-meta span {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }

  .library-meta strong {
    color: var(--text-primary);
    font-size: var(--text-sm);
    font-weight: var(--weight-semibold);
  }

  .library-meta span {
    color: var(--text-muted);
    font-size: var(--text-xs);
    text-transform: capitalize;
  }

  .checkbox-row {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    color: var(--text-primary);
    font-size: var(--text-sm);
  }

  .header-footer-grid {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: var(--space-2);
  }

  .bates-grid {
    grid-template-columns: repeat(2, minmax(0, 1fr));
  }

  .operation-error {
    padding: var(--space-3);
    background-color: var(--color-danger-50);
    border: var(--border-width) solid var(--color-danger-500);
    border-radius: var(--border-radius-sm);
    font-size: var(--text-sm);
    color: var(--text-danger);
  }

  .menu-bar {
    position: relative;
    z-index: 120;
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
    width: 100%;
    /* Let a second row reserve space above the viewer, even in longer locales. */
    height: auto;
    min-height: var(--toolbar-height);
    padding: var(--space-1) var(--space-3);
    border-bottom: var(--border-width) solid var(--border-default);
    background: var(--surface-panel);
    box-shadow: 0 1px 0 rgba(0, 0, 0, 0.05);
  }

  .menu-strip {
    display: flex;
    align-items: stretch;
    gap: var(--space-1);
    flex-wrap: wrap;
  }

  .menu-item {
    position: relative;
    display: flex;
    align-items: center;
  }

  .menu-trigger {
    height: 32px;
    border: 0;
    border-radius: var(--border-radius-sm);
    background: transparent;
    color: var(--text-primary);
    cursor: default;
    font-size: var(--text-sm);
    font-weight: var(--weight-semibold);
    padding: 0 var(--space-3);
  }

  .menu-item:hover .menu-trigger,
  .menu-item:focus-within .menu-trigger {
    background: var(--surface-raised);
  }

  .menu-panel {
    position: absolute;
    top: calc(100% + 4px);
    inset-inline-start: 0;
    z-index: 500;
    display: none;
    flex-direction: column;
    gap: var(--space-1);
    min-width: 190px;
    padding: var(--space-2);
    border: var(--border-width) solid var(--border-default);
    border-radius: var(--border-radius-md);
    background: var(--surface-panel);
    color: var(--text-primary);
    box-shadow: 0 14px 36px rgba(0, 0, 0, 0.22);
  }

  .menu-item:hover .menu-panel,
  .menu-item:focus-within .menu-panel {
    display: flex;
  }

  .menu-grid-panel {
    display: none;
    grid-template-columns: repeat(2, minmax(170px, 1fr));
    gap: var(--space-3);
    width: max-content;
    max-width: min(620px, calc(100vw - 24px));
  }

  .menu-item:hover .menu-grid-panel,
  .menu-item:focus-within .menu-grid-panel {
    display: grid;
  }

  .menu-panel-sm {
    width: 205px;
  }

  .align-right {
    inset-inline-end: 0;
    inset-inline-start: auto;
  }

  .menu-section {
    display: flex;
    flex-direction: column;
    gap: var(--space-1);
    min-width: 170px;
  }

  .stamp-section {
    min-width: 230px;
  }

  .menu-heading {
    color: var(--text-muted);
    font-size: 10px;
    font-weight: var(--weight-semibold);
    letter-spacing: 0.04em;
    line-height: 1;
    margin: var(--space-1) var(--space-1) var(--space-1);
    text-transform: uppercase;
  }

  .color-heading {
    margin-top: var(--space-3);
  }

  .menu-divider {
    height: 1px;
    margin: var(--space-2) 0;
    background: var(--border-subtle);
  }

  .menu-action {
    display: flex;
    align-items: center;
    width: 100%;
    min-height: 28px;
    border: 0;
    border-radius: var(--border-radius-sm);
    background: transparent;
    color: var(--text-primary);
    cursor: pointer;
    font-size: var(--text-sm);
    line-height: var(--leading-snug);
    padding: var(--space-2) var(--space-2);
    text-align: left;
    white-space: nowrap;
  }

  .menu-action:hover,
  .menu-action:focus-visible,
  .menu-action.active {
    background: var(--surface-raised);
    outline: none;
  }

  .menu-action.primary {
    font-weight: var(--weight-semibold);
  }

  .menu-action.danger {
    color: #b91c1c;
    font-weight: var(--weight-semibold);
  }

  .menu-action:disabled,
  .quick-btn:disabled,
  .quick-input:disabled,
  .quick-select:disabled {
    cursor: not-allowed;
    opacity: 0.45;
  }

  .color-grid {
    display: grid;
    grid-template-columns: repeat(4, 22px);
    gap: var(--space-1);
    padding: 0 var(--space-1);
  }

  .color-option-btn {
    width: 18px;
    height: 18px;
    border: 1px solid var(--border-default);
    border-radius: 50%;
    cursor: pointer;
    padding: 0;
  }

  .color-option-btn.active {
    border: 2px solid var(--border-focus);
    transform: scale(1.1);
  }

  .quick-controls {
    display: flex;
    align-items: center;
    gap: var(--space-1);
    flex-wrap: wrap;
    margin-inline-start: auto;
  }

  .quick-btn,
  .quick-input,
  .quick-select {
    height: 28px;
    border: var(--border-width) solid var(--border-default);
    border-radius: var(--border-radius-sm);
    background: var(--surface-raised);
    color: var(--text-primary);
    font-size: var(--text-xs);
  }

  .quick-btn {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    padding: 0 var(--space-2);
    white-space: nowrap;
  }

  .quick-btn.active {
    border-color: var(--border-focus);
  }

  .quick-btn.compact {
    min-width: 30px;
  }

  .quick-input,
  .quick-select {
    padding: 0 var(--space-2);
  }

  .page-input {
    width: 44px;
  }

  .zoom-input {
    width: 54px;
  }

  .quick-select {
    width: 92px;
  }

  .image-format {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    padding-inline: var(--space-2);
    font-size: var(--text-xs);
  }

  .language-picker {
    display: inline-flex;
    align-items: center;
    gap: var(--space-1);
    margin-inline-start: var(--space-2);
    color: var(--text-primary);
    font-size: var(--text-xs);
    white-space: nowrap;
  }

  .language-select {
    width: auto;
    min-width: 6rem;
  }

  .quick-meta {
    color: var(--text-muted);
    font-size: var(--text-xs);
    white-space: nowrap;
  }

  @media (max-width: 860px) {
    .signing-options-body {
      grid-template-columns: 1fr;
    }

    .header-footer-grid,
    .bates-grid {
      grid-template-columns: 1fr;
    }
  }
</style>
