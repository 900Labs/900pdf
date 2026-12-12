// @vitest-environment happy-dom

import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import { mount, tick, unmount } from 'svelte'
import MergeSplit from './MergeSplit.svelte'
import { mergePdfs, splitPdf } from '$lib/api/pdf/index.js'
import { open, save } from '@tauri-apps/plugin-dialog'

const { documentStoreMock } = vi.hoisted(() => ({
  documentStoreMock: {
    activeDocument: null as null | {
      docId: string
      filePath: string
      fileName: string
    },
    pageCount: 0,
  },
}))

const { dragDropEventMock } = vi.hoisted(() => ({
  dragDropEventMock: {
    handlers: [] as Array<(event: { payload: { type: string; paths?: string[] } }) => void>,
  },
}))

vi.mock('@tauri-apps/plugin-dialog', () => ({
  open: vi.fn(),
  save: vi.fn(),
}))

vi.mock('@tauri-apps/api/webview', () => ({
  getCurrentWebview: () => ({
    onDragDropEvent: vi.fn(
      async (handler: (event: { payload: { type: string; paths?: string[] } }) => void) => {
        dragDropEventMock.handlers.push(handler)
        return vi.fn()
      }
    ),
  }),
}))

vi.mock('$lib/api/pdf/index.js', () => ({
  mergePdfs: vi.fn(),
  splitPdf: vi.fn(),
}))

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
const mockedMergePdfs = vi.mocked(mergePdfs)
const mockedSplitPdf = vi.mocked(splitPdf)

function flushPromises(): Promise<void> {
  return new Promise(resolve => setTimeout(resolve, 0))
}

function droppedPdf(path: string): File {
  const file = new File(['%PDF-1.7'], path.split('/').at(-1) ?? 'file.pdf', {
    type: 'application/pdf',
  })
  Object.defineProperty(file, 'path', {
    configurable: true,
    value: path,
  })
  return file
}

function dropFiles(target: Element, files: File[]): void {
  const event = new Event('drop', { bubbles: true, cancelable: true })
  Object.defineProperty(event, 'dataTransfer', {
    configurable: true,
    value: {
      files,
      dropEffect: 'copy',
    },
  })
  target.dispatchEvent(event)
}

beforeEach(() => {
  vi.clearAllMocks()
  mockedMergePdfs.mockResolvedValue('/tmp/merged.pdf')
  mockedSplitPdf.mockResolvedValue(['/tmp/source_part_1.pdf'])
  documentStoreMock.activeDocument = null
  documentStoreMock.pageCount = 0
  dragDropEventMock.handlers = []
})

afterEach(() => {
  document.body.innerHTML = ''
})

