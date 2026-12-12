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
  status: 'succeeded' | 'failed',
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
