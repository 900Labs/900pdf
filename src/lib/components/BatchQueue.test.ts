// @vitest-environment happy-dom

import { afterEach, expect, it, vi } from 'vitest'
import { mount, tick, unmount } from 'svelte'
import { open, save } from '@tauri-apps/plugin-dialog'
import BatchQueue from './BatchQueue.svelte'
import type { PdfBatchJob, PdfBatchJobResult } from '$lib/api/pdf/index.js'
import { runBatchJob } from '$lib/api/pdf/index.js'

vi.mock('$lib/api/pdf/index.js', () => ({ runBatchJob: vi.fn() }))
vi.mock('@tauri-apps/plugin-dialog', () => ({ open: vi.fn(), save: vi.fn() }))
vi.mock('$lib/stores/app.js', () => ({
  documentStore: { activeDocument: { filePath: '/tmp/third.pdf' }, pageCount: 1 },
  annotationStore: { items: [] },
}))
vi.mock('$lib/stores/ui/index.js', () => ({
  toastStore: { toastError: vi.fn(), toastSuccess: vi.fn() },
}))
vi.mock('$lib/i18n/index.js', () => ({ t: (key: string) => key }))

const jobs: PdfBatchJob[] = [
  {
    id: 'merge',
    label: 'Merge fixture files',
    operation: {
      kind: 'merge',
      paths: ['/tmp/first.pdf', '/tmp/second.pdf'],
      outputPath: '/tmp/merged.pdf',
    },
  },
  {
    id: 'split',
    label: 'Split the open file',
    operation: {
      kind: 'split',
      path: '/tmp/third.pdf',
      ranges: [{ start: 0, end: 0 }],
      outputDir: '/tmp',
    },
  },
  {
    id: 'export',
    label: 'Export text',
    operation: {
      kind: 'exportText',
      inputPath: '/tmp/third.pdf',
      format: 'txt',
      outputPath: '/tmp/part.pdf',
    },
  },
]

function jobResult(
  job: PdfBatchJob,
  status: 'succeeded' | 'failed' | 'skipped',
  outputPaths: string[]
): PdfBatchJobResult {
  return {
    id: job.id,
    label: job.label,
    kind: job.operation.kind,
    status,
    outputPaths,
    message: status,
    warnings: [],
    startedAt: null,
    completedAt: null,
    durationMs: 0,
  }
}

async function click(label: string): Promise<void> {
  const button = await vi.waitFor(() => {
    const match = Array.from(document.querySelectorAll('button')).find(
      candidate => candidate.textContent?.trim() === label
    )
    expect(match, label).toBeDefined()
    expect(match!.disabled, label).toBe(false)
    return match!
  })
  button.click()
  await tick()
}

afterEach(() => {
  document.body.replaceChildren()
  localStorage.clear()
  vi.resetAllMocks()
})

it('protects queued inputs and published outputs across cancellation and retry', async () => {
  vi.mocked(open)
    .mockResolvedValueOnce(['/tmp/first.pdf', '/tmp/second.pdf'])
    .mockResolvedValueOnce('/tmp')
  vi.mocked(save).mockResolvedValueOnce('/tmp/merged.pdf').mockResolvedValueOnce('/tmp/part.pdf')
  let completeFirst!: (result: PdfBatchJobResult) => void
  const firstResult = new Promise<PdfBatchJobResult>(resolve => (completeFirst = resolve))
  vi.mocked(runBatchJob)
    .mockReturnValueOnce(firstResult)
    .mockImplementationOnce(async job => jobResult(job, 'succeeded', ['/tmp/part.pdf']))
    .mockImplementation(async job => jobResult(job, 'failed', []))

  const component = mount(BatchQueue, { target: document.body, props: { onClose: vi.fn() } })
  try {
    await tick()
    await click('batch.mergePdfs')
    await vi.waitFor(() => expect(document.querySelectorAll('.job-list li')).toHaveLength(1))
    const splitRanges = document.querySelector<HTMLInputElement>(
      '[placeholder="batch.splitRangesPlaceholder"]'
    )!
    splitRanges.value = '1'
    splitRanges.dispatchEvent(new Event('input', { bubbles: true }))
    await tick()
    await click('batch.split')
    await vi.waitFor(() => expect(document.querySelectorAll('.job-list li')).toHaveLength(2))
    await click('batch.text')
    await vi.waitFor(() => expect(document.querySelectorAll('.job-list li')).toHaveLength(3))
    await click('batch.runQueue')

    const allInputs = ['/tmp/first.pdf', '/tmp/second.pdf', '/tmp/third.pdf']
    expect(runBatchJob).toHaveBeenNthCalledWith(
      1,
      expect.objectContaining({ operation: jobs[0].operation }),
      allInputs
    )
    await click('batch.stopAfterCurrent')
    completeFirst(
      jobResult(vi.mocked(runBatchJob).mock.calls[0][0], 'succeeded', ['/tmp/merged.pdf'])
    )
    await tick()
    expect(runBatchJob).toHaveBeenCalledTimes(1)

    await click('batch.runQueue')
    await vi.waitFor(() => expect(runBatchJob).toHaveBeenCalledTimes(3))
    expect(runBatchJob).toHaveBeenNthCalledWith(
      2,
      expect.objectContaining({ operation: jobs[1].operation }),
      undefined
    )
    const resumedProtectedPaths = [
      '/tmp/first.pdf',
      '/tmp/second.pdf',
      '/tmp/merged.pdf',
      '/tmp/third.pdf',
      '/tmp/part.pdf',
    ]
    expect(runBatchJob).toHaveBeenNthCalledWith(
      3,
      expect.objectContaining({ operation: jobs[2].operation }),
      resumedProtectedPaths
    )

    await click('batch.retryFailed')
    await click('batch.runQueue')
    expect(runBatchJob).toHaveBeenNthCalledWith(
      4,
      expect.objectContaining({ operation: jobs[2].operation }),
      resumedProtectedPaths
    )
  } finally {
    await unmount(component)
  }
})

