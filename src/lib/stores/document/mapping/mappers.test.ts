import { describe, expect, it } from 'vitest'
import {
  mapDocumentInfoToOpenDocument,
  mapRecentFileToStore,
  mapRecentFilesToStore,
} from './mappers.js'
import type { DocumentInfo, RecentFile } from '$lib/api/pdf/index.js'

describe('document/mappers', () => {
  it('maps transport document info DTOs to store open-document models', () => {
    const info: DocumentInfo = {
      docId: 'doc-42',
      pageCount: 8,
      title: 'Title',
      author: 'Author',
      fileName: 'file.pdf',
      fileSize: 123,
      hasForms: true,
      hasDigitalSignatures: true,
      isEncrypted: false,
      pdfVersion: '1.7',
    }

    const mapped = mapDocumentInfoToOpenDocument(info, '/tmp/file.pdf', '2026-03-06T00:00:00.000Z')

    expect(mapped).toMatchObject({
      ...info,
      filePath: '/tmp/file.pdf',
      currentPage: 1,
      zoomLevel: 1.0,
      zoomMode: 'fit-width',
      isDirty: false,
      openedAt: '2026-03-06T00:00:00.000Z',
    })
  })

  it('maps recents DTOs to store-owned recent document records', () => {
    const recent: RecentFile = {
      path: '/tmp/x.pdf',
      title: 'X',
      lastOpened: '2026-03-06T00:00:00.000Z',
      pageCount: 2,
    }

    expect(mapRecentFileToStore(recent)).toEqual(recent)
    expect(mapRecentFilesToStore([recent])).toEqual([recent])
  })
})