describe('MergeSplit', () => {
  it('adds dropped PDF files to the merge list', async () => {
    const component = mount(MergeSplit, {
      target: document.body,
      props: {
        mode: 'merge',
        onClose: vi.fn(),
      },
    })

    const dropZone = document.querySelector('.merge-drop-zone')
    expect(dropZone).not.toBeNull()

    dropFiles(dropZone as Element, [droppedPdf('/tmp/a.pdf'), droppedPdf('/tmp/b.pdf')])
    await tick()

    expect(document.body.textContent).toContain('a.pdf')
    expect(document.body.textContent).toContain('b.pdf')

    unmount(component)
  })

  it('adds PDFs delivered through Tauri native drag-drop events', async () => {
    const component = mount(MergeSplit, {
      target: document.body,
      props: {
        mode: 'merge',
        onClose: vi.fn(),
      },
    })
    await flushPromises()

    dragDropEventMock.handlers[0]?.({ payload: { type: 'drop', paths: ['/tmp/native.pdf'] } })
    await tick()

    expect(document.body.textContent).toContain('native.pdf')

    unmount(component)
  })

  it('prompts for output path and calls merge when Merge is clicked', async () => {
    mockedOpen.mockResolvedValue(['/tmp/a.pdf', '/tmp/b.pdf'])
    mockedSave.mockResolvedValue('/tmp/merged.pdf')
    const component = mount(MergeSplit, {
      target: document.body,
      props: {
        mode: 'merge',
        onClose: vi.fn(),
      },
    })

    const addFilesButton = Array.from(document.querySelectorAll('button')).find(button =>
      button.textContent?.includes('mergeSplit.addFiles')
    )
    expect(addFilesButton).toBeDefined()
    ;(addFilesButton as HTMLButtonElement).click()
    await flushPromises()
    await tick()

    const mergeButton = Array.from(document.querySelectorAll('button')).find(button =>
      button.textContent?.includes('mergeSplit.mergeBtn')
    )
    expect(mergeButton).toBeDefined()
    ;(mergeButton as HTMLButtonElement).click()
    await flushPromises()
    await tick()

    expect(mockedSave).toHaveBeenCalledOnce()
    expect(mockedMergePdfs).toHaveBeenCalledWith(['/tmp/a.pdf', '/tmp/b.pdf'], '/tmp/merged.pdf')

    unmount(component)
  })

  it('uses the visible order controls before merging', async () => {
    mockedOpen.mockResolvedValue(['/tmp/a.pdf', '/tmp/b.pdf', '/tmp/c.pdf'])
    mockedSave.mockResolvedValue('/tmp/merged.pdf')
    const component = mount(MergeSplit, {
      target: document.body,
      props: {
        mode: 'merge',
        onClose: vi.fn(),
      },
    })

    const addFilesButton = Array.from(document.querySelectorAll('button')).find(button =>
      button.textContent?.includes('mergeSplit.addFiles')
    )
    expect(addFilesButton).toBeDefined()
    ;(addFilesButton as HTMLButtonElement).click()
    await flushPromises()
    await tick()

    const moveADownButton = document.querySelector(
      'button[aria-label="Move a.pdf down"]'
    ) as HTMLButtonElement | null
    expect(moveADownButton).not.toBeNull()
    moveADownButton!.click()
    await tick()

    const mergeButton = Array.from(document.querySelectorAll('button')).find(button =>
      button.textContent?.includes('mergeSplit.mergeBtn')
    )
    expect(mergeButton).toBeDefined()
    ;(mergeButton as HTMLButtonElement).click()
    await flushPromises()
    await tick()

    expect(mockedMergePdfs).toHaveBeenCalledWith(
      ['/tmp/b.pdf', '/tmp/a.pdf', '/tmp/c.pdf'],
      '/tmp/merged.pdf'
    )

    unmount(component)
  })

  it('prompts for output directory and calls split when Split is clicked', async () => {
    mockedOpen.mockResolvedValue('/tmp/split-out')
    documentStoreMock.activeDocument = {
      docId: 'doc-1',
      filePath: '/tmp/source.pdf',
      fileName: 'source.pdf',
    }
    documentStoreMock.pageCount = 5

    const component = mount(MergeSplit, {
      target: document.body,
      props: {
        mode: 'split',
        onClose: vi.fn(),
      },
    })

    const rangeInput = document.querySelector('#split-ranges') as HTMLInputElement | null
    expect(rangeInput).not.toBeNull()
    rangeInput!.value = '1-2, 4'
    rangeInput!.dispatchEvent(new Event('input', { bubbles: true }))
    await tick()

    const splitButton = Array.from(document.querySelectorAll('button')).find(button =>
      button.textContent?.includes('mergeSplit.splitBtn')
    )
    expect(splitButton).toBeDefined()
    ;(splitButton as HTMLButtonElement).click()
    await flushPromises()
    await tick()

    expect(mockedOpen).toHaveBeenCalledWith({
      directory: true,
      title: 'Choose output directory',
    })
    expect(mockedSplitPdf).toHaveBeenCalledWith(
      '/tmp/source.pdf',
      [
        { start: 0, end: 1 },
        { start: 3, end: 3 },
      ],
      '/tmp/split-out'
    )

    unmount(component)
  })
})
