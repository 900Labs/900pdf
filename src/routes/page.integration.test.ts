// @vitest-environment happy-dom

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { flushSync, mount, tick, unmount } from 'svelte'

const { openDialogMock, saveDialogMock } = vi.hoisted(() => ({
  openDialogMock: vi.fn(),
  saveDialogMock: vi.fn(),
}))

const desktop = vi.hoisted(() => ({
  enabled: false,
  listeners: {} as Record<string, (event: { payload: any }) => void>,
  drop: null as null | ((event: { payload: any }) => void),
  emit: vi.fn(),
}))

vi.mock('@tauri-apps/api/core', async importOriginal => ({
  ...(await importOriginal<typeof import('@tauri-apps/api/core')>()),
  isTauri: () => desktop.enabled,
}))
vi.mock('@tauri-apps/api/event', () => ({
  listen: async (name: string, handler: (event: { payload: any }) => void) => {
    desktop.listeners[name] = handler
    return () => {
      delete desktop.listeners[name]
    }
  },
  emit: desktop.emit,
}))
vi.mock('@tauri-apps/api/webview', () => ({
  getCurrentWebview: () => ({
    onDragDropEvent: async (handler: typeof desktop.drop) => {
      desktop.drop = handler
      return () => {
        desktop.drop = null
      }
    },
  }),
}))

const documentStore = {
  hasDocument: false,
  activeDocument: null as null | {
    docId: string
    isDirty?: boolean
    filePath?: string
    fileName?: string
    hasDigitalSignatures?: boolean
  },
  activeDocId: null as string | null,
  openDocumentList: [] as Array<{
    docId: string
    isDirty?: boolean
    filePath?: string
    fileName?: string
    title?: string
  }>,
  title: '',
  documents: new Map<
    string,
    { docId: string; fileName: string; title: string; hasDigitalSignatures: boolean }
  >(),
  pageCount: 0,
  currentPage: 1,
  isOpening: false,
  recentFiles: [] as unknown[],
  openDocumentByPath: vi.fn<(_: string) => Promise<unknown>>(),
  loadRecentFiles: vi.fn<() => Promise<unknown[]>>(),
  closeDocument: vi.fn<(docId?: string) => Promise<void>>(),
  setActiveDocument: vi.fn<(_: string) => void>(),
  saveDocument: vi.fn(),
  isSavingDocument: vi.fn(() => false),
  subscribeActiveDocument: vi.fn((_listener: (id: string | null) => void) => () => {}),
  zoomIn: vi.fn(),
  zoomOut: vi.fn(),
  setZoom: vi.fn(),
  prevPage: vi.fn(),
  nextPage: vi.fn(),
  firstPage: vi.fn(),
  lastPage: vi.fn(),
}

const annotationStore = {
  loadAnnotations: vi.fn<(_: string) => Promise<void>>(),
  clear: vi.fn(),
  currentDocId: null as string | null,
}

const formStore = {
  isDirtyForDocument: vi.fn((_docId: string) => false),
  isSaving: false,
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
}

const shortcutStore = {
  register: vi.fn(() => () => {}),
  handleKeyDown: vi.fn(() => false),
}

const toastStore = {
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
  openModal: vi.fn(),
  closeModal: vi.fn(),
  setLoading: vi.fn(),
  clearLoading: vi.fn(),
}

const settingsStore = {
  init: vi.fn<() => Promise<void>>(),
  effectiveTheme: 'light' as 'light' | 'dark',
}

vi.mock('@tauri-apps/plugin-dialog', () => ({
  open: openDialogMock,
  save: saveDialogMock,
}))

vi.mock('../lib/stores/app.js', () => ({
  documentStore,
  annotationStore,
  formStore,
  ensureDefaultAnnotationStore: vi.fn(),
  ensureDefaultFormStore: vi.fn(),
}))
vi.mock('$lib/stores/ui/index.js', () => ({
  searchStore,
  shortcutStore,
  toastStore,
  shellStore,
}))
vi.mock('$lib/stores/settings/index.js', () => ({ settingsStore }))
vi.mock('$lib/api/pdf/index.js', () => ({
  saveFile: vi.fn(),
}))
vi.mock('$lib/api/core/errors.js', () => ({
  ApiError: class ApiError extends Error {
    code = 'Unknown'
  },
}))
vi.mock('$lib/api/error-i18n.js', () => ({
  getErrorTranslationKey: () => 'errors.unknown',
}))
vi.mock('$lib/i18n/index.js', () => ({
  t: (key: string) => key,
}))

