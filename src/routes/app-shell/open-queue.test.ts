import { describe, expect, it, vi } from 'vitest'
import { createOpenQueue } from './open-queue.js'

const tick = () => new Promise(resolve => setTimeout(resolve, 0))

describe('desktop open queue', () => {
  it('waits for an encrypted prompt or cancellation before opening the next path', async () => {
    let finish!: () => void
    const open = vi.fn((path: string) =>
      path === '/a.pdf'
        ? new Promise<void>(resolve => {
            finish = resolve
          })
        : Promise.resolve()
    )
    const queue = createOpenQueue(open)
    queue.enqueue(['/a.pdf', '/b.PDF', '/b.PDF', '/ignored.txt'])
    expect(open.mock.calls.map(call => call[0])).toEqual(['/a.pdf'])
    queue.enqueue(['/a.pdf', '/b.PDF'])
    finish()
    await tick()
    expect(open.mock.calls.map(call => call[0])).toEqual(['/a.pdf', '/b.PDF'])
  })

  it('continues after an open error and stops after disposal', async () => {
    const open = vi.fn().mockRejectedValueOnce(new Error('failed')).mockResolvedValue(undefined)
    const log = vi.spyOn(console, 'error').mockImplementation(() => {})
    const queue = createOpenQueue(open)
    queue.enqueue(['/a.pdf', '/b.pdf'])
    await tick()
    expect(open).toHaveBeenCalledTimes(2)
    queue.dispose()
    queue.enqueue(['/c.pdf'])
    expect(open).toHaveBeenCalledTimes(2)
    log.mockRestore()
  })
  it('holds new opens until another modal is closed', async () => {
    let modalOpen = true
    const open = vi.fn().mockResolvedValue(undefined)
    const queue = createOpenQueue(open, () => !modalOpen)
    queue.enqueue(['/a.pdf'])
    expect(open).not.toHaveBeenCalled()
    modalOpen = false
    queue.resume()
    await tick()
    expect(open).toHaveBeenCalledWith('/a.pdf')
  })
})
