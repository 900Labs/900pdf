import { describe, expect, it } from 'vitest'
import { deleteDocument, getActiveDocument, patchActiveDocument, setDocument } from './access.js'
import type { OpenDocument } from '$lib/domain/document/contracts.js'

function createDoc(overrides: Partial<OpenDocument> = {}): OpenDocument {
  const doc: OpenDocument = {
    docId: 'doc-1',
    filePath: '/tmp/a.pdf',
    title: 'A',
    author: 'Author',
    fileName: 'a.pdf',
    fileSize: 1,
    pageCount: 10,
    hasForms: false,
    hasDigitalSignatures: false,
    isEncrypted: false,
    pdfVersion: '1.7',
    currentPage: 1,
    zoomLevel: 1.0,
    zoomMode: 'fit-width',
    isDirty: false,
    openedAt: '2026-03-07T00:00:00.000Z',
    ...overrides,
  }
  return doc
}

describe('document/state-access', () => {
  it('keeps selectors separate from mutators', () => {
    const doc = createDoc()
    const state = {
      documents: new Map<string, OpenDocument>([[doc.docId, doc]]),
      activeDocId: doc.docId,
    }

    expect(getActiveDocument(state)?.docId).toBe('doc-1')
  })

  it('mutators apply immutable map updates and return void consistently', () => {
    const doc = createDoc()
    const state = {
      documents: new Map<string, OpenDocument>(),
      activeDocId: doc.docId,
    }

    const setResult = setDocument(state, doc)
    expect(setResult).toBeUndefined()
    expect(state.documents.get('doc-1')?.filePath).toBe('/tmp/a.pdf')

    const beforePatch = state.documents
    const patchResult = patchActiveDocument(state, { currentPage: 4, isDirty: true })
    expect(patchResult).toBeUndefined()
    expect(state.documents).not.toBe(beforePatch)
    expect(state.documents.get('doc-1')?.currentPage).toBe(4)
    expect(state.documents.get('doc-1')?.isDirty).toBe(true)

    const beforeDelete = state.documents
    const deleteResult = deleteDocument(state, 'doc-1')
    expect(deleteResult).toBeUndefined()
    expect(state.documents).not.toBe(beforeDelete)
    expect(state.documents.has('doc-1')).toBe(false)
  })
})
