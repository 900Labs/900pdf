/*
  Annotation store entrypoint: owns AnnotationStore, synchronized annotation
  store factories, default lifecycle helpers, and the annotationStore singleton.
*/

import {
  getAnnotations,
  addAnnotationReply as apiAddAnnotationReply,
  createAnnotation as apiCreateAnnotation,
  createAnnotations as apiCreateAnnotations,
  updateAnnotation as apiUpdateAnnotation,
  deleteAnnotation as apiDeleteAnnotation,
  deleteAnnotations as apiDeleteAnnotations,
  exportAnnotations as apiExportAnnotations,
  exportAnnotationsToFile as apiExportAnnotationsToFile,
  importAnnotations as apiImportAnnotations,
  importAnnotationsFromFile as apiImportAnnotationsFromFile,
  exportReviewPackageToFile as apiExportReviewPackageToFile,
  exportAnnotationSummaryCsv as apiExportAnnotationSummaryCsv,
  importReviewPackageFromFile as apiImportReviewPackageFromFile,
} from '$lib/api/annotations/index.js'
import { SvelteMap } from 'svelte/reactivity'
import type {
  Annotation,
  AnnotationInput,
  AnnotationReplyInput,
  AnnotationStatus,
  AnnotationUpdate,
} from '$lib/api/annotations/index.js'
import {
  createStoreOperationException,
  requireOperationValue,
} from '../core/operation-exceptions.js'
import { runOperationWithUIResult } from '../core/operation-ui.js'
import type { DocumentRekey } from '../document/index.svelte.js'
import { annotationToolStore } from './annotationToolStore.js'
import {
  bindAnnotationStoreToDocumentStore,
  type DocumentSessionSource,
  type SyncErrorReporter,
} from './document-sync.js'
import { createSingletonLifecycle } from '../core/singleton.js'

type AnnotationHistoryAction =
  | { kind: 'create'; annotation: Annotation }
  | { kind: 'createBatch'; annotations: Annotation[] }
  | { kind: 'delete'; annotation: Annotation; index: number }
  | { kind: 'update'; before: Annotation; after: Annotation }

function moveAnnotationHistory(
  actions: AnnotationHistoryAction[],
  rekey: DocumentRekey
): AnnotationHistoryAction[] {
  const pagePositions = rekey.newOrder
    ? new Map(rekey.newOrder.map((oldPage, newPage) => [oldPage, newPage]))
    : null
  const move = (item: Annotation): Annotation | null => {
    const pageIndex = pagePositions ? pagePositions.get(item.pageIndex) : item.pageIndex
    if (item.docId !== rekey.previousId || pageIndex === undefined) return null
    return { ...item, docId: rekey.docId, pageIndex }
  }

  const moved: AnnotationHistoryAction[] = []
  for (const action of actions) {
    if (action.kind === 'createBatch') {
      const annotations = action.annotations.map(move)
      if (!annotations.every(item => item !== null)) return []
      moved.push({ ...action, annotations })
    } else if (action.kind === 'update') {
      const before = move(action.before)
      const after = move(action.after)
      if (!before || !after) return []
      moved.push({ ...action, before, after })
    } else {
      const annotation = move(action.annotation)
      if (!annotation) return []
      moved.push({ ...action, annotation })
    }
  }
  return moved
}

function remapAnnotationHistoryIds(
  actions: AnnotationHistoryAction[],
  docId: string,
  recreatedIds: ReadonlyMap<string, string>
): AnnotationHistoryAction[] {
  const remap = (annotation: Annotation): Annotation => {
    const id = annotation.docId === docId ? recreatedIds.get(annotation.id) : undefined
    return id === undefined ? annotation : { ...annotation, id }
  }

  return actions.map(action => {
    if (action.kind === 'createBatch') {
      return { ...action, annotations: action.annotations.map(remap) }
    }
    if (action.kind === 'update') {
      return { ...action, before: remap(action.before), after: remap(action.after) }
    }
    return { ...action, annotation: remap(action.annotation) }
  })
}

type CreateAnnotationOptions = {
  select?: boolean
  syncSelectionTool?: boolean
  recordHistory?: boolean
  expectedDocId?: string
  isCurrent?: () => boolean
}

