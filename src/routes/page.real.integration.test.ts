// @vitest-environment happy-dom

import { afterEach, beforeAll, beforeEach, describe, expect, it, vi } from 'vitest'
import { flushSync, mount, tick, unmount } from 'svelte'

const { openDialogMock, saveDialogMock } = vi.hoisted(() => ({
  openDialogMock: vi.fn(),
  saveDialogMock: vi.fn(),
}))

const documentStore = {
  hasDocument: false,
  activeDocument: null as null | {
    docId: string
    isDirty?: boolean
    filePath?: string
    fileName?: string
    pageCount?: number
  },
  activeDocId: null as string | null,
  openDocumentList: [] as Array<{
    docId: string
    isDirty?: boolean
    filePath?: string
    fileName?: string
    title?: string
    pageCount?: number
  }>,
  title: '',
  pageCount: 0,
  currentPage: 1,
  zoomLevel: 1,
  zoomMode: 'fit-width' as const,
  isOpening: false,
  recentFiles: [] as unknown[],
  openDocumentByPath: vi.fn<(_: string) => Promise<unknown>>(),
  loadRecentFiles: vi.fn<() => Promise<unknown[]>>(),
  closeDocument: vi.fn<(docId?: string) => Promise<void>>(),
  setActiveDocument: vi.fn<(_: string) => void>(),
  saveDocument: vi.fn(),
  setPage: vi.fn(),
  setZoom: vi.fn(),
  setZoomWithMode: vi.fn(),
  zoomIn: vi.fn(),
  zoomOut: vi.fn(),
  prevPage: vi.fn(),
  nextPage: vi.fn(),
  firstPage: vi.fn(),
  lastPage: vi.fn(),
}

const annotationStore = {
  items: [] as unknown[],
  loadAnnotations: vi.fn<(_: string) => Promise<void>>(),
  clear: vi.fn(),
  currentDocId: null as string | null,
  selectAnnotation: vi.fn(),
}

const formStore = {
  fields: [] as unknown[],
  fieldsByPage: new Map<number, unknown[]>(),
  fillableFields: [] as unknown[],
  validationErrors: [] as unknown[],
  currentDocId: null as string | null,
  draftValues: {} as Record<string, string>,
  dirty: false,
  isLoading: false,
  isSaving: false,
  lastError: null as string | null,
  clear: vi.fn(),
  loadForms: vi.fn<(_: string) => Promise<void>>(),
  saveFilledCopyWithDialog: vi.fn(),
  isDirtyForDocument: () => false,
  resetDrafts: vi.fn(),
  valueFor: vi.fn(() => ''),
  setValue: vi.fn(),
  errorFor: vi.fn(() => null),
}

const annotationToolStore = {
  activeTool: 'select',
  activeColor: '#FFFF00',
  isDrawingTool: false,
  setTool: vi.fn(),
  setColor: vi.fn(),
}

const searchStore = {
  search: {
    isOpen: false,
    query: '',
    totalMatches: 0,
    currentMatch: 0,
    caseSensitive: false,
    isSearching: false,
    errorMessage: null,
  },
  openSearch: vi.fn(),
  closeSearch: vi.fn(),
  setSearchResults: vi.fn(),
  setSearchError: vi.fn(),
}

const shortcutStore = {
  register: vi.fn(() => () => {}),
  handleKeyDown: vi.fn(() => false),
}

const toastStore = {
  toast: vi.fn(),
  toastError: vi.fn(),
  toastSuccess: vi.fn(),
  dismissToast: vi.fn(),
  toasts: [] as unknown[],
}

const shellStore = {
  activeModal: null as null | 'merge' | 'split' | 'reorder' | 'password',
  hasModal: false,
  sidebarOpen: true,
  sidebarTab: 'thumbnails',
  isLoading: false,
  isDragOver: false,
  toggleSidebar: vi.fn(),
  openModal: vi.fn(),
  closeModal: vi.fn(),
  setSidebarTab: vi.fn(),
  setLoading: vi.fn(),
  clearLoading: vi.fn(),
}

const settingsStore = {
  init: vi.fn<() => Promise<void>>(),
  effectiveTheme: 'light' as 'light' | 'dark',
  sidebarWidth: 260,
  highQualityRender: false,
  showPageNumbers: true,
  setSidebarWidth: vi.fn(),
  setTheme: vi.fn(),
}

vi.mock('@tauri-apps/plugin-dialog', () => ({
  open: openDialogMock,
  save: saveDialogMock,
}))

vi.mock('../lib/stores/app.js', () => ({
  documentStore,
  annotationStore,
  formStore,
  ensureDefaultAnnotationStore: () => annotationStore,
  ensureDefaultFormStore: () => formStore,
}))
vi.mock('$lib/stores/ui/index.js', () => ({
  searchStore,
  shortcutStore,
  toastStore,
  shellStore,
}))
vi.mock('$lib/stores/settings/index.js', () => ({ settingsStore }))
vi.mock('$lib/stores/annotations/annotationToolStore.js', () => ({
  ANNOTATION_COLORS: [{ name: 'Yellow', hex: '#FFFF00' }],
  annotationToolStore,
}))
vi.mock('$lib/api/pdf/index.js', () => ({
  saveFile: vi.fn(),
  renderPage: vi.fn(),
  renderThumbnail: vi.fn(),
  getPageDimensions: vi.fn(),
  searchDocument: vi.fn(),
  getOutline: vi.fn().mockResolvedValue([]),
}))
vi.mock('$lib/api/bookmarks/index.js', () => ({
  addBookmark: vi.fn(),
  getBookmarks: vi.fn().mockResolvedValue([]),
  deleteBookmark: vi.fn(),
}))
vi.mock('$lib/api/core/errors.js', () => ({
  ApiError: class ApiError extends Error {
    code = 'Unknown'
  },
  toApiError: (error: unknown) =>
    error instanceof Error ? error : new Error(typeof error === 'string' ? error : 'unknown'),
}))
vi.mock('$lib/api/error-i18n.js', () => ({
  getErrorTranslationKey: () => 'errors.unknown',
}))
vi.mock('$lib/i18n/index.js', () => ({
  t: (key: string) => key,
}))

