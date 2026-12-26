import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  closeDocument,
  getRecentFiles,
  openFile,
  reorderPages,
  saveFile,
} from '$lib/api/pdf/index.js'
import { createDocumentStore, ZOOM_PRESETS } from './index.js'

vi.mock('$lib/api/pdf/index.js', () => ({
  openFile: vi.fn(),
  closeDocument: vi.fn(),
  getRecentFiles: vi.fn(),
  reorderPages: vi.fn(),
  saveFile: vi.fn(),
}))

const mockedOpenFile = vi.mocked(openFile)
const mockedCloseDocument = vi.mocked(closeDocument)
const mockedGetRecentFiles = vi.mocked(getRecentFiles)

function loadDocumentModule() {
  vi.resetModules()
  vi.stubGlobal('$state', <T>(value: T) => value)
  vi.stubGlobal('$derived', <T>(value: T) => value)
  return import('./index.js')
}

function createDocumentInfo(docId: string, pageCount = 3) {
  return {
    docId,
    pageCount,
    title: `Doc ${docId}`,
    author: 'Author',
    fileName: `${docId}.pdf`,
    fileSize: 100,
    hasForms: false,
    hasDigitalSignatures: false,
    isEncrypted: false,
    pdfVersion: '1.7',
  }
}

afterEach(() => {
  vi.clearAllMocks()
  vi.unstubAllGlobals()
})

