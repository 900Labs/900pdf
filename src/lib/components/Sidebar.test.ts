// @vitest-environment happy-dom

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { mount, unmount } from 'svelte'
import Sidebar from './Sidebar.svelte'
import type { Annotation } from '$lib/api/annotations/index.js'
import type { PdfFormField } from '$lib/api/pdf/index.js'
import { presentUiOperationError } from '$lib/stores/ui/index.js'
import type { SidebarTab } from '$lib/stores/ui/index.js'

const { openDialogMock, saveDialogMock } = vi.hoisted(() => ({
  openDialogMock: vi.fn(),
  saveDialogMock: vi.fn(),
}))

const { documentStoreMock } = vi.hoisted(() => ({
  documentStoreMock: {
    subscribeActiveDocument: vi.fn((listener: (docId: string | null) => void) => {
      listener('doc-1')
      return () => {}
    }),
  },
}))

const {
  comparePdfsMock,
  getOutlineMock,
  inspectPageBoxesMock,
  inspectPdfAccessibilityMock,
  inspectPdfTagTreeMock,
  measurePdfGeometryMock,
} = vi.hoisted(() => ({
  comparePdfsMock: vi.fn(),
  getOutlineMock: vi.fn(),
  inspectPageBoxesMock: vi.fn(),
  inspectPdfAccessibilityMock: vi.fn(),
  inspectPdfTagTreeMock: vi.fn(),
  measurePdfGeometryMock: vi.fn(),
}))

const { annotationStoreMock, formStoreMock, settingsStoreMock, toastStoreMock } = vi.hoisted(
  () => ({
    annotationStoreMock: {
      items: [] as Annotation[],
      currentDocId: 'doc-1' as string | null,
      selectedId: null as string | null,
      selectAnnotation: vi.fn(),
      updateAnnotationStatus: vi.fn(),
      addReply: vi.fn(),
      deleteAnnotation: vi.fn(),
      exportAnnotationsToFile: vi.fn(),
      importAnnotationsFromFile: vi.fn(),
      exportReviewPackageToFile: vi.fn(),
      exportAnnotationSummaryCsv: vi.fn(),
      importReviewPackageFromFile: vi.fn(),
    },
    formStoreMock: {
      isLoading: false,
      isSaving: false,
      fields: [] as PdfFormField[],
      validationErrors: [],
      dirty: false,
      saveFilledCopyWithDialog: vi.fn(),
      resetDrafts: vi.fn(),
      valueFor: vi.fn(() => ''),
      errorFor: vi.fn(() => null),
      setValue: vi.fn(),
    },
    settingsStoreMock: {
      sidebarWidth: 320,
      setSidebarWidth: vi.fn(),
    },
    toastStoreMock: {
      toastError: vi.fn(),
      toastSuccess: vi.fn(),
    },
  })
)

vi.mock('@tauri-apps/plugin-dialog', () => ({
  open: openDialogMock,
  save: saveDialogMock,
}))

vi.mock('$lib/stores/app.js', () => ({
  annotationStore: annotationStoreMock,
  documentStore: documentStoreMock,
  formStore: formStoreMock,
}))

vi.mock('$lib/stores/settings/index.js', () => ({
  settingsStore: settingsStoreMock,
}))

vi.mock('$lib/stores/ui/index.js', () => ({
  presentUiOperationError: vi.fn(),
  toastStore: toastStoreMock,
}))

vi.mock('$lib/api/pdf/index.js', () => ({
  comparePdfs: comparePdfsMock,
  getOutline: getOutlineMock,
  inspectPageBoxes: inspectPageBoxesMock,
  inspectPdfAccessibility: inspectPdfAccessibilityMock,
  inspectPdfTagTree: inspectPdfTagTreeMock,
  measurePdfGeometry: measurePdfGeometryMock,
}))

vi.mock('$lib/api/bookmarks/index.js', () => ({
  addBookmark: vi.fn(),
  deleteBookmark: vi.fn(),
  getBookmarks: vi.fn().mockResolvedValue([]),
}))

