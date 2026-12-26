import { describe, expect, it } from 'vitest'
import { createOpenDocumentModel, type DocumentDescriptor } from './contracts.js'

describe('document/contracts', () => {
  it('composes open-document state from domain-owned document descriptors', () => {
    const info: DocumentDescriptor = {
      docId: 'doc-1',
      pageCount: 42,
      title: 'Sample',
      author: 'A',
      fileName: 'sample.pdf',
      fileSize: 1024,
      hasForms: false,
      hasDigitalSignatures: false,
      isEncrypted: false,
      pdfVersion: '1.7',
    }

    const doc = createOpenDocumentModel(info, '/tmp/sample.pdf', '2026-03-06T00:00:00.000Z')

    expect(doc).toMatchObject({
      ...info,
      filePath: '/tmp/sample.pdf',
      currentPage: 1,
      zoomLevel: 1.0,
      zoomMode: 'fit-width',
      isDirty: false,
      openedAt: '2026-03-06T00:00:00.000Z',
    })
  })
})