describe('documentStore', () => {
  it('updates the reordered tab in place and keeps the selected physical page and other tabs', async () => {
    mockedOpenFile
      .mockResolvedValueOnce(createDocumentInfo('source'))
      .mockResolvedValueOnce(createDocumentInfo('other'))
    mockedGetRecentFiles.mockResolvedValue([])
    let complete!: (info: ReturnType<typeof createDocumentInfo>) => void
    vi.mocked(reorderPages).mockReturnValueOnce(new Promise(resolve => (complete = resolve)))
    const { documentStore } = await loadDocumentModule()
    await documentStore.openDocumentByPath('/source.pdf')
    documentStore.setPage(2)
    documentStore.zoomIn()
    const zoomLevel = documentStore.documents.get('source')?.zoomLevel
    const reordering = documentStore.reorderDocument('source', [1, 2, 0], '/source.pdf')
    await documentStore.openDocumentByPath('/other.pdf')
    complete({ ...createDocumentInfo('reordered'), fileName: 'source.pdf', fileSize: 200 })
    await reordering

    expect([...documentStore.documents.keys()]).toEqual(['reordered', 'other'])
    expect(documentStore.activeDocId).toBe('other')
    expect(documentStore.documents.get('reordered')).toMatchObject({
      currentPage: 1,
      filePath: '/source.pdf',
      fileSize: 200,
      zoomLevel,
    })
    expect(mockedCloseDocument).not.toHaveBeenCalled()
    expect(mockedOpenFile).toHaveBeenCalledTimes(2)
  })

  it('creates isolated document store instances through the domain entry point', () => {
    vi.stubGlobal('$state', <T>(value: T) => value)
    vi.stubGlobal('$derived', <T>(value: T) => value)

    const store = createDocumentStore()

    expect(store.documents).toBeInstanceOf(Map)
    expect(store.activeDocId).toBeNull()
    expect(store.hasDocument).toBe(false)
    expect(ZOOM_PRESETS.length).toBeGreaterThan(0)
  })

  it('keeps the signed marker attached to each document across tab switches', async () => {
    mockedOpenFile
      .mockResolvedValueOnce({ ...createDocumentInfo('signed'), hasDigitalSignatures: true })
      .mockResolvedValueOnce(createDocumentInfo('plain'))
    mockedGetRecentFiles.mockResolvedValue([])
    const { documentStore } = await loadDocumentModule()
    await documentStore.openDocumentByPath('signed.pdf')
    await documentStore.openDocumentByPath('plain.pdf')
    expect(documentStore.documents.get('signed')?.hasDigitalSignatures).toBe(true)
    expect(documentStore.documents.get('plain')?.hasDigitalSignatures).toBe(false)
    documentStore.setActiveDocument('signed')
    expect(documentStore.activeDocId).toBe('signed')
    expect(documentStore.documents.get(documentStore.activeDocId!)?.hasDigitalSignatures).toBe(true)
    documentStore.setActiveDocument('plain')
    expect(documentStore.documents.get(documentStore.activeDocId!)?.hasDigitalSignatures).toBe(
      false
    )
  })

  it('opens documents, navigates, zooms, and closes active document', async () => {
    mockedOpenFile.mockResolvedValueOnce(createDocumentInfo('doc-1', 3))
    mockedGetRecentFiles.mockResolvedValue([
      { path: '/tmp/doc-1.pdf', title: 'Doc', lastOpened: 'now', pageCount: 3 },
    ])
    mockedCloseDocument.mockResolvedValue(undefined)

    const { documentStore } = await loadDocumentModule()

    await documentStore.openDocumentByPath('/tmp/doc-1.pdf')
    expect(documentStore.activeDocId).toBe('doc-1')
    expect(documentStore.documents.get('doc-1')?.currentPage).toBe(1)

    documentStore.nextPage()
    expect(documentStore.documents.get('doc-1')?.currentPage).toBe(2)

    documentStore.zoomIn()
    expect(documentStore.documents.get('doc-1')?.zoomLevel).toBeGreaterThan(1.0)

    await documentStore.closeDocument()
    expect(documentStore.activeDocId).toBeNull()
  })

  it('reuses existing opened document by file path without backend reopen', async () => {
    mockedOpenFile.mockResolvedValueOnce(createDocumentInfo('doc-1'))
    mockedGetRecentFiles.mockResolvedValue([])

    const { documentStore } = await loadDocumentModule()

    await documentStore.openDocumentByPath('/tmp/shared.pdf')
    expect(mockedOpenFile).toHaveBeenCalledTimes(1)

    const reopened = await documentStore.openDocumentByPath('/tmp/shared.pdf')

    expect(reopened.docId).toBe('doc-1')
    expect(documentStore.activeDocId).toBe('doc-1')
    expect(mockedOpenFile).toHaveBeenCalledTimes(1)
  })

  it('preserves tab state when an alias resolves to its already-open native session', async () => {
    mockedOpenFile
      .mockResolvedValueOnce(createDocumentInfo('same-session'))
      .mockResolvedValueOnce(createDocumentInfo('same-session'))
    mockedGetRecentFiles.mockResolvedValue([])
    const { documentStore } = await loadDocumentModule()

    await documentStore.openDocumentByPath('/tmp/original.pdf')
    documentStore.setPage(2)
    documentStore.zoomIn()
    documentStore.markDirty()
    const original = documentStore.documents.get('same-session')

    const reopened = await documentStore.openDocumentByPath('/tmp/alias.pdf')

    expect(mockedOpenFile).toHaveBeenLastCalledWith('/tmp/alias.pdf', undefined)
    expect(reopened).toEqual(original)
    expect([...documentStore.documents]).toEqual([['same-session', original]])
    expect(documentStore.activeDocId).toBe('same-session')
  })

  it('deduplicates concurrent same-path opens and opens the backend only once', async () => {
    let resolveOpen!: (value: ReturnType<typeof createDocumentInfo>) => void
    const openPromise = new Promise<ReturnType<typeof createDocumentInfo>>(resolve => {
      resolveOpen = resolve
    })
    mockedOpenFile.mockReturnValueOnce(openPromise)
    mockedGetRecentFiles.mockResolvedValue([])

    const { documentStore } = await loadDocumentModule()

    const first = documentStore.openDocumentByPath('/tmp/shared.pdf')
    const second = documentStore.openDocumentByPath('/tmp/shared.pdf')

    expect(mockedOpenFile).toHaveBeenCalledTimes(1)

    resolveOpen(createDocumentInfo('doc-1'))

    const [firstDoc, secondDoc] = await Promise.all([first, second])

    expect(firstDoc.docId).toBe('doc-1')
    expect(secondDoc.docId).toBe('doc-1')
    expect(documentStore.activeDocId).toBe('doc-1')
    expect(mockedOpenFile).toHaveBeenCalledTimes(1)
  })

  it('selects the most recently opened remaining document when closing active doc', async () => {
    mockedOpenFile
      .mockResolvedValueOnce(createDocumentInfo('first'))
      .mockResolvedValueOnce(createDocumentInfo('second'))
    mockedGetRecentFiles.mockResolvedValue([])
    mockedCloseDocument.mockResolvedValue(undefined)

    const { documentStore } = await loadDocumentModule()

    await documentStore.openDocumentByPath('/tmp/1.pdf')
    await documentStore.openDocumentByPath('/tmp/2.pdf')
    expect(documentStore.activeDocId).toBe('second')

    await documentStore.closeDocument('second')

    expect(mockedCloseDocument).toHaveBeenCalledWith('second')
    expect(documentStore.documents.has('second')).toBe(false)
    expect(documentStore.activeDocId).toBe('first')
  })

  it('updates dirty flag on active document', async () => {
    mockedOpenFile.mockResolvedValueOnce(createDocumentInfo('doc-1'))
    mockedGetRecentFiles.mockResolvedValue([])

    const { documentStore } = await loadDocumentModule()

    await documentStore.openDocumentByPath('/tmp/doc-1.pdf')

    documentStore.markDirty()
    expect(documentStore.documents.get('doc-1')?.isDirty).toBe(true)

    documentStore.markClean()
    expect(documentStore.documents.get('doc-1')?.isDirty).toBe(false)
  })

  it('forwards signed-copy acknowledgement without changing the open source tab', async () => {
    mockedOpenFile.mockResolvedValueOnce({
      ...createDocumentInfo('source'),
      hasDigitalSignatures: true,
    })
    mockedGetRecentFiles.mockResolvedValue([])
    vi.mocked(saveFile).mockResolvedValueOnce('source')
    vi.mocked(reorderPages).mockResolvedValueOnce(null)
    const { documentStore } = await loadDocumentModule()
    await documentStore.openDocumentByPath('source.pdf')
    await documentStore.saveDocument('source', 'copy.pdf', true)
    await documentStore.reorderDocument('source', [1, 0, 2], 'reordered.pdf', true)
    expect(saveFile).toHaveBeenCalledWith('source', 'copy.pdf', true)
    expect(reorderPages).toHaveBeenCalledWith('source', [1, 0, 2], 'reordered.pdf', true)
    expect(documentStore.documents.get('source')?.hasDigitalSignatures).toBe(true)
    expect(documentStore.documents.get('source')?.filePath).toBe('source.pdf')
  })

  it('updates only the saved tab when an in-place save changes its ID', async () => {
    mockedOpenFile
      .mockResolvedValueOnce(createDocumentInfo('source'))
      .mockResolvedValueOnce(createDocumentInfo('other'))
    mockedGetRecentFiles.mockResolvedValue([])
    let complete!: (id: string) => void
    vi.mocked(saveFile).mockReturnValueOnce(new Promise(resolve => (complete = resolve)))
    const { documentStore } = await loadDocumentModule()
    await documentStore.openDocumentByPath('/source.pdf')
    documentStore.setPage(2)
    documentStore.markDirty()
    const saving = documentStore.saveDocument('source', '/source.pdf')
    await documentStore.openDocumentByPath('/other.pdf')
    documentStore.markDirty()
    complete('saved-source')
    await saving
    expect([...documentStore.documents.keys()]).toEqual(['saved-source', 'other'])
    expect(documentStore.documents.get('saved-source')).toMatchObject({
      currentPage: 2,
      isDirty: false,
    })
    expect(documentStore.documents.get('other')?.isDirty).toBe(true)
    expect(documentStore.activeDocId).toBe('other')
  })

  it('closes the saved ID when a close request arrives during replacement', async () => {
    mockedOpenFile.mockResolvedValueOnce(createDocumentInfo('source'))
    mockedGetRecentFiles.mockResolvedValue([])
    mockedCloseDocument.mockResolvedValueOnce(undefined)
    vi.mocked(saveFile).mockResolvedValueOnce('replacement')
    const { documentStore } = await loadDocumentModule()
    await documentStore.openDocumentByPath('/source.pdf')
    await Promise.all([
      documentStore.saveDocument('source', '/source.pdf'),
      documentStore.closeDocument(),
    ])
    expect(mockedCloseDocument).toHaveBeenCalledWith('replacement')
    expect(documentStore.activeDocId).toBeNull()
  })

  it('clamps page and zoom navigation bounds', async () => {
    mockedOpenFile.mockResolvedValueOnce(createDocumentInfo('doc-1', 5))
    mockedGetRecentFiles.mockResolvedValue([])

    const { documentStore } = await loadDocumentModule()

    await documentStore.openDocumentByPath('/tmp/doc-1.pdf')

    documentStore.setPage(0)
    expect(documentStore.documents.get('doc-1')?.currentPage).toBe(1)

    documentStore.setPage(8)
    expect(documentStore.documents.get('doc-1')?.currentPage).toBe(5)

    documentStore.setZoom(100)
    expect(documentStore.documents.get('doc-1')?.zoomLevel).toBe(10.0)
    expect(documentStore.documents.get('doc-1')?.zoomMode).toBe('custom')

    documentStore.setZoomWithMode(0.01, 'fit-page')
    expect(documentStore.documents.get('doc-1')?.zoomLevel).toBe(0.1)
    expect(documentStore.documents.get('doc-1')?.zoomMode).toBe('fit-page')
  })

  it('loads recent files and updates store state', async () => {
    mockedGetRecentFiles.mockResolvedValueOnce([
      { path: '/tmp/a.pdf', title: 'A', lastOpened: '2026-03-06T00:00:00.000Z', pageCount: 2 },
    ])

    const { documentStore } = await loadDocumentModule()
    documentStore.lastError = 'stale'

    const loaded = await documentStore.loadRecentFiles()

    expect(documentStore.lastError).toBeNull()
    expect(loaded).toEqual([
      { path: '/tmp/a.pdf', title: 'A', lastOpened: '2026-03-06T00:00:00.000Z', pageCount: 2 },
    ])
    expect(documentStore.recentFiles).toEqual(loaded)
  })

  it('throws typed store operation error for explicit recent-file load failures', async () => {
    mockedGetRecentFiles.mockRejectedValueOnce(new Error('no permission'))

    const { documentStore } = await loadDocumentModule()

    await expect(documentStore.loadRecentFiles()).rejects.toMatchObject({
      name: 'StoreOperationException',
      message: 'no permission',
    })
    expect(documentStore.lastError).toBe('no permission')
  })

  it('exposes a non-throwing recent-files result contract for both load and refresh intents', async () => {
    mockedGetRecentFiles.mockRejectedValue(new Error('offline'))

    const { documentStore } = await loadDocumentModule()

    const loadResult = await documentStore.loadRecentFilesResult('loadRecentFiles')
    const refreshResult = await documentStore.loadRecentFilesResult('openDocumentByPath')

    expect(loadResult.ok).toBe(false)
    expect(refreshResult.ok).toBe(false)
    expect(documentStore.lastError).toBe('offline')
  })

  it('keeps document open flow successful when recents refresh fails best-effort', async () => {
    mockedOpenFile.mockResolvedValueOnce(createDocumentInfo('doc-1', 3))
    mockedGetRecentFiles.mockRejectedValueOnce(new Error('recent offline'))

    const { documentStore } = await loadDocumentModule()

    await expect(documentStore.openDocumentByPath('/tmp/doc-1.pdf')).resolves.toMatchObject({
      docId: 'doc-1',
    })
    expect(documentStore.activeDocId).toBe('doc-1')
    expect(documentStore.lastError).toBe('recent offline')
  })
})
