import type { DocumentInfo, RecentFile } from '$lib/api/pdf/index.js'
import {
  createOpenDocumentModel,
  type DocumentDescriptor,
  type OpenDocument,
  type RecentDocumentFile,
} from '$lib/domain/document/contracts.js'

function mapDocumentInfoToDescriptor(info: DocumentInfo): DocumentDescriptor {
  return {
    docId: info.docId,
    pageCount: info.pageCount,
    title: info.title,
    author: info.author,
    fileName: info.fileName,
    fileSize: info.fileSize,
    hasForms: info.hasForms,
    hasDigitalSignatures: info.hasDigitalSignatures,
    isEncrypted: info.isEncrypted,
    pdfVersion: info.pdfVersion,
  }
}

export function mapDocumentInfoToOpenDocument(
  info: DocumentInfo,
  filePath: string,
  openedAt = new Date().toISOString()
): OpenDocument {
  return createOpenDocumentModel(mapDocumentInfoToDescriptor(info), filePath, openedAt)
}

export function mapRecentFileToStore(file: RecentFile): RecentDocumentFile {
  return {
    path: file.path,
    title: file.title,
    lastOpened: file.lastOpened,
    pageCount: file.pageCount,
  }
}

export function mapRecentFilesToStore(files: RecentFile[]): RecentDocumentFile[] {
  return files.map(mapRecentFileToStore)
}
