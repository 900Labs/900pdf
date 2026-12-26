/*
  Document store entrypoint: owns DocumentStore, createDocumentStore,
  default lifecycle helpers, and the documentStore singleton.
*/

import {
  closeDocument,
  getRecentFiles,
  openFile,
  reorderPages,
  saveFile,
} from '$lib/api/pdf/index.js'
import { SvelteMap, SvelteSet } from 'svelte/reactivity'
import type { OperationResult } from '../core/operation.js'
import { requireOperationValue } from '../core/operation-exceptions.js'
import { runOperationWithUIResult } from '../core/operation-ui.js'
import { mapDocumentInfoToOpenDocument, mapRecentFilesToStore } from './mapping/mappers.js'
import type { OpenDocument, RecentDocumentFile } from '$lib/domain/document/contracts.js'
import {
  deleteDocument,
  getActiveDocument,
  patchActiveDocument,
  setDocument,
} from './state/access.js'
import { ZOOM_PRESETS } from './state/zoom.js'
import {
  clampDocumentPage,
  clampDocumentZoom,
  getNextZoomInLevel,
  getNextZoomOutLevel,
} from './navigation.js'
import { createSingletonLifecycle } from '../core/singleton.js'
import type { ZoomMode } from '$lib/domain/document/contracts.js'

type RecentFilesRefreshSource = 'openDocumentByPath' | 'loadRecentFiles'
export type DocumentRekey = {
  kind: 'rekeyed'
  previousId: string
  docId: string
  newOrder?: readonly number[]
}
type ActiveDocumentListener = (docId: string | null, rekey?: DocumentRekey) => void
export type DocumentTabChange = DocumentRekey | { kind: 'closed'; docId: string }
type DocumentTabListener = (change: DocumentTabChange) => void

export class DocumentStore {
  private readonly activeDocumentListeners = new SvelteSet<ActiveDocumentListener>()
  private readonly documentTabListeners = new SvelteSet<DocumentTabListener>()

  // ── State ──────────────────────────────────────────────────────────────────

  documents = $state<Map<string, OpenDocument>>(new SvelteMap())

  activeDocId = $state<string | null>(null)

  recentFiles = $state<RecentDocumentFile[]>([])

  isOpening = $state<boolean>(false)

  lastError = $state<string | null>(null)

  private readonly openInFlight: Record<string, Promise<OpenDocument>> = {}
  private readonly pendingSaves = new SvelteMap<
    string,
    { result: Promise<string>; edited: boolean }
  >()

  // ── Derived state ──────────────────────────────────────────────────────────

  activeDocument = $derived<OpenDocument | null>(
    this.activeDocId ? (this.documents.get(this.activeDocId) ?? null) : null
  )

  currentPage = $derived<number>(this.activeDocument?.currentPage ?? 1)

  zoomLevel = $derived<number>(this.activeDocument?.zoomLevel ?? 1.0)

  zoomMode = $derived<ZoomMode>(this.activeDocument?.zoomMode ?? 'fit-width')

  pageCount = $derived<number>(this.activeDocument?.pageCount ?? 0)

  title = $derived<string>(this.activeDocument?.title ?? '')

  hasDocument = $derived<boolean>(this.activeDocument !== null)

  openDocumentList = $derived<OpenDocument[]>(Array.from(this.documents.values()))

  // ── Session operations ─────────────────────────────────────────────────────

  private updateActiveDocId(docId: string | null, rekey?: DocumentRekey): void {
    if (this.activeDocId === docId) {
      return
    }

    this.activeDocId = docId
    for (const listener of this.activeDocumentListeners) {
      listener(docId, rekey)
    }
  }

  subscribeActiveDocument(listener: ActiveDocumentListener): () => void {
    this.activeDocumentListeners.add(listener)
    listener(this.activeDocId)
    return () => {
      this.activeDocumentListeners.delete(listener)
    }
  }

  subscribeDocumentTabChanges(listener: DocumentTabListener): () => void {
    this.documentTabListeners.add(listener)
    return () => this.documentTabListeners.delete(listener)
  }

