import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ApiError } from './errors.js'
import { invokeApiCommand } from '../protocol/invoke.js'

const invokeMock = vi.fn()
const wireManifest = {
  commandContractVersion: 14,
  pdfContractVersion: 15,
  runtimeProtocolVersion: 1,
}

vi.mock('@tauri-apps/api', () => ({
  core: {
    invoke: (...args: unknown[]) => invokeMock(...args),
  },
}))

beforeEach(() => {
  invokeMock.mockReset()
})

describe('invokeApiCommand', () => {
  it('invokes core command with validated payload and response', async () => {
    invokeMock.mockImplementation((command: string) => {
      if (command === 'get_api_contract_manifest') {
        return Promise.resolve(wireManifest)
      }

      return Promise.resolve({
        docId: 'doc-1',
        pageCount: 1,
        title: 'Doc',
        author: 'Author',
        fileName: 'doc.pdf',
        fileSize: 1024,
        hasForms: false,
        hasDigitalSignatures: false,
        isEncrypted: false,
        pdfVersion: '1.7',
      })
    })

    const result = await invokeApiCommand('open_file', { path: '/tmp/doc.pdf', password: null })

    expect(invokeMock).toHaveBeenNthCalledWith(1, 'get_api_contract_manifest')
    expect(invokeMock).toHaveBeenCalledWith('open_file', {
      path: '/tmp/doc.pdf',
      password: null,
    })
    expect(result.docId).toBe('doc-1')
  })

  it('rejects when request payload fails runtime contract validation', async () => {
    await expect(
      invokeApiCommand('open_file', { path: 123, password: null } as unknown as {
        path: string
        password: string | null
      })
    ).rejects.toMatchObject({
      code: 'InvalidInput',
    } satisfies Partial<ApiError>)

    expect(invokeMock).not.toHaveBeenCalled()
  })

  it('rejects when request payload includes unknown keys', async () => {
    await expect(
      invokeApiCommand('close_document', {
        docId: 'doc-1',
        extra: true,
      } as unknown as { docId: string })
    ).rejects.toMatchObject({
      code: 'InvalidInput',
    } satisfies Partial<ApiError>)

    expect(invokeMock).not.toHaveBeenCalled()
  })

  it('rejects when required payload fields come from prototype chain', async () => {
    const payload = Object.create({ docId: 'doc-1' }) as { docId: string }

    await expect(invokeApiCommand('close_document', payload)).rejects.toMatchObject({
      code: 'InvalidInput',
    } satisfies Partial<ApiError>)

    expect(invokeMock).not.toHaveBeenCalled()
  })

  it('rejects when IPC response fails runtime contract validation', async () => {
    invokeMock.mockImplementation((command: string) => {
      if (command === 'get_api_contract_manifest') {
        return Promise.resolve(wireManifest)
      }
      return Promise.resolve({ unexpected: true })
    })

    await expect(invokeApiCommand('get_recent_files')).rejects.toMatchObject({
      code: 'InvalidInput',
    } satisfies Partial<ApiError>)
  })
})