type MutationHistoryOptions = {
  recordHistory?: boolean
}

type SelectionOptions = {
  syncTool?: boolean
}

// ─────────────────────────────────────────────────────────────────────────────
// AnnotationStore class
// ─────────────────────────────────────────────────────────────────────────────

class AnnotationStore {
  private loadRequestId = 0
  // The target stays set while its annotations are loading, when currentDocId is null.
  private loadTargetDocId: string | null = null

  private pendingDeleteIds = new Set<string>()
  private inFlightMutations = $state(0)
  private historyReplay = $state<Promise<void> | null>(null)

  // ── State ──────────────────────────────────────────────────────────────────

  items = $state<Annotation[]>([])

  selectedId = $state<string | null>(null)

  currentDocId = $state<string | null>(null)

  isLoading = $state<boolean>(false)

  lastError = $state<string | null>(null)

  private undoStack = $state<AnnotationHistoryAction[]>([])

  private redoStack = $state<AnnotationHistoryAction[]>([])

  // ── Derived state ──────────────────────────────────────────────────────────

  selectedAnnotation = $derived<Annotation | null>(
    this.selectedId
      ? (this.items.find((annotation: Annotation) => annotation.id === this.selectedId) ?? null)
      : null
  )

  byPage = $derived.by<Map<number, Annotation[]>>(() => {
    const map = new SvelteMap<number, Annotation[]>()
    for (const annotation of this.items) {
      const existing = map.get(annotation.pageIndex)
      if (existing) {
        existing.push(annotation)
      } else {
        map.set(annotation.pageIndex, [annotation])
      }
    }
    return map
  })

  get isReplayingHistory(): boolean {
    return this.historyReplay !== null
  }

  get isHistoryBusy(): boolean {
    return this.isReplayingHistory || this.inFlightMutations > 0
  }

  get canUndo(): boolean {
    return this.undoStack.length > 0
  }

  get canRedo(): boolean {
    return this.redoStack.length > 0
  }

  // ── Load operations ────────────────────────────────────────────────────────

  private requireCurrentDocId(): string {
    if (!this.currentDocId) {
      throw createStoreOperationException('No document loaded')
    }
    return this.currentDocId
  }

  async loadAnnotations(docId: string, rekey?: DocumentRekey): Promise<void> {
    const preserveHistory =
      rekey?.previousId === this.currentDocId && rekey.docId === docId && !this.isHistoryBusy
    const undoStack = preserveHistory ? moveAnnotationHistory(this.undoStack, rekey) : []
    const redoStack = preserveHistory ? moveAnnotationHistory(this.redoStack, rekey) : []
    const priorIds = preserveHistory ? this.items.map(annotation => annotation.id) : []
    this.clear()
    this.loadTargetDocId = docId
    const requestId = this.loadRequestId
    const replay = this.historyReplay
    if (replay) {
      // Different tab IDs can share annotation rows when the PDFs are byte-identical.
      // Let the page render, but read annotations only after the pending write settles.
      this.isLoading = true
      await replay
      if (requestId !== this.loadRequestId) return
    }

    const items = await this.runOperation(
      () => getAnnotations(docId),
      '[annotationStore] Failed to load annotations:',
      { loading: true }
    )
    if (requestId !== this.loadRequestId) {
      return
    }

    this.items = items
    this.currentDocId = docId
    // Saving one of several identical copies forks its SQLite rows. Undo
    // snapshots from before that fork cannot still target the old record IDs.
    const currentIds = new Set(items.map(annotation => annotation.id))
    if (priorIds.every(id => currentIds.has(id))) {
      this.undoStack = undoStack
      this.redoStack = redoStack
    }
  }

  clear(): void {
    this.loadRequestId += 1
    this.loadTargetDocId = null
    this.items = []
    this.selectAnnotation(null)
    this.currentDocId = null
    this.lastError = null
    this.isLoading = false
    this.clearHistory()
  }

  // ── CRUD operations ────────────────────────────────────────────────────────

