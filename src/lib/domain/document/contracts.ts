export type ZoomMode = 'fit-width' | 'fit-page' | 'custom'

export interface DocumentDescriptor {
  docId: string
  pageCount: number
  title: string
  author: string
  fileName: string
  fileSize: number
  hasForms: boolean
  hasDigitalSignatures: boolean
  isEncrypted: boolean
  pdfVersion: string
}

export interface RecentDocumentFile {
  path: string
  title: string
  lastOpened: string
  pageCount: number
}

export type OpenDocument = DocumentDescriptor & {
  filePath: string
  currentPage: number
  zoomLevel: number
  zoomMode: ZoomMode
  isDirty: boolean
  openedAt: string
}

export function createOpenDocumentModel(
  descriptor: DocumentDescriptor,
  filePath: string,
  openedAt = new Date().toISOString()
): OpenDocument {
  return {
    ...descriptor,
    filePath,
    currentPage: 1,
    zoomLevel: 1.0,
    zoomMode: 'fit-width',
    isDirty: false,
    openedAt,
  }
}