vi.mock('$lib/i18n/index.js', () => ({
  t: (key: string, params?: Record<string, unknown>) =>
    params ? `${key}:${JSON.stringify(params)}` : key,
}))

function annotation(overrides: Partial<Annotation> = {}): Annotation {
  return {
    id: 'ann-1',
    docId: 'doc-1',
    pageIndex: 0,
    annotationType: 'TextNote',
    status: 'open',
    color: '#ffff00',
    content: 'Review this',
    bounds: { x: 0, y: 0, width: 10, height: 10 },
    replies: [],
    createdAt: '2026-07-03T00:00:00Z',
    updatedAt: '2026-07-03T00:00:00Z',
    ...overrides,
  }
}

function mountSidebar(onPageClick = vi.fn(), activeTab: SidebarTab = 'annotations'): object {
  return mount(Sidebar, {
    target: document.body,
    props: {
      open: true,
      activeTab,
      docId: 'doc-1',
      pageCount: 2,
      currentPage: 1,
      onTabChange: vi.fn(),
      onPageClick,
    },
  })
}

function findButton(label: string): HTMLButtonElement {
  const button = [...document.querySelectorAll('button')].find(
    element => element.textContent.trim() === label
  )
  if (!button) throw new Error(`Missing sidebar button ${label}`)
  return button
}

function deferred<T>(): { promise: Promise<T>; resolve: (value: T) => void } {
  let resolve!: (value: T) => void
  const promise = new Promise<T>(done => {
    resolve = done
  })
  return { promise, resolve }
}