  async createAnnotation(
    input: AnnotationInput,
    options: CreateAnnotationOptions = {}
  ): Promise<Annotation> {
    const docId = this.requireCurrentDocId()
    if (
      (options.expectedDocId && options.expectedDocId !== docId) ||
      options.isCurrent?.() === false
    ) {
      throw createStoreOperationException('Document changed before annotation creation')
    }
    const requestId = this.loadRequestId
    const created = await this.runMutation(() => apiCreateAnnotation(docId, input))
    if (requestId !== this.loadRequestId || options.isCurrent?.() === false) return created
    this.items = [...this.items, created]
    if (options.recordHistory !== false) {
      this.pushCreateHistory([created])
    }
    if (options.select ?? true) {
      this.selectAnnotation(created.id, { syncTool: options.syncSelectionTool })
    }
    return created
  }

  async createAnnotations(
    inputs: AnnotationInput[],
    options: CreateAnnotationOptions = {}
  ): Promise<Annotation[]> {
    if (inputs.length === 0) return []
    if (inputs.length === 1) {
      return [await this.createAnnotation(inputs[0], options)]
    }

    const docId = this.requireCurrentDocId()
    if (
      (options.expectedDocId && options.expectedDocId !== docId) ||
      options.isCurrent?.() === false
    ) {
      throw createStoreOperationException('Document changed before annotation creation')
    }
    const requestId = this.loadRequestId
    const created = await this.runMutation(async () => {
      const annotations = await apiCreateAnnotations(docId, inputs)
      if (annotations.length !== inputs.length) {
        throw createStoreOperationException('Unexpected number of created annotations')
      }
      return annotations
    })

    if (requestId !== this.loadRequestId || options.isCurrent?.() === false) return created
    this.items = [...this.items, ...created]
    if (options.recordHistory !== false) {
      this.pushCreateHistory(created)
    }
    if (options.select ?? true) {
      this.selectAnnotation(created[created.length - 1].id, {
        syncTool: options.syncSelectionTool,
      })
    }

    return created
  }

  async updateAnnotation(
    id: string,
    updates: AnnotationUpdate,
    options: MutationHistoryOptions = {}
  ): Promise<Annotation> {
    const docId = this.requireCurrentDocId()
    const requestId = this.loadRequestId
    const before = this.items.find((annotation: Annotation) => annotation.id === id) ?? null
    const updated = await this.runMutation(() => apiUpdateAnnotation(docId, id, updates))
    if (requestId !== this.loadRequestId) return updated
    this.items = this.items.map((annotation: Annotation) =>
      annotation.id === id ? updated : annotation
    )
    if (before && options.recordHistory !== false) {
      this.pushUndo({ kind: 'update', before, after: updated })
    }
    return updated
  }

  async deleteAnnotation(id: string, options: MutationHistoryOptions = {}): Promise<void> {
    if (this.pendingDeleteIds.has(id)) return

    const docId = this.requireCurrentDocId()
    const requestId = this.loadRequestId
    const index = this.items.findIndex((annotation: Annotation) => annotation.id === id)
    const deleted = index >= 0 ? this.items[index] : null
    this.pendingDeleteIds.add(id)

    try {
      await this.runMutation(() => apiDeleteAnnotation(docId, id))
      if (requestId !== this.loadRequestId) return
      this.items = this.items.filter((annotation: Annotation) => annotation.id !== id)
      if (deleted && options.recordHistory !== false) {
        this.pushUndo({ kind: 'delete', annotation: deleted, index })
      }
      if (this.selectedId === id) {
        this.selectAnnotation(null)
      }
    } finally {
      this.pendingDeleteIds.delete(id)
    }
  }

  async deleteSelected(): Promise<void> {
    if (this.selectedId && !this.isReplayingHistory) {
      await this.deleteAnnotation(this.selectedId)
    }
  }

  async updateAnnotationStatus(id: string, status: AnnotationStatus): Promise<Annotation> {
    return this.updateAnnotation(id, { status })
  }

  async addReply(id: string, reply: AnnotationReplyInput): Promise<Annotation> {
    const docId = this.requireCurrentDocId()
    const requestId = this.loadRequestId
    const updated = await this.runMutation(() => apiAddAnnotationReply(docId, id, reply))
    if (requestId !== this.loadRequestId) return updated
    this.items = this.items.map((annotation: Annotation) =>
      annotation.id === id ? updated : annotation
    )
    return updated
  }