async function settleUi(): Promise<void> {
  for (let i = 0; i < 3; i++) {
    await tick()
    await Promise.resolve()
    flushSync()
  }
}

// Compile the actual Svelte component tree after its mocks are registered.
// Keep the test timeout focused on mounting and interaction.
let Page: typeof import('./+page.svelte').default
beforeAll(async () => {
  Page = (await import('./+page.svelte')).default
})

describe('app shell real component integration', () => {
  let target: HTMLDivElement
  let mounted: object | undefined

  beforeEach(() => {
    document.body.innerHTML = ''
    document.title = ''
    target = document.createElement('div')
    document.body.appendChild(target)

    documentStore.hasDocument = false
    documentStore.activeDocument = null
    documentStore.activeDocId = null
    documentStore.openDocumentList = []
    documentStore.title = ''
    documentStore.pageCount = 0
    documentStore.currentPage = 1
    documentStore.zoomLevel = 1
    documentStore.zoomMode = 'fit-width'
    documentStore.isOpening = false
    documentStore.recentFiles = []
    documentStore.openDocumentByPath.mockReset().mockResolvedValue(undefined)
    documentStore.loadRecentFiles.mockReset().mockResolvedValue([])
    documentStore.closeDocument.mockReset().mockResolvedValue(undefined)
    documentStore.setActiveDocument.mockReset()

    annotationStore.items = []
    annotationStore.loadAnnotations.mockReset().mockResolvedValue(undefined)
    annotationStore.clear.mockReset()
    annotationStore.selectAnnotation.mockReset()
    annotationStore.currentDocId = null
    formStore.fields = []
    formStore.fieldsByPage = new Map()
    formStore.fillableFields = []
    formStore.validationErrors = []
    formStore.currentDocId = null
    formStore.draftValues = {}
    formStore.dirty = false
    formStore.isLoading = false
    formStore.isSaving = false
    formStore.lastError = null
    formStore.clear.mockReset()
    formStore.loadForms.mockReset().mockResolvedValue(undefined)
    formStore.saveFilledCopyWithDialog.mockReset().mockResolvedValue('saved')
    formStore.resetDrafts.mockReset()
    formStore.valueFor.mockReset().mockReturnValue('')
    formStore.setValue.mockReset()
    formStore.errorFor.mockReset().mockReturnValue(null)
    annotationToolStore.activeTool = 'select'
    annotationToolStore.activeColor = '#FFFF00'
    annotationToolStore.isDrawingTool = false
    annotationToolStore.setTool.mockReset()
    annotationToolStore.setColor.mockReset()

    settingsStore.init.mockReset().mockResolvedValue(undefined)
    settingsStore.setSidebarWidth.mockReset()
    settingsStore.setTheme.mockReset()

    searchStore.search.isOpen = false
    searchStore.openSearch.mockReset()
    searchStore.closeSearch.mockReset()
    shortcutStore.register.mockClear()
    shortcutStore.handleKeyDown.mockReset().mockReturnValue(false)
    toastStore.toast.mockReset()
    toastStore.toastError.mockReset()
    toastStore.toastSuccess.mockReset()
    shellStore.activeModal = null
    shellStore.hasModal = false
    shellStore.sidebarOpen = true
    shellStore.sidebarTab = 'thumbnails'
    shellStore.isLoading = false
    shellStore.isDragOver = false
    shellStore.toggleSidebar.mockReset()
    shellStore.openModal.mockReset()
    shellStore.closeModal.mockReset()
    shellStore.setSidebarTab.mockReset()
    shellStore.setLoading.mockReset()
    shellStore.clearLoading.mockReset()

    openDialogMock.mockReset().mockResolvedValue('/tmp/example.pdf')
    saveDialogMock.mockReset().mockResolvedValue(null)
  })

  afterEach(() => {
    if (mounted) {
      unmount(mounted)
      mounted = undefined
    }
  })

  it('mounts the page with real toolbar, sidebar, and welcome components', async () => {
    mounted = mount(Page, { target })
    await settleUi()

    expect(settingsStore.init).toHaveBeenCalledTimes(1)
    expect(documentStore.loadRecentFiles).toHaveBeenCalledTimes(2)
    expect(target.querySelector('.toolbar')).not.toBeNull()
    expect(target.querySelector('.app-sidebar-region')).not.toBeNull()
    expect(target.querySelector('#sidebar-tab-forms')?.textContent?.trim()).toBe('sidebar.formsTab')
    expect(target.querySelector('.welcome-screen')).not.toBeNull()

    target.querySelector<HTMLButtonElement>('.welcome-open-btn')?.click()
    await settleUi()

    expect(openDialogMock).toHaveBeenCalledTimes(1)
    expect(documentStore.openDocumentByPath).toHaveBeenCalledWith('/tmp/example.pdf')
  })
})