function jobCheckbox(index: number): HTMLInputElement {
  const input = document.querySelectorAll<HTMLInputElement>('.job-list .hidden-choice input')[index]
  expect(input).toBeDefined()
  return input
}

async function changeCheckbox(input: HTMLInputElement, checked: boolean): Promise<void> {
  if (input.checked !== checked) input.click()
  await tick()
  expect(input.checked).toBe(checked)
}

it('keeps invisible-text permission explicit and editable for each queued text or CSV job', async () => {
  vi.mocked(save)
    .mockResolvedValueOnce('first.txt')
    .mockResolvedValueOnce('tables.csv')
    .mockResolvedValueOnce('next.txt')
  vi.mocked(runBatchJob).mockImplementation(async job => jobResult(job, 'succeeded', []))
  const onClose = vi.fn()
  const component = mount(BatchQueue, { target: document.body, props: { onClose } })
  try {
    await tick()
    await click('batch.text')
    await vi.waitFor(() => expect(document.querySelectorAll('.job-list li')).toHaveLength(1))
    await click('batch.tables')
    await vi.waitFor(() => expect(document.querySelectorAll('.job-list li')).toHaveLength(2))
    expect(jobCheckbox(0).checked).toBe(false)
    expect(jobCheckbox(1).checked).toBe(false)
    expect(jobCheckbox(0).getAttribute('aria-describedby')).toBeTruthy()
    expect(document.body.textContent).toContain('toolbar.export.invisibleTextWarning')
    await changeCheckbox(jobCheckbox(0), true)
    await changeCheckbox(jobCheckbox(1), true)
    await changeCheckbox(jobCheckbox(1), false)
    await changeCheckbox(jobCheckbox(1), true)
    await click('batch.text')
    await vi.waitFor(() => expect(document.querySelectorAll('.job-list li')).toHaveLength(3))
    expect(jobCheckbox(2).checked).toBe(false)
    await click('batch.runQueue')
    await vi.waitFor(() => expect(runBatchJob).toHaveBeenCalledTimes(3))
    const operations = vi.mocked(runBatchJob).mock.calls.map(([job]) => job.operation)
    expect(operations[0]).toMatchObject({
      kind: 'exportText',
      outputPath: 'first.txt',
      includeHiddenText: true,
    })
    expect(operations[1]).toMatchObject({
      kind: 'exportTables',
      outputPath: 'tables.csv',
      includeHiddenText: true,
    })
    expect(operations[2]).toMatchObject({ kind: 'exportText', outputPath: 'next.txt' })
    expect(operations[2]).not.toHaveProperty('includeHiddenText')
  } finally {
    await unmount(component)
  }
})