  // ── Local undo / redo ──────────────────────────────────────────────────────

  async undo(): Promise<void> {
    await this.runHistoryAction(async isCurrent => {
      const action = this.undoStack[this.undoStack.length - 1]
      if (!action) return
      this.undoStack = this.undoStack.slice(0, -1)
      const index = this.undoStack.length
      try {
        const redoAction = await this.applyUndoAction(action, isCurrent)
        if (isCurrent()) this.redoStack = [...this.redoStack, redoAction]
      } catch (error) {
        if (isCurrent()) {
          const undoStack = [...this.undoStack]
          undoStack.splice(index, 0, action)
          this.undoStack = undoStack
        }
        throw error
      }
    })
  }

  async redo(): Promise<void> {
    await this.runHistoryAction(async isCurrent => {
      const action = this.redoStack[this.redoStack.length - 1]
      if (!action) return
      this.redoStack = this.redoStack.slice(0, -1)
      const remaining = this.redoStack
      try {
        const undoAction = await this.applyRedoAction(action, isCurrent)
        if (isCurrent()) this.undoStack = [...this.undoStack, undoAction]
      } catch (error) {
        if (isCurrent() && this.redoStack === remaining) {
          this.redoStack = [...remaining, action]
        }
        throw error
      }
    })
  }

  private async runHistoryAction(
    apply: (isCurrent: () => boolean) => Promise<void>
  ): Promise<void> {
    if (!this.currentDocId || this.isHistoryBusy) return

    let settle!: () => void
    this.historyReplay = new Promise<void>(resolve => {
      settle = resolve
    })
    const requestId = this.loadRequestId
    try {
      await apply(() => requestId === this.loadRequestId)
    } finally {
      this.historyReplay = null
      settle()
    }
  }

  // ── Export / Import ────────────────────────────────────────────────────────

  exportAnnotations(): Promise<string> {
    const docId = this.requireCurrentDocId()
    return this.runMutation(() => apiExportAnnotations(docId))
  }

  exportAnnotationsToFile(outputPath: string): Promise<string> {
    const docId = this.requireCurrentDocId()
    return this.runMutation(() => apiExportAnnotationsToFile(docId, outputPath))
  }

  exportReviewPackageToFile(outputPath: string): Promise<string> {
    const docId = this.requireCurrentDocId()
    return this.runMutation(() => apiExportReviewPackageToFile(docId, outputPath))
  }

  exportAnnotationSummaryCsv(outputPath: string): Promise<string> {
    const docId = this.requireCurrentDocId()
    return this.runMutation(() => apiExportAnnotationSummaryCsv(docId, outputPath))
  }

  async importAnnotations(jsonData: string): Promise<number> {
    const docId = this.requireCurrentDocId()
    const imported = await this.runMutation(() => apiImportAnnotations(docId, jsonData))
    if (this.loadTargetDocId === docId) await this.loadAnnotations(docId)
    return imported.length
  }

  async importAnnotationsFromFile(inputPath: string): Promise<number> {
    const docId = this.requireCurrentDocId()
    const imported = await this.runMutation(() => apiImportAnnotationsFromFile(docId, inputPath))
    if (this.loadTargetDocId === docId) await this.loadAnnotations(docId)
    return imported.length
  }

  async importReviewPackageFromFile(inputPath: string): Promise<number> {
    const docId = this.requireCurrentDocId()
    const imported = await this.runMutation(() => apiImportReviewPackageFromFile(docId, inputPath))
    if (this.loadTargetDocId === docId) await this.loadAnnotations(docId)
    return imported.length
  }

  // ── Selection management ───────────────────────────────────────────────────

  selectAnnotation(id: string | null, options: SelectionOptions = {}): void {
    this.selectedId = id
    if (options.syncTool !== false) {
      annotationToolStore.syncSelection(id)
    }
  }

  // ── Per-page query ─────────────────────────────────────────────────────────

  forPage(pageIndex: number): Annotation[] {
    return this.byPage.get(pageIndex) ?? []
  }