  async openDocumentByPath(filePath: string, password?: string): Promise<OpenDocument> {
    for (const doc of this.documents.values()) {
      if (doc.filePath === filePath) {
        this.updateActiveDocId(doc.docId)
        return doc
      }
    }

    const inFlight = this.openInFlight[filePath]
    if (inFlight) {
      return inFlight
    }

    const promise = this.openDocumentByPathUncached(filePath, password)
    this.openInFlight[filePath] = promise
    try {
      return await promise
    } finally {
      delete this.openInFlight[filePath]
    }
  }

  private async openDocumentByPathUncached(
    filePath: string,
    password?: string
  ): Promise<OpenDocument> {
    const info = requireOperationValue(
      await runOperationWithUIResult(
        () => openFile(filePath, password),
        {
          errorLabel: '[documentStore] Failed to open document:',
          setLastError: next => {
            this.lastError = next
          },
          setLoading: next => {
            this.isOpening = next
          },
        },
        { loading: true }
      )
    )
    const existing = this.documents.get(info.docId)
    if (existing) {
      this.updateActiveDocId(existing.docId)
      return existing
    }

    const doc = mapDocumentInfoToOpenDocument(info, filePath)
    setDocument(this, doc)
    this.updateActiveDocId(doc.docId)

    void this.refreshRecentFilesBestEffort('openDocumentByPath')
    return doc
  }

  async saveDocument(
    docId: string,
    outputPath: string,
    acknowledgeSignatureInvalidation?: boolean
  ): Promise<void> {
    if (this.pendingSaves.has(docId)) throw new Error('Document is already being saved')
    const result = (
      acknowledgeSignatureInvalidation
        ? saveFile(docId, outputPath, true)
        : saveFile(docId, outputPath)
    ).then(savedId => {
      const current = this.documents.get(docId)
      if (current) {
        this.replaceDocumentTab(docId, { ...current, docId: savedId, isDirty: pending.edited })
      }
      return savedId
    })
    const pending = { result, edited: false }
    this.pendingSaves.set(docId, pending)
    try {
      await result
    } finally {
      this.pendingSaves.delete(docId)
    }
  }

  async reorderDocument(
    docId: string,
    newOrder: number[],
    outputPath: string,
    acknowledgeSignatureInvalidation?: boolean
  ): Promise<void> {
    if (this.pendingSaves.has(docId)) throw new Error('Document is already being saved')
    const result = (
      acknowledgeSignatureInvalidation
        ? reorderPages(docId, newOrder, outputPath, true)
        : reorderPages(docId, newOrder, outputPath)
    ).then(info => {
      const current = this.documents.get(docId)
      if (current && info) {
        const reorderedPage = newOrder.indexOf(current.currentPage - 1) + 1
        this.replaceDocumentTab(
          docId,
          {
            ...current,
            ...info,
            currentPage: clampDocumentPage(reorderedPage, info.pageCount),
          },
          newOrder
        )
      }
      return info?.docId ?? docId
    })
    this.pendingSaves.set(docId, { result, edited: false })
    try {
      await result
    } finally {
      this.pendingSaves.delete(docId)
    }
  }

  private replaceDocumentTab(
    previousId: string,
    updated: OpenDocument,
    newOrder?: readonly number[]
  ): void {
    const next = new SvelteMap<string, OpenDocument>()
    for (const [id, tab] of this.documents) {
      if (id === previousId) {
        next.set(updated.docId, updated)
      } else {
        next.set(id, tab)
      }
    }
    this.documents = next
    const rekey: DocumentRekey | undefined =
      previousId === updated.docId
        ? undefined
        : { kind: 'rekeyed', previousId, docId: updated.docId, newOrder }
    if (rekey) {
      for (const listener of this.documentTabListeners) {
        listener(rekey)
      }
    }
    if (this.activeDocId === previousId) this.updateActiveDocId(updated.docId, rekey)
  }

  isSavingDocument(docId: string): boolean {
    return this.pendingSaves.has(docId)
  }

