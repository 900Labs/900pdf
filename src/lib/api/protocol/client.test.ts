import { describe, expect, it, vi } from 'vitest'
import { createCommandHandler, type ApiCommandRunner } from './client.js'

describe('api protocol command client', () => {
  it('creates typed handlers that pass built payloads to the command runner', async () => {
    const runner = vi.fn(async () => 'saved') as ApiCommandRunner
    const saveFile = createCommandHandler(
      'save_file',
      (docId: string, outputPath: string) => ({ docId, outputPath }),
      runner
    )

    const result = await saveFile('d1', '/tmp/out.pdf')

    expect(result).toBe('saved')
    expect(runner).toHaveBeenCalledWith('save_file', {
      docId: 'd1',
      outputPath: '/tmp/out.pdf',
    })
  })

  it('supports commands without request payloads', async () => {
    const runner = vi.fn(async () => []) as ApiCommandRunner
    const getRecentFiles = createCommandHandler('get_recent_files', () => undefined, runner)

    await getRecentFiles()

    expect(runner).toHaveBeenCalledWith('get_recent_files', undefined)
  })
})
