import { beforeEach, describe, expect, it, vi } from 'vitest'

const assertApiCompatibilityContractMock = vi.fn()
const invokeMock = vi.fn()

vi.mock('./handshake.js', () => ({
  assertApiCompatibilityContract: () => assertApiCompatibilityContractMock(),
}))

vi.mock('./transport.js', () => ({
  tauriApiTransport: {
    invoke: (...args: unknown[]) => invokeMock(...args),
  },
}))

describe('executeApiCommand', () => {
  beforeEach(() => {
    assertApiCompatibilityContractMock.mockReset()
    invokeMock.mockReset()
  })

  it('validates requests, asserts the compatibility contract, and validates responses', async () => {
    assertApiCompatibilityContractMock.mockResolvedValue(undefined)
    invokeMock.mockResolvedValue('en')

    const { executeApiCommand } = await import('./invoke.js')
    const result = await executeApiCommand('get_setting', { key: 'language' })

    expect(assertApiCompatibilityContractMock).toHaveBeenCalledTimes(1)
    expect(invokeMock).toHaveBeenCalledWith('get_setting', { key: 'language' })
    expect(result).toBe('en')
  })

  it('supports custom pipelines without touching the default transport', async () => {
    const customAssertCompatibilityContract = vi.fn().mockResolvedValue(undefined)
    const customInvoke = vi.fn().mockResolvedValue('dark')

    const { executeApiCommand } = await import('./invoke.js')
    const result = await executeApiCommand(
      'get_setting',
      { key: 'theme' },
      {
        assertCompatibilityContract: customAssertCompatibilityContract,
        transport: { invoke: customInvoke },
      }
    )

    expect(customAssertCompatibilityContract).toHaveBeenCalledTimes(1)
    expect(customInvoke).toHaveBeenCalledWith('get_setting', { key: 'theme' })
    expect(assertApiCompatibilityContractMock).not.toHaveBeenCalled()
    expect(invokeMock).not.toHaveBeenCalled()
    expect(result).toBe('dark')
  })

  it('throws when the response fails contract validation', async () => {
    assertApiCompatibilityContractMock.mockResolvedValue(undefined)
    invokeMock.mockResolvedValue({ invalid: true })

    const { executeApiCommand } = await import('./invoke.js')

    await expect(executeApiCommand('get_recent_files', undefined)).rejects.toMatchObject({
      code: 'runtime_contract_validation_failed',
      details: {
        kind: 'response_payload_invalid',
        command: 'get_recent_files',
      },
    })
  })
})