  private async runMutation<T>(mutation: () => Promise<T>): Promise<T> {
    if (this.isReplayingHistory) {
      throw createStoreOperationException('Annotation history is in progress')
    }
    this.inFlightMutations += 1
    try {
      return await this.runOperation(mutation)
    } finally {
      this.inFlightMutations -= 1
    }
  }

  private async runOperation<T>(
    operation: () => Promise<T>,
    errorLabel = '[annotationStore] Mutation failed:',
    options: { loading?: boolean } = {}
  ): Promise<T> {
    const requestId = this.loadRequestId
    const result = await runOperationWithUIResult(
      operation,
      {
        errorLabel,
        setLastError: next => {
          if (requestId === this.loadRequestId) this.lastError = next
        },
        setLoading: next => {
          if (requestId === this.loadRequestId) this.isLoading = next
        },
      },
      options
    )
    return requireOperationValue(result)
  }

  private clearHistory(): void {
    this.undoStack = []
    this.redoStack = []
  }

  private pushUndo(action: AnnotationHistoryAction): void {
    this.undoStack = [...this.undoStack, action]
    this.redoStack = []
  }

  private pushCreateHistory(annotations: Annotation[]): void {
    if (annotations.length === 0) return
    this.pushUndo(
      annotations.length === 1
        ? { kind: 'create', annotation: annotations[0] }
        : { kind: 'createBatch', annotations }
    )
  }

  private annotationToInput(annotation: Annotation): AnnotationInput {
    return {
      pageIndex: annotation.pageIndex,
      annotationType: annotation.annotationType,
      color: annotation.color,
      ...(annotation.content === null ? {} : { content: annotation.content }),
      status: annotation.status,
      bounds: annotation.bounds,
      ...(annotation.stroke ? { stroke: annotation.stroke } : {}),
    }
  }

  private annotationToUpdate(annotation: Annotation): AnnotationUpdate {
    return {
      color: annotation.color,
      content: annotation.content,
      status: annotation.status,
      bounds: annotation.bounds,
      ...(annotation.stroke ? { stroke: annotation.stroke } : {}),
    }
  }

  private insertAnnotationAt(annotation: Annotation, index: number): void {
    const next = [...this.items]
    next.splice(Math.max(0, Math.min(index, next.length)), 0, annotation)
    this.items = next
  }

  private remapRecreatedAnnotations(
    docId: string,
    snapshots: Annotation[],
    recreated: Annotation[]
  ): void {
    const recreatedIds = new Map(
      snapshots.map((snapshot, index) => [snapshot.id, recreated[index].id])
    )
    this.undoStack = remapAnnotationHistoryIds(this.undoStack, docId, recreatedIds)
    this.redoStack = remapAnnotationHistoryIds(this.redoStack, docId, recreatedIds)
  }

  private async recreateAnnotations(docId: string, snapshots: Annotation[]): Promise<Annotation[]> {
    const [snapshot] = snapshots
    if (snapshots.length === 1 && snapshot.replies.length === 0) {
      return [
        await this.runOperation(() => apiCreateAnnotation(docId, this.annotationToInput(snapshot))),
      ]
    }
    return this.runOperation(async () => {
      const recreated = await apiImportAnnotations(docId, JSON.stringify(snapshots))
      if (recreated.length !== snapshots.length) {
        throw createStoreOperationException('Unexpected number of restored annotations')
      }
      return recreated
    })
  }