vi.mock('$lib/components/Toolbar.svelte', async () => {
  const mod = await import('$lib/test/fixtures/ToolbarFixture.svelte')
  return { default: mod.default }
})
vi.mock('$lib/components/Sidebar.svelte', async () => {
  const mod = await import('$lib/test/fixtures/SidebarFixture.svelte')
  return { default: mod.default }
})
vi.mock('$lib/components/Viewer.svelte', async () => {
  const mod = await import('$lib/test/fixtures/ViewerFixture.svelte')
  return { default: mod.default }
})
vi.mock('$lib/components/MergeSplit.svelte', async () => {
  const mod = await import('$lib/test/fixtures/ModalFixture.svelte')
  return { default: mod.default }
})
vi.mock('$lib/components/PageReorder.svelte', async () => {
  const mod = await import('$lib/test/fixtures/ModalFixture.svelte')
  return { default: mod.default }
})

async function settleUi(): Promise<void> {
  for (let i = 0; i < 3; i++) {
    await tick()
    await Promise.resolve()
    flushSync()
  }
}

function createUnauthorizedOpenError(): Error & {
  details: { sourceCode: 'Unauthorized' }
  cause: Error & { code: 'Unauthorized' }
} {
  const cause = Object.assign(new Error('password required'), { code: 'Unauthorized' as const })
  return Object.assign(new Error('password required'), {
    details: { sourceCode: 'Unauthorized' as const },
    cause,
  })
}