  async closeDocument(docId?: string): Promise<void> {
    const requestedId = docId ?? this.activeDocId
    if (!requestedId) return
    const pending = this.pendingSaves.get(requestedId)
    const id = pending ? await pending.result.catch(() => requestedId) : requestedId

    requireOperationValue(
      await runOperationWithUIResult(() => closeDocument(id), {
        errorLabel: '[documentStore] Failed to close document in backend:',
        setLastError: next => {
          this.lastError = next
        },
      })
    )

    deleteDocument(this, id)
    for (const listener of this.documentTabListeners) {
      listener({ kind: 'closed', docId: id })
    }

    if (this.activeDocId === id) {
      const remainingIds = Array.from(this.documents.keys())
      this.updateActiveDocId(remainingIds.length > 0 ? remainingIds[remainingIds.length - 1] : null)
    }
  }

  setActiveDocument(docId: string): void {
    if (this.documents.has(docId)) {
      this.updateActiveDocId(docId)
    }
  }

  markDirty(): void {
    const pending = this.activeDocId ? this.pendingSaves.get(this.activeDocId) : undefined
    if (pending) pending.edited = true
    patchActiveDocument(this, { isDirty: true })
  }

  markClean(): void {
    patchActiveDocument(this, { isDirty: false })
  }

  // ── Recents operations ─────────────────────────────────────────────────────

  private getRecentFilesErrorLabel(source: RecentFilesRefreshSource): string {
    return source === 'loadRecentFiles'
      ? '[documentStore] Failed to load recent files:'
      : `[documentStore] Failed to refresh recent files (${source}):`
  }

  async loadRecentFilesResult(
    source: RecentFilesRefreshSource = 'loadRecentFiles'
  ): Promise<OperationResult<RecentDocumentFile[]>> {
    const result = await runOperationWithUIResult(() => getRecentFiles(), {
      errorLabel: this.getRecentFilesErrorLabel(source),
      setLastError: next => {
        this.lastError = next
      },
    })

    if (!result.ok) {
      return result
    }

    const mapped = mapRecentFilesToStore(result.value)
    this.recentFiles = mapped
    return { ok: true, value: mapped }
  }

  async loadRecentFiles(): Promise<RecentDocumentFile[]> {
    const result = await this.loadRecentFilesResult('loadRecentFiles')
    return requireOperationValue(result)
  }

  private async refreshRecentFilesBestEffort(source: RecentFilesRefreshSource): Promise<void> {
    await this.loadRecentFilesResult(source)
  }

  // ── Navigation operations ──────────────────────────────────────────────────

  setPage(page: number): void {
    const doc = getActiveDocument(this)
    if (!doc) return

    patchActiveDocument(this, { currentPage: clampDocumentPage(page, doc.pageCount) })
  }

  prevPage(): void {
    const doc = getActiveDocument(this)
    if (!doc || doc.currentPage <= 1) return
    patchActiveDocument(this, { currentPage: doc.currentPage - 1 })
  }

  nextPage(): void {
    const doc = getActiveDocument(this)
    if (!doc || doc.currentPage >= doc.pageCount) return
    patchActiveDocument(this, { currentPage: doc.currentPage + 1 })
  }

  firstPage(): void {
    patchActiveDocument(this, { currentPage: 1 })
  }

  lastPage(): void {
    const doc = getActiveDocument(this)
    if (!doc) return
    patchActiveDocument(this, { currentPage: doc.pageCount })
  }

  setZoom(level: number): void {
    patchActiveDocument(this, { zoomLevel: clampDocumentZoom(level), zoomMode: 'custom' })
  }

  setZoomWithMode(level: number, mode: ZoomMode): void {
    patchActiveDocument(this, { zoomLevel: clampDocumentZoom(level), zoomMode: mode })
  }

  zoomIn(): void {
    const doc = getActiveDocument(this)
    if (!doc) return

    this.setZoom(getNextZoomInLevel(doc.zoomLevel))
  }

  zoomOut(): void {
    const doc = getActiveDocument(this)
    if (!doc) return

    this.setZoom(getNextZoomOutLevel(doc.zoomLevel))
  }
}

export { ZOOM_PRESETS }

export function createDocumentStore(): DocumentStore {
  return new DocumentStore()
}

const documentStoreLifecycle = createSingletonLifecycle(createDocumentStore)

export const ensureDefaultDocumentStore = documentStoreLifecycle.ensureDefault

export const documentStore = documentStoreLifecycle.singleton