it('resets invisible-text permission when saving or loading old and opted-in presets', async () => {
  localStorage.setItem(
    '900pdf.batch.presets.v1',
    JSON.stringify([
      {
        id: 'legacy',
        name: 'Legacy fixture',
        createdAt: '2026-01-01',
        jobs: [
          {
            id: 'one',
            label: 'Text',
            operation: {
              kind: 'exportText',
              inputPath: 'source.pdf',
              format: 'txt',
              outputPath: 'text.txt',
            },
          },
        ],
      },
      {
        id: 'opted',
        name: 'Opted fixture',
        createdAt: '2026-01-01',
        jobs: [
          {
            id: 'two',
            label: 'Table',
            operation: {
              kind: 'exportTables',
              inputPath: 'source.pdf',
              pageIndices: null,
              outputPath: 'table.csv',
              includeHiddenText: true,
            },
          },
        ],
      },
    ])
  )
  const component = mount(BatchQueue, { target: document.body, props: { onClose: vi.fn() } })
  try {
    await tick()
    expect(document.body.textContent).toContain('batch.invisiblePresetReset')
    const select = Array.from(document.querySelectorAll<HTMLSelectElement>('select')).find(node =>
      Array.from(node.options).some(option => option.value === 'legacy')
    )!
    for (const option of select.options) option.selected = option.value === 'legacy'
    expect(select.value).toBe('legacy')
    select.dispatchEvent(new Event('change', { bubbles: true }))
    await tick()
    await click('batch.load')
    expect(jobCheckbox(0).checked).toBe(false)
    await changeCheckbox(jobCheckbox(0), true)
    const name = document.querySelector<HTMLInputElement>(
      '[placeholder="batch.presetNamePlaceholder"]'
    )!
    name.value = 'Saved fixture'
    name.dispatchEvent(new Event('input', { bubbles: true }))
    await tick()
    await click('batch.save')
    const saved = JSON.parse(localStorage.getItem('900pdf.batch.presets.v1')!)
    expect(
      saved.find((preset: { name: string }) => preset.name === 'Saved fixture').jobs[0].operation
    ).not.toHaveProperty('includeHiddenText')
    expect(jobCheckbox(0).checked).toBe(true)
    for (const option of select.options) option.selected = option.value === 'opted'
    expect(select.value).toBe('opted')
    select.dispatchEvent(new Event('change', { bubbles: true }))
    await tick()
    await click('batch.load')
    expect(jobCheckbox(0).checked).toBe(false)
    vi.mocked(runBatchJob).mockImplementation(async job => jobResult(job, 'succeeded', []))
    await click('batch.runQueue')
    await vi.waitFor(() => expect(runBatchJob).toHaveBeenCalledOnce())
    expect(vi.mocked(runBatchJob).mock.calls[0][0].operation).not.toHaveProperty(
      'includeHiddenText'
    )
  } finally {
    await unmount(component)
  }
})

it('requires fresh invisible-text permission after failed and skipped attempts', async () => {
  vi.mocked(save).mockResolvedValueOnce('retry.txt')
  vi.mocked(runBatchJob)
    .mockImplementationOnce(async job => jobResult(job, 'failed', []))
    .mockImplementationOnce(async job => jobResult(job, 'skipped', []))
    .mockImplementationOnce(async job => jobResult(job, 'succeeded', []))
  const component = mount(BatchQueue, { target: document.body, props: { onClose: vi.fn() } })
  try {
    await tick()
    await click('batch.text')
    await vi.waitFor(() => expect(document.querySelectorAll('.job-list li')).toHaveLength(1))
    await changeCheckbox(jobCheckbox(0), true)
    await click('batch.runQueue')
    await vi.waitFor(() => expect(runBatchJob).toHaveBeenCalledTimes(1))
    await vi.waitFor(() => expect(jobCheckbox(0).disabled).toBe(false))
    expect(vi.mocked(runBatchJob).mock.calls[0][0].operation).toMatchObject({
      includeHiddenText: true,
    })
    expect(jobCheckbox(0).checked).toBe(false)
    await click('batch.runQueue')
    await vi.waitFor(() => expect(runBatchJob).toHaveBeenCalledTimes(2))
    await vi.waitFor(() => expect(jobCheckbox(0).disabled).toBe(false))
    expect(vi.mocked(runBatchJob).mock.calls[1][0].operation).not.toHaveProperty(
      'includeHiddenText'
    )
    expect(jobCheckbox(0).checked).toBe(false)
    await changeCheckbox(jobCheckbox(0), true)
    await click('batch.runQueue')
    await vi.waitFor(() => expect(runBatchJob).toHaveBeenCalledTimes(3))
    expect(vi.mocked(runBatchJob).mock.calls[2][0].operation).toMatchObject({
      includeHiddenText: true,
    })
  } finally {
    await unmount(component)
  }
})