describe('app shell integration', () => {
  let target: HTMLDivElement
  let mounted: object | undefined

  beforeEach(() => {
    desktop.enabled = false
    desktop.listeners = {}
    desktop.drop = null
    desktop.emit.mockReset().mockResolvedValue(undefined)
    document.body.innerHTML = ''
    document.title = ''
    target = document.createElement('div')
    document.body.appendChild(target)

    documentStore.hasDocument = false
    documentStore.activeDocument = null
    documentStore.activeDocId = null
    documentStore.openDocumentList = []
    documentStore.title = ''
    documentStore.documents.clear()
    documentStore.isSavingDocument.mockReturnValue(false)
    documentStore.pageCount = 0
    documentStore.currentPage = 1
    documentStore.isOpening = false
    documentStore.openDocumentByPath.mockReset().mockResolvedValue(undefined)
    documentStore.loadRecentFiles.mockReset().mockResolvedValue([])
    documentStore.closeDocument.mockReset().mockResolvedValue(undefined)
    documentStore.setActiveDocument.mockReset()
    documentStore.saveDocument.mockReset()
    documentStore.subscribeActiveDocument.mockReset().mockImplementation(listener => {
      listener(documentStore.activeDocument?.docId ?? null)
      return () => {}
    })

    annotationStore.loadAnnotations.mockReset().mockResolvedValue(undefined)
    annotationStore.clear.mockReset()
    annotationStore.currentDocId = null
    formStore.isDirtyForDocument.mockReset().mockReturnValue(false)

    settingsStore.init.mockReset().mockResolvedValue(undefined)

    shortcutStore.register.mockClear()
    shortcutStore.handleKeyDown.mockReset().mockReturnValue(false)
    toastStore.toastError.mockReset()
    toastStore.toastSuccess.mockReset()
    shellStore.activeModal = null
    shellStore.hasModal = false
    shellStore.isLoading = false
    shellStore.isDragOver = false
    shellStore.openModal.mockReset()
    shellStore.closeModal.mockReset()
    shellStore.setLoading.mockReset()
    shellStore.clearLoading.mockReset()
    searchStore.search.isOpen = false

    openDialogMock.mockReset().mockResolvedValue('/tmp/example.pdf')
    saveDialogMock.mockReset().mockResolvedValue(null)
  })

  afterEach(() => {
    if (mounted) {
      unmount(mounted)
      mounted = undefined
    }
  })

  it('warns for signed Save As, blocks the original path, and acknowledges only a confirmed separate copy', async () => {
    documentStore.hasDocument = true
    documentStore.activeDocument = {
      docId: 'doc-1',
      filePath: 'source.pdf',
      fileName: 'source.pdf',
      hasDigitalSignatures: true,
    }
    documentStore.activeDocId = 'doc-1'
    documentStore.pageCount = 1
    saveDialogMock.mockResolvedValueOnce('source.pdf').mockResolvedValueOnce('copy.pdf')
    documentStore.saveDocument.mockResolvedValue(undefined)
    const Page = (await import('./+page.svelte')).default
    mounted = mount(Page, { target })
    await settleUi()
    expect(target.textContent).toContain('signedCopy.warning')
    const save = target.querySelector<HTMLButtonElement>('[data-testid="save-file"]')!
    save.click()
    await settleUi()
    expect(document.querySelector('dialog[open]')?.textContent).toContain('signedCopy.confirm')
    expect(saveDialogMock).not.toHaveBeenCalled()
    const button = () =>
      [...document.querySelectorAll('dialog button')].find(item =>
        item.textContent?.includes('signedCopy.continue')
      ) as HTMLButtonElement
    button().click()
    await settleUi()
    expect(toastStore.toastError).toHaveBeenCalledWith('signedCopy.separate')
    expect(documentStore.saveDocument).not.toHaveBeenCalled()
    save.click()
    await settleUi()
    button().click()
    await settleUi()
    expect(documentStore.saveDocument).toHaveBeenCalledWith('doc-1', 'copy.pdf', true)
  })

  it('does not save after the active document changes during the picker', async () => {
    documentStore.hasDocument = true
    documentStore.activeDocument = {
      docId: 'doc-1',
      filePath: 'source.pdf',
      fileName: 'source.pdf',
      hasDigitalSignatures: true,
    }
    documentStore.activeDocId = 'doc-1'
    let notify!: (id: string | null) => void
    documentStore.subscribeActiveDocument.mockImplementationOnce(listener => {
      notify = listener
      listener('doc-1')
      return () => {}
    })
    let finish!: (value: string | null) => void
    saveDialogMock.mockReturnValueOnce(new Promise(resolve => (finish = resolve)))
    const Page = (await import('./+page.svelte')).default
    mounted = mount(Page, { target })
    await settleUi()
    target.querySelector<HTMLButtonElement>('[data-testid="save-file"]')!.click()
    await settleUi()
    ;(
      [...document.querySelectorAll('dialog button')].find(item =>
        item.textContent?.includes('signedCopy.continue')
      ) as HTMLButtonElement
    ).click()
    await settleUi()
    notify('doc-2')
    notify('doc-1')
    finish('copy.pdf')
    await settleUi()
    expect(documentStore.saveDocument).not.toHaveBeenCalled()
    expect(toastStore.toastError).toHaveBeenCalledWith('signedCopy.sourceChanged')
  })

  it('does not save if the active document path changes during the picker', async () => {
    documentStore.hasDocument = true
    documentStore.activeDocument = {
      docId: 'doc-1',
      filePath: 'source.pdf',
      fileName: 'source.pdf',
      hasDigitalSignatures: true,
    }
    documentStore.activeDocId = 'doc-1'
    let finish!: (value: string | null) => void
    saveDialogMock.mockReturnValueOnce(new Promise(resolve => (finish = resolve)))
    const Page = (await import('./+page.svelte')).default
    mounted = mount(Page, { target })
    await settleUi()
    target.querySelector<HTMLButtonElement>('[data-testid="save-file"]')!.click()
    await settleUi()
    ;(
      [...document.querySelectorAll('dialog button')].find(item =>
        item.textContent?.includes('signedCopy.continue')
      ) as HTMLButtonElement
    ).click()
    await settleUi()
    documentStore.activeDocument!.filePath = 'changed.pdf'
    finish('copy.pdf')
    await settleUi()
    expect(documentStore.saveDocument).not.toHaveBeenCalled()
    expect(toastStore.toastError).toHaveBeenCalledWith('signedCopy.sourceChanged')
  })

  it('cancels a native window close while the reorder dialog is open', async () => {
    desktop.enabled = true
    documentStore.hasDocument = true
    documentStore.activeDocument = {
      docId: 'doc-1',
      filePath: 'source.pdf',
      fileName: 'source.pdf',
      hasDigitalSignatures: true,
    }
    documentStore.activeDocId = 'doc-1'
    shellStore.activeModal = 'reorder'
    shellStore.hasModal = true
    const Page = (await import('./+page.svelte')).default
    mounted = mount(Page, { target })
    await settleUi()
    expect(desktop.listeners['desktop-close-requested']).toBeDefined()
    desktop.listeners['desktop-close-requested']({ payload: null })
    await settleUi()
    expect(desktop.emit).toHaveBeenCalledWith('desktop-close-cancelled')
    expect(desktop.emit).not.toHaveBeenCalledWith('desktop-close-confirmed')
  })

  it('does not open Save As while the reorder dialog is open', async () => {
    documentStore.hasDocument = true
    documentStore.activeDocument = {
      docId: 'doc-1',
      filePath: 'source.pdf',
      fileName: 'source.pdf',
      hasDigitalSignatures: true,
    }
    documentStore.activeDocId = 'doc-1'
    shellStore.activeModal = 'reorder'
    shellStore.hasModal = true
    const Page = (await import('./+page.svelte')).default
    mounted = mount(Page, { target })
    await settleUi()
    target.querySelector<HTMLButtonElement>('[data-testid="save-file"]')!.click()
    await settleUi()
    expect(saveDialogMock).not.toHaveBeenCalled()
    expect(document.querySelector('dialog[open]')).toBeNull()
  })

  it('warns when closing a protected background form while the active document is unprotected', async () => {
    const active = {
      docId: 'active',
      filePath: 'active.pdf',
      fileName: 'active.pdf',
      title: 'Active',
      hasDigitalSignatures: false,
    }
    const background = {
      docId: 'background',
      filePath: 'background.pdf',
      fileName: 'background.pdf',
      title: 'Background',
      hasDigitalSignatures: true,
    }
    documentStore.hasDocument = true
    documentStore.activeDocument = active
    documentStore.activeDocId = active.docId
    documentStore.openDocumentList = [active, background]
    documentStore.documents.set(background.docId, background)
    formStore.isDirtyForDocument.mockImplementation(id => id === 'background')
    const Page = (await import('./+page.svelte')).default
    mounted = mount(Page, { target })
    await settleUi()
    expect(target.querySelector('.signed-notice')).toBeNull()
    target.querySelectorAll<HTMLButtonElement>('.document-tab__close')[1].click()
    await settleUi()
    const dialog = document.querySelector('[role=dialog]')!
    expect(dialog.textContent).toContain('signedCopy.warning')
    expect(dialog.getAttribute('aria-describedby')).toContain('form-close-signed-warning')
  })

  it('renders the welcome screen when no document is open and initializes settings/recents', async () => {
    const Page = (await import('./+page.svelte')).default

    mounted = mount(Page, { target })
    await settleUi()

    expect(settingsStore.init).toHaveBeenCalledTimes(1)
    expect(documentStore.loadRecentFiles).toHaveBeenCalledTimes(2)
    expect(target.querySelector('.welcome-screen')).not.toBeNull()
    expect(target.querySelector('.welcome-open-btn')).not.toBeNull()
    expect(target.querySelector('[data-testid="viewer-fixture"]')).toBeNull()
  })

  it('reports settings startup failures and continues route initialization', async () => {
    settingsStore.init.mockRejectedValueOnce(new Error('settings init failed'))
    const consoleError = vi.spyOn(console, 'error').mockImplementation(() => undefined)
    const Page = (await import('./+page.svelte')).default

    mounted = mount(Page, { target })
    await settleUi()

    expect(settingsStore.init).toHaveBeenCalledTimes(1)
    expect(toastStore.toastError).toHaveBeenCalledWith('settings init failed')
    expect(documentStore.loadRecentFiles).toHaveBeenCalledTimes(2)
    expect(shortcutStore.register).toHaveBeenCalled()
    expect(target.querySelector('.welcome-screen')).not.toBeNull()

    consoleError.mockRestore()
  })

  it('renders the viewer for an already-open document without reloading annotations in the route', async () => {
    documentStore.hasDocument = true
    const activeDocument = {
      docId: 'doc-1',
      isDirty: false,
      filePath: '/tmp/doc-1.pdf',
      fileName: 'doc-1.pdf',
    }
    documentStore.activeDocument = activeDocument
    documentStore.activeDocId = 'doc-1'
    documentStore.openDocumentList = [activeDocument]
    documentStore.title = 'Existing Document'

    const Page = (await import('./+page.svelte')).default

    mounted = mount(Page, { target })
    await settleUi()

    expect(target.querySelector('[data-testid="viewer-fixture"]')).not.toBeNull()
    expect(target.querySelector('.welcome-screen')).toBeNull()
    expect(annotationStore.loadAnnotations).not.toHaveBeenCalled()
  })

  it('delegates the open action to documentStore without route-owned annotation loading', async () => {
    const Page = (await import('./+page.svelte')).default

    mounted = mount(Page, { target })
    await settleUi()

    const openButton = target.querySelector('.welcome-open-btn')
    expect(openButton).not.toBeNull()

    openButton?.dispatchEvent(new MouseEvent('click', { bubbles: true }))
    await settleUi()

    expect(openDialogMock).toHaveBeenCalledTimes(1)
    expect(documentStore.openDocumentByPath).toHaveBeenCalledWith('/tmp/example.pdf')
    expect(annotationStore.loadAnnotations).not.toHaveBeenCalled()
  })

  it('gives Escape to the open modal ahead of shortcut dispatch and search', async () => {
    shellStore.activeModal = 'split'
    shellStore.hasModal = true
    searchStore.search.isOpen = true
    searchStore.closeSearch.mockClear()
    shortcutStore.handleKeyDown.mockReturnValue(true)
    const Page = (await import('./+page.svelte')).default
    mounted = mount(Page, { target })
    await settleUi()

    const consumed = new KeyboardEvent('keydown', {
      key: 'Escape',
      bubbles: true,
      cancelable: true,
    })
    consumed.preventDefault()
    target.dispatchEvent(consumed)
    expect(shellStore.closeModal).not.toHaveBeenCalled()

    const escape = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })
    target.dispatchEvent(escape)
    expect(escape.defaultPrevented).toBe(true)
    expect(shellStore.closeModal).toHaveBeenCalledOnce()
    expect(searchStore.closeSearch).not.toHaveBeenCalled()
    expect(shortcutStore.handleKeyDown).not.toHaveBeenCalled()

    target.dispatchEvent(new KeyboardEvent('keydown', { key: 'o', ctrlKey: true, bubbles: true }))
    expect(shortcutStore.handleKeyDown).toHaveBeenCalledOnce()
  })

  it('closes search with Escape when no modal is open', async () => {
    searchStore.search.isOpen = true
    searchStore.closeSearch.mockClear()
    shortcutStore.handleKeyDown.mockReturnValue(true)
    const Page = (await import('./+page.svelte')).default
    mounted = mount(Page, { target })
    await settleUi()

    target.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })
    )
    expect(searchStore.closeSearch).toHaveBeenCalledOnce()
    expect(shortcutStore.handleKeyDown).not.toHaveBeenCalled()
  })

  it('prompts for a password when an encrypted PDF open requires one', async () => {
    documentStore.openDocumentByPath
      .mockRejectedValueOnce(createUnauthorizedOpenError())
      .mockResolvedValueOnce(undefined)
    const Page = (await import('./+page.svelte')).default

    mounted = mount(Page, { target })
    await settleUi()

    target.querySelector<HTMLButtonElement>('.welcome-open-btn')?.click()
    await settleUi()

    expect(documentStore.openDocumentByPath).toHaveBeenNthCalledWith(1, '/tmp/example.pdf')
    expect(shellStore.openModal).toHaveBeenCalledWith('password')
    expect(toastStore.toastError).not.toHaveBeenCalled()
    expect(target.querySelector('[role="dialog"]')?.textContent).toContain(
      'errors.passwordRequired'
    )

    const input = target.querySelector<HTMLInputElement>('#password-prompt-input')
    expect(input).not.toBeNull()
    input!.value = 'secret'
    input!.dispatchEvent(new Event('input', { bubbles: true }))
    await settleUi()

    target.querySelector<HTMLButtonElement>('.password-modal button[type="submit"]')?.click()
    await settleUi()

    expect(documentStore.openDocumentByPath).toHaveBeenNthCalledWith(
      2,
      '/tmp/example.pdf',
      'secret'
    )
    expect(shellStore.closeModal).toHaveBeenCalled()
    expect(target.querySelector('#password-prompt-input')).toBeNull()
  })

  it('keeps the password prompt open after an incorrect password', async () => {
    documentStore.openDocumentByPath.mockRejectedValue(createUnauthorizedOpenError())
    const Page = (await import('./+page.svelte')).default

    mounted = mount(Page, { target })
    await settleUi()

    target.querySelector<HTMLButtonElement>('.welcome-open-btn')?.click()
    await settleUi()

    const input = target.querySelector<HTMLInputElement>('#password-prompt-input')
    expect(input).not.toBeNull()
    input!.value = 'bad-password'
    input!.dispatchEvent(new Event('input', { bubbles: true }))
    await settleUi()

    target.querySelector<HTMLButtonElement>('.password-modal button[type="submit"]')?.click()
    await settleUi()

    expect(documentStore.openDocumentByPath).toHaveBeenNthCalledWith(
      2,
      '/tmp/example.pdf',
      'bad-password'
    )
    expect(target.querySelector('#password-prompt-input')).not.toBeNull()
    expect(target.querySelector('[role="alert"]')?.textContent).toContain('errors.wrongPassword')
    expect(toastStore.toastError).not.toHaveBeenCalled()
  })
  it('resumes native opens after Escape cancels the password prompt and routes drops away from merge', async () => {
    desktop.enabled = true
    documentStore.openDocumentByPath
      .mockRejectedValueOnce(createUnauthorizedOpenError())
      .mockResolvedValue(undefined)
    const Page = (await import('./+page.svelte')).default
    mounted = mount(Page, { target })
    await settleUi()
    expect(desktop.emit).toHaveBeenCalledWith('desktop-open-drain')
    desktop.listeners['desktop-open-paths']({ payload: ['/tmp/a.pdf', '/tmp/b.PDF', '/tmp/a.pdf'] })
    await settleUi()
    expect(documentStore.openDocumentByPath).toHaveBeenCalledTimes(1)
    const passwordInput = target.querySelector('#password-prompt-input')
    expect(passwordInput).not.toBeNull()
    desktop.listeners['desktop-open-paths']({ payload: ['/tmp/a.pdf'] })
    passwordInput?.dispatchEvent(
      new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })
    )
    await settleUi()
    expect(documentStore.openDocumentByPath.mock.calls.map(call => call[0])).toEqual([
      '/tmp/a.pdf',
      '/tmp/b.PDF',
    ])
    shellStore.activeModal = 'merge'
    desktop.drop?.({ payload: { type: 'drop', paths: ['/tmp/merge.pdf'] } })
    await settleUi()
    expect(documentStore.openDocumentByPath).toHaveBeenCalledTimes(2)
    shellStore.activeModal = null
    desktop.drop?.({ payload: { type: 'drop', paths: ['/tmp/c.pdf'] } })
    await settleUi()
    expect(documentStore.openDocumentByPath).toHaveBeenLastCalledWith('/tmp/c.pdf')
    desktop.listeners['desktop-open-available']({ payload: null })
    expect(desktop.emit).toHaveBeenCalledWith('desktop-open-drain')
  })
})
