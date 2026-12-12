// @vitest-environment happy-dom

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { mount, tick, unmount } from 'svelte'
import PageReorder from './PageReorder.svelte'
import { open, save } from '@tauri-apps/plugin-dialog'

const { pdfApiMocks } = vi.hoisted(() => ({
  pdfApiMocks: {
    cropPages: vi.fn(),
    deletePages: vi.fn(),
    duplicatePages: vi.fn(),
    extractPages: vi.fn(),
    insertBlankPages: vi.fn(),
    insertPdfPages: vi.fn(),
    renderThumbnail: vi.fn(),
    replacePagesFromPdf: vi.fn(),
    rotatePages: vi.fn(),
  },
}))

const { documentStoreMock } = vi.hoisted(() => ({
  documentStoreMock: {
    reorderDocument: vi.fn(),
    activeDocument: {
      docId: 'doc-1',
      fileName: 'source.pdf',
    },
  },
}))

vi.mock('@tauri-apps/plugin-dialog', () => ({
  open: vi.fn(),
  save: vi.fn(),
}))

vi.mock('$lib/api/pdf/index.js', () => pdfApiMocks)

vi.mock('$lib/stores/app.js', () => ({
  documentStore: documentStoreMock,
}))

vi.mock('$lib/stores/ui/index.js', () => ({
  toastStore: {
    toastError: vi.fn(),
    toastSuccess: vi.fn(),
  },
}))

vi.mock('$lib/i18n/index.js', () => ({
  t: (key: string, params?: Record<string, unknown>) =>
    params ? `${key}:${JSON.stringify(params)}` : key,
}))

const mockedOpen = vi.mocked(open)
const mockedSave = vi.mocked(save)

function flushPromises(): Promise<void> {
  return new Promise(resolve => setTimeout(resolve, 0))
}

function findButton(label: string): HTMLButtonElement {
  const button = Array.from(document.querySelectorAll('button')).find(item =>
    item.textContent?.includes(label)
  )
  expect(button).toBeDefined()
  return button as HTMLButtonElement
}

function reorderCells(): HTMLElement[] {
  return Array.from(document.querySelectorAll<HTMLElement>('.reorder-page-cell'))
}

function dispatchDragEvent(target: Element, type: string, sourcePosition: number): void {
  const event = new Event(type, { bubbles: true, cancelable: true })
  Object.defineProperty(event, 'dataTransfer', {
    configurable: true,
    value: {
      dropEffect: 'move',
      effectAllowed: 'move',
      setData: vi.fn(),
      getData: vi.fn(() => String(sourcePosition)),
    },
  })
  target.dispatchEvent(event)
}

beforeEach(() => {
  vi.clearAllMocks()
  mockedOpen.mockResolvedValue(null)
  mockedSave.mockResolvedValue('/tmp/out.pdf')
  pdfApiMocks.renderThumbnail.mockResolvedValue('thumbnail')
  pdfApiMocks.cropPages.mockResolvedValue(undefined)
  pdfApiMocks.deletePages.mockResolvedValue(undefined)
  pdfApiMocks.duplicatePages.mockResolvedValue(undefined)
  pdfApiMocks.extractPages.mockResolvedValue(undefined)
  pdfApiMocks.insertBlankPages.mockResolvedValue(undefined)
  pdfApiMocks.insertPdfPages.mockResolvedValue(undefined)
  documentStoreMock.reorderDocument.mockResolvedValue(undefined)
  pdfApiMocks.replacePagesFromPdf.mockResolvedValue(undefined)
  pdfApiMocks.rotatePages.mockResolvedValue(undefined)
})

afterEach(() => {
  document.body.innerHTML = ''
})

describe('PageReorder', () => {
  it('applies the selected page order through the document store', async () => {
    const onClose = vi.fn()
    const component = mount(PageReorder, {
      target: document.body,
      props: { docId: 'doc-1', pageCount: 3, onClose },
    })
    await flushPromises()
    await tick()

    const cells = reorderCells()
    dispatchDragEvent(cells[2], 'dragstart', 2)
    dispatchDragEvent(cells[0], 'drop', 2)
    await tick()
    findButton('reorder.apply').click()
    await flushPromises()

    expect(documentStoreMock.reorderDocument).toHaveBeenCalledWith(
      'doc-1',
      [2, 0, 1],
      '/tmp/out.pdf'
    )
    expect(onClose).toHaveBeenCalledTimes(1)
    unmount(component)
  })

  it('blocks original-order page mutations after the visible order changes', async () => {
    const component = mount(PageReorder, {
      target: document.body,
      props: {
        docId: 'doc-1',
        pageCount: 3,
        onClose: vi.fn(),
      },
    })
    await flushPromises()
    await tick()

    let cells = reorderCells()
    dispatchDragEvent(cells[2], 'dragstart', 2)
    dispatchDragEvent(cells[0], 'drop', 2)
    await tick()

    cells = reorderCells()
    cells[0].click()
    await tick()

    expect(findButton('reorder.extractSelected').disabled).toBe(false)
    expect(findButton('reorder.duplicateSelected').disabled).toBe(true)
    expect(findButton('reorder.insertBlank').disabled).toBe(true)
    expect(findButton('reorder.deleteSelected').disabled).toBe(true)
    expect(findButton('reorder.rotateCw').disabled).toBe(true)

    unmount(component)
  })

  it('rejects non-contiguous replacement selections before opening a source PDF', async () => {
    const component = mount(PageReorder, {
      target: document.body,
      props: {
        docId: 'doc-1',
        pageCount: 4,
        onClose: vi.fn(),
      },
    })
    await flushPromises()
    await tick()

    const cells = reorderCells()
    cells[0].click()
    cells[2].dispatchEvent(new MouseEvent('click', { bubbles: true, metaKey: true }))
    await tick()

    findButton('reorder.replaceFromPdf').click()
    await tick()

    expect(mockedOpen).not.toHaveBeenCalled()
    expect(document.body.textContent).toContain('reorder.contiguousSelectionRequired')

    unmount(component)
  })
})