describe('Sidebar review controls', () => {
  let mounted: object | undefined

  beforeEach(() => {
    document.body.innerHTML = ''
    openDialogMock.mockReset()
    saveDialogMock.mockReset()
    documentStoreMock.subscribeActiveDocument.mockReset()
    formStoreMock.fields = []
    formStoreMock.saveFilledCopyWithDialog.mockReset()
    toastStoreMock.toastError.mockReset()
    toastStoreMock.toastSuccess.mockReset()
    vi.mocked(presentUiOperationError).mockReset()
    annotationStoreMock.items = [annotation()]
    annotationStoreMock.currentDocId = 'doc-1'
    annotationStoreMock.selectedId = null
    annotationStoreMock.selectAnnotation.mockReset()
    annotationStoreMock.exportAnnotationsToFile.mockReset()
    annotationStoreMock.importAnnotationsFromFile.mockReset()
    annotationStoreMock.exportReviewPackageToFile.mockReset()
    annotationStoreMock.exportAnnotationSummaryCsv.mockReset()
    annotationStoreMock.importReviewPackageFromFile.mockReset()
    annotationStoreMock.updateAnnotationStatus.mockReset().mockResolvedValue(annotation())
    annotationStoreMock.addReply.mockReset().mockResolvedValue(
      annotation({
        replies: [
          {
            id: 'reply-1',
            annotationId: 'ann-1',
            author: 'Reviewer',
            content: 'Looks good',
            createdAt: '2026-07-03T00:00:00Z',
          },
        ],
      })
    )
    annotationStoreMock.deleteAnnotation.mockReset().mockResolvedValue(undefined)
    getOutlineMock.mockReset().mockResolvedValue([])
    comparePdfsMock.mockReset()
    inspectPdfAccessibilityMock.mockReset().mockResolvedValue({
      docId: 'doc-1',
      pageCount: 1,
      isTagged: false,
      hasLanguage: false,
      hasTitle: true,
      outlineItemCount: 0,
      linkAnnotationCount: 1,
      imageObjectCount: 0,
      imagesWithAltTextCount: 0,
      pages: [
        {
          pageIndex: 0,
          width: 612,
          height: 792,
          textObjectCount: 3,
          imageObjectCount: 0,
          imagesWithAltTextCount: 0,
          linkAnnotationCount: 1,
          hasCropBox: false,
          hasBleedBox: false,
          hasTrimBox: false,
          hasArtBox: false,
          warnings: [],
        },
      ],
      issues: [
        {
          severity: 'error',
          category: 'tagging',
          message: 'PDF is not tagged.',
          pageIndex: null,
          objectKind: null,
        },
      ],
      tagTree: { isTagged: false, hasStructTreeRoot: false, root: null, warnings: [] },
      warnings: [],
    })
    inspectPdfTagTreeMock
      .mockReset()
      .mockResolvedValue({ isTagged: false, hasStructTreeRoot: false, root: null, warnings: [] })
    inspectPageBoxesMock.mockReset().mockResolvedValue({
      pageIndex: 0,
      rotation: 0,
      mediaBox: { name: 'mediaBox', x: 0, y: 0, width: 612, height: 792, inherited: false },
      cropBox: null,
      bleedBox: null,
      trimBox: null,
      artBox: null,
      warnings: [],
    })
    measurePdfGeometryMock.mockReset().mockResolvedValue({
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
  })

  afterEach(() => {
    if (mounted) {
      unmount(mounted)
      mounted = undefined
    }
  })

  it.each(['saved', 'cancelled', 'stale'] as const)(
    'reports a %s form save for the originating document',
    async outcome => {
      formStoreMock.fields = [
        {
          name: 'applicant.name',
          label: 'Applicant name',
          fieldType: 'text',
          value: '',
          readOnly: false,
          required: false,
          multiline: false,
          maxLength: null,
          options: [],
          widgets: [],
        },
      ]
      const selectedPath = outcome === 'cancelled' ? null : '/tmp/filled.pdf'
      const observedPath = vi.fn()
      saveDialogMock.mockResolvedValueOnce(selectedPath)
      formStoreMock.saveFilledCopyWithDialog.mockImplementation(
        async (_docId: string, selectPath: () => Promise<string | null>) => {
          observedPath(await selectPath())
          return outcome
        }
      )
      mounted = mountSidebar(vi.fn(), 'forms')
      findButton('forms.saveFilledCopy').click()

      expect(formStoreMock.saveFilledCopyWithDialog).toHaveBeenCalledExactlyOnceWith(
        'doc-1',
        expect.any(Function),
        { requireActive: true }
      )
      expect(saveDialogMock).toHaveBeenCalledExactlyOnceWith({
        defaultPath: 'filled-form.pdf',
        filters: [{ name: 'PDF Document', extensions: ['pdf'] }],
      })
      await vi.waitFor(() => expect(observedPath).toHaveBeenCalledExactlyOnceWith(selectedPath))
      expect(toastStoreMock.toastSuccess.mock.calls).toEqual(
        outcome === 'saved' ? [['forms.saveSuccess']] : []
      )
      expect(toastStoreMock.toastError.mock.calls).toEqual(
        outcome === 'stale' ? [['forms.saveStale']] : []
      )
    }
  )

  it('keeps reply typing keyboard events inside the input', () => {
    const onPageClick = vi.fn()
    mounted = mountSidebar(onPageClick)

    const input = document.querySelector<HTMLInputElement>('.annotation-reply-input')
    expect(input).not.toBeNull()

    const event = new KeyboardEvent('keydown', {
      key: ' ',
      bubbles: true,
      cancelable: true,
    })
    const dispatched = input!.dispatchEvent(event)

    expect(dispatched).toBe(true)
    expect(event.defaultPrevented).toBe(false)
    expect(annotationStoreMock.selectAnnotation).not.toHaveBeenCalled()
    expect(onPageClick).not.toHaveBeenCalled()
  })

  it('keeps status select keyboard events out of the annotation row shortcut', () => {
    const onPageClick = vi.fn()
    mounted = mountSidebar(onPageClick)

    const select = document.querySelector<HTMLSelectElement>('.annotation-status-select')
    expect(select).not.toBeNull()

    const event = new KeyboardEvent('keydown', {
      key: 'Enter',
      bubbles: true,
      cancelable: true,
    })
    const dispatched = select!.dispatchEvent(event)

    expect(dispatched).toBe(true)
    expect(event.defaultPrevented).toBe(false)
    expect(annotationStoreMock.selectAnnotation).not.toHaveBeenCalled()
    expect(onPageClick).not.toHaveBeenCalled()
  })

  it('exports and imports plain annotations through their desktop JSON dialogs', async () => {
    const path = '/tmp/annotation-backup.json'
    saveDialogMock.mockResolvedValueOnce(path)
    openDialogMock.mockResolvedValueOnce(path)
    annotationStoreMock.exportAnnotationsToFile.mockResolvedValueOnce(path)
    annotationStoreMock.importAnnotationsFromFile.mockResolvedValueOnce(2)
    mounted = mountSidebar()

    findButton('annotations.exportAnnotations').click()
    await vi.waitFor(() =>
      expect(toastStoreMock.toastSuccess).toHaveBeenLastCalledWith('annotations.exportSuccess')
    )
    expect(saveDialogMock).toHaveBeenCalledExactlyOnceWith({
      defaultPath: '900pdf-annotations.json',
      filters: [{ name: 'JSON', extensions: ['json'] }],
    })
    expect(annotationStoreMock.exportAnnotationsToFile).toHaveBeenCalledExactlyOnceWith(path)

    findButton('annotations.importAnnotations').click()
    await vi.waitFor(() =>
      expect(toastStoreMock.toastSuccess).toHaveBeenLastCalledWith(
        'annotations.importSuccess:{"count":2}'
      )
    )
    expect(openDialogMock).toHaveBeenCalledExactlyOnceWith({
      multiple: false,
      filters: [{ name: 'JSON', extensions: ['json'] }],
    })
    expect(annotationStoreMock.importAnnotationsFromFile).toHaveBeenCalledExactlyOnceWith(path)
    expect(annotationStoreMock.exportReviewPackageToFile).not.toHaveBeenCalled()
    expect(annotationStoreMock.importReviewPackageFromFile).not.toHaveBeenCalled()
  })

  it('exports a CSV summary without changing either JSON format', async () => {
    const path = 'review.csv'
    saveDialogMock.mockResolvedValueOnce(path)
    annotationStoreMock.exportAnnotationSummaryCsv.mockResolvedValueOnce(path)
    mounted = mountSidebar()

    findButton('annotations.exportReviewCsv').click()
    await vi.waitFor(() =>
      expect(toastStoreMock.toastSuccess).toHaveBeenCalledExactlyOnceWith(
        'annotations.exportSuccess'
      )
    )
    expect(saveDialogMock).toHaveBeenCalledExactlyOnceWith({
      defaultPath: '900pdf-review.csv',
      filters: [{ name: 'CSV', extensions: ['csv'] }],
    })
    expect(annotationStoreMock.exportAnnotationSummaryCsv).toHaveBeenCalledExactlyOnceWith(path)
    expect(annotationStoreMock.exportReviewPackageToFile).not.toHaveBeenCalled()
    expect(annotationStoreMock.exportAnnotationsToFile).not.toHaveBeenCalled()
  })

  it('continues to export versioned review packages from their separate control', async () => {
    const path = '/tmp/review-package.json'
    saveDialogMock.mockResolvedValueOnce(path)
    annotationStoreMock.exportReviewPackageToFile.mockResolvedValueOnce(path)
    mounted = mountSidebar()

    findButton('annotations.exportReviewPackage').click()
    await vi.waitFor(() =>
      expect(toastStoreMock.toastSuccess).toHaveBeenLastCalledWith(
        'annotations.reviewPackageExportSuccess'
      )
    )
    expect(saveDialogMock).toHaveBeenCalledExactlyOnceWith({
      defaultPath: '900pdf-review-package.json',
      filters: [{ name: 'JSON', extensions: ['json'] }],
    })
    expect(annotationStoreMock.exportReviewPackageToFile).toHaveBeenCalledExactlyOnceWith(path)
    expect(annotationStoreMock.exportAnnotationsToFile).not.toHaveBeenCalled()
  })

  it.each([
    ['annotations.importAnnotations', 'importAnnotationsFromFile', 'importReviewPackageFromFile'],
    ['annotations.importReviewPackage', 'importReviewPackageFromFile', 'importAnnotationsFromFile'],
  ] as const)(
    'reports wrong-format errors from %s without trying the other format',
    async (label, importer, otherImporter) => {
      const path = '/tmp/wrong-format.json'
      const invalidFormat = new Error('Invalid JSON format')
      openDialogMock.mockResolvedValueOnce(path)
      annotationStoreMock[importer].mockRejectedValueOnce(invalidFormat)
      mounted = mountSidebar()

      findButton(label).click()
      await vi.waitFor(() =>
        expect(presentUiOperationError).toHaveBeenCalledWith(
          invalidFormat,
          expect.objectContaining({ fallbackKey: 'errors.invalidInput' })
        )
      )
      expect(annotationStoreMock[importer]).toHaveBeenCalledExactlyOnceWith(path)
      expect(annotationStoreMock[otherImporter]).not.toHaveBeenCalled()
      expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    }
  )

  it.each([
    ['annotations.importAnnotations', openDialogMock],
    ['annotations.exportAnnotations', saveDialogMock],
    ['annotations.exportReviewCsv', saveDialogMock],
  ] as const)(
    'discards the file chosen by %s after switching away and back',
    async (label, dialog) => {
      const pending = deferred<string>()
      const unsubscribe = vi.fn()
      let notify!: (docId: string | null) => void
      documentStoreMock.subscribeActiveDocument.mockImplementationOnce(listener => {
        notify = listener
        listener('doc-1')
        return unsubscribe
      })
      dialog.mockReturnValueOnce(pending.promise)
      mounted = mountSidebar()

      findButton(label).click()
      annotationStoreMock.currentDocId = 'doc-2'
      notify('doc-2')
      annotationStoreMock.currentDocId = 'doc-1'
      notify('doc-1')
      pending.resolve('/tmp/annotation-backup.json')

      await vi.waitFor(() => expect(unsubscribe).toHaveBeenCalledOnce())
      expect(annotationStoreMock.exportAnnotationsToFile).not.toHaveBeenCalled()
      expect(annotationStoreMock.exportAnnotationSummaryCsv).not.toHaveBeenCalled()
      expect(annotationStoreMock.importAnnotationsFromFile).not.toHaveBeenCalled()
      expect(toastStoreMock.toastSuccess).not.toHaveBeenCalled()
    }
  )

  it('prevents duplicate file actions while a dialog or write is pending', async () => {
    const chosen = deferred<string>()
    const saved = deferred<string>()
    const path = '/tmp/annotation-backup.json'
    saveDialogMock.mockReturnValueOnce(chosen.promise)
    annotationStoreMock.exportAnnotationsToFile.mockReturnValueOnce(saved.promise)
    mounted = mountSidebar()
    const exportButton = findButton('annotations.exportAnnotations')
    const importButton = findButton('annotations.importReviewPackage')

    exportButton.click()
    exportButton.click()
    importButton.click()
    expect(saveDialogMock).toHaveBeenCalledOnce()
    expect(openDialogMock).not.toHaveBeenCalled()

    chosen.resolve(path)
    await vi.waitFor(() =>
      expect(annotationStoreMock.exportAnnotationsToFile).toHaveBeenCalledOnce()
    )
    expect(exportButton.disabled).toBe(true)
    expect(importButton.disabled).toBe(true)
    exportButton.click()
    importButton.click()
    expect(saveDialogMock).toHaveBeenCalledOnce()
    expect(openDialogMock).not.toHaveBeenCalled()

    saved.resolve(path)
    await vi.waitFor(() => expect(exportButton.disabled).toBe(false))
    expect(importButton.disabled).toBe(false)
  })

  it('loads accessibility inspection data when the accessibility tab is active', async () => {
    mounted = mountSidebar(vi.fn(), 'accessibility')

    await new Promise(resolve => setTimeout(resolve, 0))

    expect(inspectPdfAccessibilityMock).toHaveBeenCalledWith('doc-1')
    expect(inspectPdfTagTreeMock).toHaveBeenCalledWith('doc-1')
    expect(inspectPageBoxesMock).toHaveBeenCalledWith({ docId: 'doc-1', pageIndex: 0 })
    expect(document.body.textContent).toContain('PDF is not tagged.')
  })
})