it('clears cancelled jobs and blocks closing during a running queue', async () => {
  vi.mocked(save).mockResolvedValueOnce('first.txt').mockResolvedValueOnce('later.csv')
  let finishFirst!: (result: PdfBatchJobResult) => void
  vi.mocked(runBatchJob)
    .mockReturnValueOnce(new Promise(resolve => (finishFirst = resolve)))
    .mockImplementationOnce(async job => jobResult(job, 'succeeded', []))
  const onClose = vi.fn()
  const component = mount(BatchQueue, { target: document.body, props: { onClose } })
  try {
    await tick()
    await click('batch.text')
    await vi.waitFor(() => expect(document.querySelectorAll('.job-list li')).toHaveLength(1))
    await click('batch.tables')
    await vi.waitFor(() => expect(document.querySelectorAll('.job-list li')).toHaveLength(2))
    await changeCheckbox(jobCheckbox(1), true)
    await click('batch.runQueue')
    expect(jobCheckbox(1).disabled).toBe(true)
    expect(
      document.querySelector<HTMLButtonElement>('[aria-label="actions.close"]')?.disabled
    ).toBe(true)
    const escape = new KeyboardEvent('keydown', { key: 'Escape', bubbles: true, cancelable: true })
    document.body.dispatchEvent(escape)
    expect(escape.defaultPrevented).toBe(true)
    expect(onClose).not.toHaveBeenCalled()
    await click('batch.stopAfterCurrent')
    finishFirst(jobResult(vi.mocked(runBatchJob).mock.calls[0][0], 'succeeded', []))
    await vi.waitFor(() => expect(jobCheckbox(1).disabled).toBe(false))
    expect(jobCheckbox(1).checked).toBe(false)
    await click('batch.runQueue')
    await vi.waitFor(() => expect(runBatchJob).toHaveBeenCalledTimes(2))
    expect(vi.mocked(runBatchJob).mock.calls[1][0].operation).not.toHaveProperty(
      'includeHiddenText'
    )
  } finally {
    await unmount(component)
  }
})

it('stops remaining jobs if the host unexpectedly unmounts the queue', async () => {
  vi.mocked(save).mockResolvedValueOnce('first.txt').mockResolvedValueOnce('later.csv')
  let finishFirst!: (result: PdfBatchJobResult) => void
  vi.mocked(runBatchJob).mockReturnValueOnce(new Promise(resolve => (finishFirst = resolve)))
  const component = mount(BatchQueue, { target: document.body, props: { onClose: vi.fn() } })
  let mounted = true
  try {
    await tick()
    await click('batch.text')
    await click('batch.tables')
    await click('batch.runQueue')
    expect(runBatchJob).toHaveBeenCalledOnce()
    await unmount(component)
    mounted = false
    finishFirst(jobResult(vi.mocked(runBatchJob).mock.calls[0][0], 'succeeded', []))
    await tick()
    await tick()
    expect(runBatchJob).toHaveBeenCalledOnce()
  } finally {
    if (mounted) await unmount(component)
  }
})

it('clears permission again when a previously cancelled job is stopped on a later run', async () => {
  vi.mocked(save).mockResolvedValueOnce('first.txt').mockResolvedValueOnce('later.csv')
  let finishFirst!: (result: PdfBatchJobResult) => void
  let finishRetry!: (result: PdfBatchJobResult) => void
  vi.mocked(runBatchJob)
    .mockReturnValueOnce(new Promise(resolve => (finishFirst = resolve)))
    .mockReturnValueOnce(new Promise(resolve => (finishRetry = resolve)))
  const component = mount(BatchQueue, { target: document.body, props: { onClose: vi.fn() } })
  try {
    await tick()
    await click('batch.text')
    await vi.waitFor(() => expect(document.querySelectorAll('.job-list li')).toHaveLength(1))
    await click('batch.tables')
    await vi.waitFor(() => expect(document.querySelectorAll('.job-list li')).toHaveLength(2))
    await changeCheckbox(jobCheckbox(1), true)
    await click('batch.runQueue')
    await click('batch.stopAfterCurrent')
    finishFirst(jobResult(vi.mocked(runBatchJob).mock.calls[0][0], 'failed', []))
    await vi.waitFor(() => expect(jobCheckbox(1).disabled).toBe(false))
    expect(jobCheckbox(1).checked).toBe(false)
    await changeCheckbox(jobCheckbox(1), true)
    await click('batch.runQueue')
    await click('batch.stopAfterCurrent')
    finishRetry(jobResult(vi.mocked(runBatchJob).mock.calls[1][0], 'failed', []))
    await vi.waitFor(() => expect(jobCheckbox(1).disabled).toBe(false))
    expect(jobCheckbox(1).checked).toBe(false)
    expect(runBatchJob).toHaveBeenCalledTimes(2)
  } finally {
    await unmount(component)
  }
})

it('wraps the CSV result message so the missing-page warning remains readable', async () => {
  const message =
    'Exported 2 best-effort table row(s) from 3 page(s). No tables found on pages 2, 3.'
  vi.mocked(save).mockResolvedValueOnce('tables.csv')
  vi.mocked(runBatchJob).mockImplementation(async job => ({
    ...jobResult(job, 'succeeded', ['tables.csv']),
    message,
  }))
  const component = mount(BatchQueue, { target: document.body, props: { onClose: vi.fn() } })
  try {
    await tick()
    await click('batch.tables')
    await click('batch.runQueue')
    const result = await vi.waitFor(() => {
      const element = document.querySelector<HTMLElement>('.job-list small.csv-result')
      expect(element).not.toBeNull()
      return element!
    })
    expect(result.textContent).toBe(message)
    expect(result.classList.contains('csv-result')).toBe(true)
  } finally {
    await unmount(component)
  }
})
