import { describe, expect, it, vi } from 'vitest'
import { tauriApiTransport } from './transport.js'

const invokeMock = vi.fn()

vi.mock('@tauri-apps/api', () => ({
  core: {
    invoke: (...args: unknown[]) => invokeMock(...args),
  },
}))

describe('api/protocol/transport', () => {
  it('delegates command invocation to tauri core transport', async () => {
    invokeMock.mockResolvedValueOnce({ ok: true })

    await expect(tauriApiTransport.invoke('get_recent_files', undefined)).resolves.toEqual({
      ok: true,
    })
    expect(invokeMock).toHaveBeenCalledWith('get_recent_files', undefined)
  })
})
