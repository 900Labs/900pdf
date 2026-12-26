import { describe, expect, it } from 'vitest'
import {
  assertRequestContract,
  assertResponseContract,
  createRequestEnvelope,
  createResponseEnvelope,
} from '../core/runtime-contracts/protocol/envelope.js'

function expectRuntimeContractFailure(action: () => void, kind: string, command: string): void {
  try {
    action()
    throw new Error('expected runtime contract validation to fail')
  } catch (error) {
    expect(error).toMatchObject({
      code: 'runtime_contract_validation_failed',
      details: {
        kind,
        command,
      },
    })
  }
}

describe('api/protocol/envelope contracts', () => {
  it('validates known command request payloads', () => {
    expect(() =>
      assertRequestContract(
        createRequestEnvelope('open_file', {
          path: '/tmp/doc.pdf',
          password: null,
        })
      )
    ).not.toThrow()

    expectRuntimeContractFailure(
      () =>
        assertRequestContract(
          createRequestEnvelope('open_file', {
            path: 123 as unknown as string,
            password: null,
          })
        ),
      'request_payload_invalid',
      'open_file'
    )
  })

  it.each([
    'save_setting',
    'reset_settings',
    'close_document',
    'delete_pages',
    'rotate_pages',
    'extract_pages',
    'duplicate_pages',
    'insert_blank_pages',
    'insert_pdf_pages',
    'replace_pages_from_pdf',
    'crop_pages',
    'delete_annotation',
    'delete_annotations',
    'delete_bookmark',
  ] as const)(
    'normalizes the native unit response for %s without accepting unexpected payloads',
    command => {
      for (const raw of [null, undefined]) {
        const response = createResponseEnvelope(command, raw)
        assertResponseContract(response)
        expect(response.result).toBeUndefined()
      }
      expectRuntimeContractFailure(
        () => assertResponseContract(createResponseEnvelope(command, false)),
        'response_payload_invalid',
        command
      )
    }
  )

  it('keeps nullable responses distinct from unit and rejects missing required data', () => {
    for (const command of ['get_setting', 'reorder_pages'] as const) {
      const response = createResponseEnvelope(command, null)
      assertResponseContract(response)
      expect(response.result).toBeNull()
    }
    expectRuntimeContractFailure(
      () => assertResponseContract(createResponseEnvelope('open_file', null)),
      'response_payload_invalid',
      'open_file'
    )
  })

  it('validates known command responses', () => {
    const envelope = createResponseEnvelope('open_file', {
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

    expect(() => assertResponseContract(envelope)).not.toThrow()
    expect(envelope.result.docId).toBe('doc-1')
    expectRuntimeContractFailure(
      () => assertResponseContract(createResponseEnvelope('get_recent_files', { invalid: true })),
      'response_payload_invalid',
      'get_recent_files'
    )
  })
})