  private async applyUndoAction(
    action: AnnotationHistoryAction,
    isCurrent: () => boolean
  ): Promise<AnnotationHistoryAction> {
    const docId = this.requireCurrentDocId()

    if (action.kind === 'create' || action.kind === 'createBatch') {
      const live = new Map(this.items.map(annotation => [annotation.id, annotation]))
      const captureReplies = (annotation: Annotation): Annotation => ({
        ...annotation,
        replies: live.get(annotation.id)?.replies ?? annotation.replies,
      })
      const annotations =
        action.kind === 'create'
          ? [captureReplies(action.annotation)]
          : action.annotations.map(captureReplies)
      if (!isCurrent()) return action
      if (annotations.some(annotation => annotation.docId !== docId)) {
        throw createStoreOperationException('Annotation history belongs to a different document')
      }

      const ids = annotations.map(annotation => annotation.id)
      await this.runOperation(() =>
        action.kind === 'create'
          ? apiDeleteAnnotation(docId, ids[0])
          : apiDeleteAnnotations(docId, ids)
      )
      if (!isCurrent()) return action
      const deleted = new Set(ids)
      this.items = this.items.filter(annotation => !deleted.has(annotation.id))
      if (this.selectedId && deleted.has(this.selectedId)) this.selectAnnotation(null)

      return action.kind === 'create'
        ? { kind: 'create', annotation: annotations[0] }
        : { kind: 'createBatch', annotations }
    }

    if (action.kind === 'delete') {
      const [restored] = await this.recreateAnnotations(docId, [action.annotation])
      if (!isCurrent()) return action
      this.remapRecreatedAnnotations(docId, [action.annotation], [restored])
      this.insertAnnotationAt(restored, action.index)
      this.selectAnnotation(restored.id)
      return { kind: 'delete', annotation: restored, index: action.index }
    }

    const reverted = await this.runOperation(() =>
      apiUpdateAnnotation(docId, action.after.id, this.annotationToUpdate(action.before))
    )
    if (!isCurrent()) return action
    this.items = this.items.map((annotation: Annotation) =>
      annotation.id === action.after.id ? reverted : annotation
    )
    this.selectAnnotation(reverted.id)
    return { kind: 'update', before: reverted, after: action.after }
  }

  private async applyRedoAction(
    action: AnnotationHistoryAction,
    isCurrent: () => boolean
  ): Promise<AnnotationHistoryAction> {
    const docId = this.requireCurrentDocId()

    if (action.kind === 'create' || action.kind === 'createBatch') {
      const snapshots = action.kind === 'create' ? [action.annotation] : action.annotations
      const recreated = await this.recreateAnnotations(docId, snapshots)
      if (!isCurrent()) return action
      this.remapRecreatedAnnotations(docId, snapshots, recreated)
      this.items = [...this.items, ...recreated]
      this.selectAnnotation(recreated[recreated.length - 1].id)
      return action.kind === 'create'
        ? { kind: 'create', annotation: recreated[0] }
        : { kind: 'createBatch', annotations: recreated }
    }

    if (action.kind === 'delete') {
      const index = this.items.findIndex(
        (annotation: Annotation) => annotation.id === action.annotation.id
      )
      const deleted = this.items[index] ?? action.annotation
      await this.runOperation(() => apiDeleteAnnotation(docId, action.annotation.id))
      if (!isCurrent()) return action
      this.items = this.items.filter(
        (annotation: Annotation) => annotation.id !== action.annotation.id
      )
      if (this.selectedId === action.annotation.id) {
        this.selectAnnotation(null)
      }
      return { kind: 'delete', annotation: deleted, index: Math.max(0, index) }
    }

    const redone = await this.runOperation(() =>
      apiUpdateAnnotation(docId, action.before.id, this.annotationToUpdate(action.after))
    )
    if (!isCurrent()) return action
    this.items = this.items.map((annotation: Annotation) =>
      annotation.id === action.before.id ? redone : annotation
    )
    this.selectAnnotation(redone.id)
    return { kind: 'update', before: action.before, after: redone }
  }
}

export function createAnnotationStore(): AnnotationStore {
  return new AnnotationStore()
}

function reportAnnotationSyncError(docId: string, error: unknown): void {
  console.error('[annotationStore] Failed to sync annotations for active document:', docId, error)
  return
}

export function createSynchronizedAnnotationStore(
  documentSource: DocumentSessionSource,
  reportError: SyncErrorReporter = reportAnnotationSyncError
): AnnotationStore {
  const store = createAnnotationStore()
  bindAnnotationStoreToDocumentStore(store, documentSource, reportError)
  return store
}

const annotationStoreLifecycle = createSingletonLifecycle(createAnnotationStore)

export const ensureDefaultAnnotationStore = annotationStoreLifecycle.ensureDefault

export const annotationStore = annotationStoreLifecycle.singleton
