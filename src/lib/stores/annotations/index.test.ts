import { createAnnotationStore } from './index.js'
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import {
  addAnnotationReply,
  createAnnotation,
  createAnnotations,
  deleteAnnotation,
  deleteAnnotations,
  exportAnnotations,
  exportAnnotationsToFile,
  exportReviewPackageToFile,
  exportAnnotationSummaryCsv,
  getAnnotations,
  importAnnotations,
  importAnnotationsFromFile,
  importReviewPackageFromFile,
  updateAnnotation,
  type Annotation,
  type AnnotationInput,
} from '$lib/api/annotations/index.js'
import { annotationToolStore } from './annotationToolStore.js'
import { clearStubbedGlobals } from '$lib/test/module-harness.js'

function stubSvelteGlobals(): void {
  const derived = (<T>(value: T) => value) as (<T>(value: T) => T) & {
    by: <T>(compute: () => T) => T
  }
  derived.by = <T>(compute: () => T) => compute()
  vi.stubGlobal('$state', <T>(value: T) => value)
  vi.stubGlobal('$derived', derived)
}

vi.hoisted(() => {
  const derived = (<T>(value: T) => value) as (<T>(value: T) => T) & {
    by: <T>(compute: () => T) => T
  }
  derived.by = <T>(compute: () => T) => compute()
  vi.stubGlobal('$state', <T>(value: T) => value)
  vi.stubGlobal('$derived', derived)
})

vi.mock('$lib/api/annotations/index.js', () => ({
  getAnnotations: vi.fn(),
  createAnnotation: vi.fn(),
  createAnnotations: vi.fn(),
  updateAnnotation: vi.fn(),
  deleteAnnotation: vi.fn(),
  deleteAnnotations: vi.fn(),
  addAnnotationReply: vi.fn(),
  exportAnnotations: vi.fn(),
  exportAnnotationsToFile: vi.fn(),
  exportReviewPackageToFile: vi.fn(),
  exportAnnotationSummaryCsv: vi.fn(),
  importAnnotations: vi.fn(),
  importAnnotationsFromFile: vi.fn(),
  importReviewPackageFromFile: vi.fn(),
}))

vi.mock('./annotationToolStore.js', () => ({
  annotationToolStore: {
    syncSelection: vi.fn(),
  },
}))

const mockedGetAnnotations = vi.mocked(getAnnotations)
const mockedAddAnnotationReply = vi.mocked(addAnnotationReply)
const mockedCreateAnnotation = vi.mocked(createAnnotation)
const mockedCreateAnnotations = vi.mocked(createAnnotations)
const mockedUpdateAnnotation = vi.mocked(updateAnnotation)
const mockedDeleteAnnotation = vi.mocked(deleteAnnotation)
const mockedDeleteAnnotations = vi.mocked(deleteAnnotations)
const mockedExportAnnotations = vi.mocked(exportAnnotations)
const mockedExportAnnotationsToFile = vi.mocked(exportAnnotationsToFile)
const mockedExportReviewPackageToFile = vi.mocked(exportReviewPackageToFile)
const mockedExportAnnotationSummaryCsv = vi.mocked(exportAnnotationSummaryCsv)
const mockedImportAnnotations = vi.mocked(importAnnotations)
const mockedImportAnnotationsFromFile = vi.mocked(importAnnotationsFromFile)
const mockedImportReviewPackageFromFile = vi.mocked(importReviewPackageFromFile)
const mockedSyncSelection = vi.mocked(annotationToolStore.syncSelection)

function buildAnnotation(id: string, pageIndex = 0): Annotation {
  return {
    id,
    docId: 'doc-1',
    pageIndex,
    annotationType: 'Highlight',
    status: 'open',
    color: '#FFFF00',
    content: `note-${id}`,
    bounds: { x: 1, y: 2, width: 10, height: 12 },
    replies: [],
    createdAt: '2026-03-07T00:00:00Z',
    updatedAt: '2026-03-07T00:00:00Z',
  }
}

function mockPersistedAnnotations(): void {
  const rows = new Map<string, Annotation>()
  let sequence = 0
  const nextId = () => `00000000-0000-4000-8000-${String(++sequence).padStart(12, '0')}`
  const requireAnnotation = (docId: string, id: string): Annotation => {
    const annotation = rows.get(id)
    if (annotation?.docId !== docId) throw new Error(`Unknown annotation ${id} in ${docId}`)
    return annotation
  }
  const createRows = (docId: string, inputs: AnnotationInput[]): Annotation[] => {
    const annotations = inputs.map(input => ({
      ...buildAnnotation(nextId()),
      ...input,
      docId,
      content: input.content ?? null,
    }))
    for (const annotation of annotations) rows.set(annotation.id, annotation)
    return annotations
  }
  const deleteRows = (docId: string, ids: string[]): void => {
    for (const id of ids) requireAnnotation(docId, id)
    for (const id of ids) rows.delete(id)
  }

  mockedGetAnnotations.mockImplementation(async docId =>
    [...rows.values()].filter(annotation => annotation.docId === docId)
  )
  mockedCreateAnnotation.mockImplementation(async (docId, input) => createRows(docId, [input])[0])
  mockedCreateAnnotations.mockImplementation(async (docId, inputs) => createRows(docId, inputs))
  mockedUpdateAnnotation.mockImplementation(async (docId, id, updates) => {
    const annotation = { ...requireAnnotation(docId, id), ...updates }
    rows.set(id, annotation)
    return annotation
  })
  mockedDeleteAnnotation.mockImplementation(async (docId, id) => deleteRows(docId, [id]))
  mockedDeleteAnnotations.mockImplementation(async (docId, ids) => deleteRows(docId, ids))
  mockedAddAnnotationReply.mockImplementation(async (docId, id, input) => {
    const annotation = requireAnnotation(docId, id)
    const replied = {
      ...annotation,
      replies: [
        ...annotation.replies,
        {
          id: nextId(),
          annotationId: id,
          author: input.author ?? 'Reviewer',
          content: input.content,
          createdAt: '2026-03-07T01:00:00Z',
        },
      ],
    }
    rows.set(id, replied)
    return replied
  })
  mockedImportAnnotations.mockImplementation(async (docId, json) => {
    const snapshots = JSON.parse(json) as Annotation[]
    return snapshots.map(snapshot => {
      const id = nextId()
      const annotation = {
        ...snapshot,
        id,
        docId,
        replies: snapshot.replies.map(reply => ({ ...reply, id: nextId(), annotationId: id })),
      }
      rows.set(id, annotation)
      return annotation
    })
  })
}

function createDeferred<T = void>(): {
  promise: Promise<T>
  resolve: (value: T | PromiseLike<T>) => void
} {
  let resolve!: (value: T | PromiseLike<T>) => void
  const promise = new Promise<T>(innerResolve => {
    resolve = innerResolve
  })
  return { promise, resolve }
}

beforeEach(() => {
  stubSvelteGlobals()
  vi.resetAllMocks()
})

afterEach(() => {
  clearStubbedGlobals()
})

describe('annotationStore', () => {
  it('carries settled undo and redo history to the rekeyed tab and remaps recreated pages', async () => {
    const original = buildAnnotation('original')
    const recreated = { ...buildAnnotation('recreated', 1), docId: 'reordered' }
    mockedGetAnnotations
      .mockResolvedValueOnce([])
      .mockResolvedValueOnce([])
      .mockResolvedValueOnce([{ ...recreated, docId: 'saved' }])
      .mockResolvedValueOnce([])
    mockedCreateAnnotation.mockResolvedValueOnce(original).mockResolvedValueOnce(recreated)
    mockedDeleteAnnotation.mockResolvedValue(undefined)
    const store = createAnnotationStore()
    await store.loadAnnotations('doc-1')
    await store.createAnnotation({
      pageIndex: 0,
      annotationType: 'Highlight',
      bounds: original.bounds,
    })
    await store.undo()
    expect(store.canRedo).toBe(true)

    await store.loadAnnotations('reordered', {
      kind: 'rekeyed',
      previousId: 'doc-1',
      docId: 'reordered',
      newOrder: [1, 0],
    })
    await store.redo()
    expect(mockedCreateAnnotation).toHaveBeenLastCalledWith(
      'reordered',
      expect.objectContaining({ pageIndex: 1 })
    )
    expect(store.canUndo).toBe(true)

    await store.loadAnnotations('saved', {
      kind: 'rekeyed',
      previousId: 'reordered',
      docId: 'saved',
    })
    await store.undo()
    expect(mockedDeleteAnnotation).toHaveBeenLastCalledWith('saved', 'recreated')
    expect(store.canRedo).toBe(true)

    await store.loadAnnotations('different-tab')
    expect(store.canUndo).toBe(false)
    expect(store.canRedo).toBe(false)
  })

  it.each([true, false])(
    'reads shared annotations after Undo settles on another tab (success %s)',
    async success => {
      const row = buildAnnotation('shared')
      let rows: Annotation[] = []
      const deletion = createDeferred()
      mockedGetAnnotations.mockImplementation(async docId => rows.map(item => ({ ...item, docId })))
      mockedCreateAnnotation.mockImplementationOnce(async () => {
        rows = [row]
        return row
      })
      mockedDeleteAnnotation.mockImplementationOnce(async () => {
        await deletion.promise
        if (!success) throw new Error('Busy')
        rows = []
      })
      const store = createAnnotationStore()
      await store.loadAnnotations(row.docId)
      await store.createAnnotation({
        pageIndex: row.pageIndex,
        annotationType: row.annotationType,
        bounds: row.bounds,
      })

      const undoing = store.undo()
      const loading = store.loadAnnotations('identical-copy')
      deletion.resolve()
      if (success) await undoing
      else await expect(undoing).rejects.toThrow('Busy')
      await loading

      expect(store.currentDocId).toBe('identical-copy')
      expect(store.items).toEqual(success ? [] : [{ ...row, docId: 'identical-copy' }])
      expect(store.isLoading).toBe(false)
      expect(store.isHistoryBusy).toBe(false)
      expect(store.canUndo).toBe(false)
      expect(store.canRedo).toBe(false)
    }
  )

  it('ignores a late undo response after the tab is rekeyed', async () => {
    const original = buildAnnotation('original')
    const other = { ...buildAnnotation('other', 1), docId: 'rekeyed' }
    mockedGetAnnotations.mockResolvedValueOnce([]).mockResolvedValueOnce([other])
    mockedCreateAnnotation.mockResolvedValueOnce(original)
    const deletion = createDeferred()
    mockedDeleteAnnotation.mockReturnValueOnce(deletion.promise)
    const store = createAnnotationStore()
    await store.loadAnnotations('doc-1')
    await store.createAnnotation({
      pageIndex: 0,
      annotationType: 'Highlight',
      bounds: original.bounds,
    })
    const undoing = store.undo()

    const reloading = store.loadAnnotations('rekeyed', {
      kind: 'rekeyed',
      previousId: 'doc-1',
      docId: 'rekeyed',
    })
    expect(store.isLoading).toBe(true)
    expect(mockedGetAnnotations).toHaveBeenCalledTimes(1)
    deletion.resolve()
    await Promise.all([undoing, reloading])

    expect(store.items).toEqual([other])
    expect(store.canUndo).toBe(false)
    expect(store.canRedo).toBe(false)
  })

  it('discards stale history when a same-tab save forks the annotation record IDs', async () => {
    const original = buildAnnotation('original')
    const forked = { ...buildAnnotation('forked'), docId: 'forked-doc' }
    mockedGetAnnotations.mockResolvedValueOnce([]).mockResolvedValueOnce([forked])
    mockedCreateAnnotation.mockResolvedValueOnce(original)
    const store = createAnnotationStore()
    await store.loadAnnotations('doc-1')
    await store.createAnnotation({
      pageIndex: 0,
      annotationType: 'Highlight',
      bounds: original.bounds,
    })
    expect(store.canUndo).toBe(true)

    await store.loadAnnotations('forked-doc', {
      kind: 'rekeyed',
      previousId: 'doc-1',
      docId: 'forked-doc',
    })

    expect(store.items).toEqual([forked])
    expect(store.canUndo).toBe(false)
    await store.undo()
    expect(mockedDeleteAnnotation).not.toHaveBeenCalled()
  })

  it('loads annotations and tracks document context', async () => {
    mockedGetAnnotations.mockResolvedValueOnce([buildAnnotation('a1', 3)])
    const store = createAnnotationStore()

    await store.loadAnnotations('doc-1')

    expect(store.currentDocId).toBe('doc-1')
    expect(store.items).toHaveLength(1)
    expect(store.isLoading).toBe(false)
    expect(mockedSyncSelection).toHaveBeenCalledWith(null)
  })

  it('executes create/update/delete flows and syncs selected annotation', async () => {
    const existing = buildAnnotation('a1')
    const created = buildAnnotation('a2')
    const updated = { ...created, content: 'updated' }

    mockedGetAnnotations.mockResolvedValueOnce([existing])
    mockedCreateAnnotation.mockResolvedValueOnce(created)
    mockedUpdateAnnotation.mockResolvedValueOnce(updated)
    mockedDeleteAnnotation.mockResolvedValueOnce(undefined)

    const store = createAnnotationStore()
    await store.loadAnnotations('doc-1')

    await store.createAnnotation({
      pageIndex: 0,
      annotationType: 'Highlight',
      bounds: { x: 1, y: 1, width: 20, height: 20 },
    })
    expect(store.selectedId).toBe('a2')
    expect(store.items).toHaveLength(2)

    await store.updateAnnotation('a2', { content: 'updated' })
    expect(store.items.find(item => item.id === 'a2')?.content).toBe('updated')

    await store.deleteSelected()
    expect(store.items.find(item => item.id === 'a2')).toBeUndefined()
    expect(store.selectedId).toBeNull()
  })

  it('creates continuous-tool annotations without selecting or syncing tools', async () => {
    mockedGetAnnotations.mockResolvedValueOnce([])
    mockedCreateAnnotation.mockResolvedValueOnce(buildAnnotation('a1'))

    const store = createAnnotationStore()
    await store.loadAnnotations('doc-1')
    mockedSyncSelection.mockClear()

    await store.createAnnotation(
      {
        pageIndex: 0,
        annotationType: 'Highlight',
        bounds: { x: 1, y: 1, width: 20, height: 20 },
      },
      { select: false }
    )

    expect(store.items).toHaveLength(1)
    expect(store.selectedId).toBeNull()
    expect(mockedSyncSelection).not.toHaveBeenCalled()
  })

  it('undoes and redoes annotation creation', async () => {
    const created = buildAnnotation('a1')
    const redone = buildAnnotation('a2')

    mockedGetAnnotations.mockResolvedValueOnce([])
    mockedCreateAnnotation.mockResolvedValueOnce(created)
    mockedDeleteAnnotation.mockResolvedValueOnce(undefined)
    mockedCreateAnnotation.mockResolvedValueOnce(redone)

    const store = createAnnotationStore()
    await store.loadAnnotations('doc-1')

    await store.createAnnotation({
      pageIndex: 0,
      annotationType: 'Highlight',
      bounds: { x: 1, y: 1, width: 20, height: 20 },
    })
    expect(store.canUndo).toBe(true)

    await store.undo()
    expect(store.items).toHaveLength(0)
    expect(store.canRedo).toBe(true)
    expect(mockedDeleteAnnotation).toHaveBeenCalledWith('doc-1', 'a1')

    await store.redo()
    expect(store.items.map(item => item.id)).toEqual(['a2'])
    expect(mockedCreateAnnotation).toHaveBeenCalledTimes(2)
  })

  it('blocks overlapping history and mutations while exposing busy state', async () => {
    const pendingCreate = createDeferred<Annotation>()
    const pendingDelete = createDeferred<void>()
    mockedGetAnnotations.mockResolvedValueOnce([])
    mockedCreateAnnotation
      .mockResolvedValueOnce(buildAnnotation('a1'))
      .mockReturnValueOnce(pendingCreate.promise)
    mockedDeleteAnnotation.mockReturnValueOnce(pendingDelete.promise)
    const store = createAnnotationStore()
    await store.loadAnnotations('doc-1')
    const input: AnnotationInput = {
      pageIndex: 0,
      annotationType: 'Highlight',
      bounds: { x: 1, y: 1, width: 20, height: 20 },
    }
    await store.createAnnotation(input)
    const creating = store.createAnnotation(input)
    expect(store.isHistoryBusy).toBe(true)
    await store.undo()
    expect(mockedDeleteAnnotation).not.toHaveBeenCalled()
    pendingCreate.resolve(buildAnnotation('a2'))
    await creating
    expect(store.isHistoryBusy).toBe(false)

    const undoing = store.undo()
    expect(store.isHistoryBusy).toBe(true)
    await store.undo()
    store.selectAnnotation('a2')
    await store.deleteSelected()
    await expect(store.deleteAnnotation('a2')).rejects.toThrow('Annotation history is in progress')
    await expect(store.createAnnotation(input)).rejects.toThrow('Annotation history is in progress')
    expect(mockedDeleteAnnotation).toHaveBeenCalledTimes(1)
    expect(mockedCreateAnnotation).toHaveBeenCalledTimes(2)
    pendingDelete.resolve()
    await undoing
    expect(store.isHistoryBusy).toBe(false)
    expect(store.items.map(item => item.id)).toEqual(['a1'])

    const pendingRedo = createDeferred<Annotation>()
    mockedCreateAnnotation.mockReturnValueOnce(pendingRedo.promise)
    const redoing = store.redo()
    await expect(store.updateAnnotation('a1', { content: 'busy' })).rejects.toThrow(
      'Annotation history is in progress'
    )
    expect(mockedUpdateAnnotation).not.toHaveBeenCalled()
    pendingRedo.resolve(buildAnnotation('a3'))
    await redoing
    expect(store.isHistoryBusy).toBe(false)
    expect(store.items.map(item => item.id)).toEqual(['a1', 'a3'])
  })

  it('undoes and redoes without Array.prototype.at', async () => {
    mockedGetAnnotations.mockResolvedValueOnce([])
    mockedCreateAnnotation.mockResolvedValueOnce(buildAnnotation('a1'))
    mockedDeleteAnnotation.mockResolvedValueOnce(undefined)
    mockedCreateAnnotation.mockResolvedValueOnce(buildAnnotation('a2'))

    const store = createAnnotationStore()
    await store.loadAnnotations('doc-1')
    await store.createAnnotation({
      pageIndex: 0,
      annotationType: 'Highlight',
      bounds: { x: 1, y: 1, width: 20, height: 20 },
    })

    const at = Object.getOwnPropertyDescriptor(Array.prototype, 'at')!
    try {
      Reflect.deleteProperty(Array.prototype, 'at')
      await store.undo()
      expect(store.items).toHaveLength(0)
      expect(store.canRedo).toBe(true)
      await store.redo()
      expect(store.items.map(item => item.id)).toEqual(['a2'])
    } finally {
      Object.defineProperty(Array.prototype, 'at', at)
    }
  })

  it('undoes and redoes batch-created annotations as one history action', async () => {
    const createdLineOne = buildAnnotation('a1')
    const createdLineTwo = buildAnnotation('a2')
    const redoneLineOne = buildAnnotation('a3')
    const redoneLineTwo = buildAnnotation('a4')

    mockedGetAnnotations.mockResolvedValueOnce([])
    mockedCreateAnnotations.mockResolvedValueOnce([createdLineOne, createdLineTwo])
    mockedImportAnnotations.mockResolvedValueOnce([redoneLineOne, redoneLineTwo])
    mockedDeleteAnnotations.mockResolvedValueOnce(undefined)

    const store = createAnnotationStore()
    await store.loadAnnotations('doc-1')

    await store.createAnnotations(
      [
        {
          pageIndex: 0,
          annotationType: 'Highlight',
          bounds: { x: 1, y: 10, width: 20, height: 8 },
        },
        {
          pageIndex: 0,
          annotationType: 'Highlight',
          bounds: { x: 1, y: 20, width: 30, height: 8 },
        },
      ],
      { select: false }
    )

    expect(store.items.map(item => item.id)).toEqual(['a1', 'a2'])

    await store.undo()
    expect(store.items).toHaveLength(0)
    expect(store.canUndo).toBe(false)
    expect(store.canRedo).toBe(true)
    expect(mockedDeleteAnnotations).toHaveBeenCalledExactlyOnceWith('doc-1', ['a1', 'a2'])
    expect(mockedDeleteAnnotation).not.toHaveBeenCalled()

    await store.redo()
    expect(store.items.map(item => item.id)).toEqual(['a3', 'a4'])
    expect(mockedImportAnnotations).toHaveBeenCalledWith(
      'doc-1',
      JSON.stringify([createdLineOne, createdLineTwo])
    )
  })

  it('replays a freehand create, edit, and delete across fresh IDs and preserves replies', async () => {
    mockPersistedAnnotations()
    const stroke = [
      { x: 2, y: 3 },
      { x: 8, y: 9 },
    ]
    const changedStroke = [
      { x: 3, y: 4 },
      { x: 9, y: 10 },
    ]
    const store = createAnnotationStore()
    await store.loadAnnotations('doc-1')
    const original = await store.createAnnotation({
      pageIndex: 0,
      annotationType: 'FreehandDraw',
      bounds: { x: 1, y: 2, width: 10, height: 12 },
      stroke,
    })
    await store.updateAnnotation(original.id, { content: 'Marked', stroke: changedStroke })
    const replied = await store.addReply(original.id, { content: 'Follow up' })
    await store.deleteAnnotation(original.id)
    expect(store.items).toEqual([])

    await store.undo()
    const restored = store.items[0]
    expect(restored.id).not.toBe(original.id)
    expect(restored.content).toBe('Marked')
    expect(restored.stroke).toEqual(changedStroke)

    await store.undo()
    expect(mockedUpdateAnnotation).toHaveBeenLastCalledWith(
      'doc-1',
      restored.id,
      expect.objectContaining({ content: null, stroke })
    )
    expect(store.items[0]).toMatchObject({ id: restored.id, content: null, stroke })
    expect(store.items[0].replies).toEqual([
      expect.objectContaining({ annotationId: restored.id, content: 'Follow up' }),
    ])
    expect(store.items[0].replies[0].id).not.toBe(replied.replies[0].id)

    await store.undo()
    expect(mockedDeleteAnnotation).toHaveBeenLastCalledWith('doc-1', restored.id)
    expect(store.items).toEqual([])

    await store.redo()
    const recreated = store.items[0]
    expect(recreated.id).not.toBe(restored.id)
    expect(recreated).toMatchObject({ content: null, stroke })
    expect(recreated.replies).toEqual([
      expect.objectContaining({ annotationId: recreated.id, content: 'Follow up' }),
    ])

    await store.redo()
    expect(store.items[0]).toMatchObject({
      id: recreated.id,
      content: 'Marked',
      stroke: changedStroke,
    })
    await store.addReply(recreated.id, { content: 'Checked again' })
    await store.redo()
    expect(mockedDeleteAnnotation).toHaveBeenLastCalledWith('doc-1', recreated.id)
    expect(store.items).toEqual([])

    await store.undo()
    expect(store.items[0].replies.map(reply => reply.content)).toEqual([
      'Follow up',
      'Checked again',
    ])
  })

  it('replays updates and deletes against the recreated members of a batch', async () => {
    mockPersistedAnnotations()
    const input: AnnotationInput = {
      pageIndex: 0,
      annotationType: 'Highlight',
      content: 'Original',
      bounds: { x: 1, y: 1, width: 10, height: 10 },
    }
    const store = createAnnotationStore()
    await store.loadAnnotations('doc-1')
    const [first, second] = await store.createAnnotations([input, { ...input, pageIndex: 1 }])
    await store.addReply(first.id, { content: 'Keep this reply' })
    await store.updateAnnotation(first.id, { content: 'Updated' })
    await store.deleteAnnotation(second.id)

    await store.undo()
    const restoredSecond = store.items[1]
    expect(restoredSecond.id).not.toBe(second.id)
    await store.undo()
    expect(store.items[0].content).toBe('Original')
    await store.undo()
    expect(mockedDeleteAnnotations).toHaveBeenCalledExactlyOnceWith('doc-1', [
      first.id,
      restoredSecond.id,
    ])
    expect(store.items).toEqual([])

    await store.redo()
    const [redoneFirst, redoneSecond] = store.items
    expect(redoneFirst.id).not.toBe(first.id)
    expect(redoneSecond.id).not.toBe(restoredSecond.id)
    expect(redoneFirst.replies).toEqual([
      expect.objectContaining({ annotationId: redoneFirst.id, content: 'Keep this reply' }),
    ])

    await store.redo()
    expect(store.items.map(item => [item.id, item.content])).toEqual([
      [redoneFirst.id, 'Updated'],
      [redoneSecond.id, 'Original'],
    ])

    await store.redo()
    expect(mockedDeleteAnnotation).toHaveBeenLastCalledWith('doc-1', redoneSecond.id)
    expect(store.items.map(item => item.id)).toEqual([redoneFirst.id])
  })

  it('does not remap the active tab when record recreation on the old tab finishes late', async () => {
    const input: AnnotationInput = {
      pageIndex: 0,
      annotationType: 'Highlight',
      bounds: { x: 1, y: 1, width: 10, height: 10 },
    }
    const original = buildAnnotation('original')
    const other = { ...original, docId: 'other-tab' }
    const pending = createDeferred<Annotation>()
    mockedGetAnnotations.mockResolvedValueOnce([]).mockResolvedValueOnce([other])
    mockedCreateAnnotation.mockResolvedValueOnce(original).mockReturnValueOnce(pending.promise)
    mockedDeleteAnnotation.mockResolvedValue(undefined)
    const store = createAnnotationStore()
    await store.loadAnnotations('doc-1')
    await store.createAnnotation(input)
    await store.undo()
    const redoing = store.redo()

    const loading = store.loadAnnotations('other-tab')
    expect(store.isLoading).toBe(true)
    expect(mockedGetAnnotations).toHaveBeenCalledTimes(1)
    pending.resolve({ ...original, id: 'recreated' })
    await Promise.all([redoing, loading])

    expect(store.items).toEqual([other])
    expect(store.canUndo).toBe(false)
    expect(store.canRedo).toBe(false)
    await store.deleteAnnotation(other.id)
    expect(mockedDeleteAnnotation).toHaveBeenLastCalledWith('other-tab', other.id)
  })

  it('keeps a failed batch undo or redo whole and available for retry', async () => {
    mockPersistedAnnotations()
    const input: AnnotationInput = {
      pageIndex: 0,
      annotationType: 'Highlight',
      bounds: { x: 1, y: 1, width: 10, height: 10 },
    }
    const store = createAnnotationStore()
    await store.loadAnnotations('doc-1')
    const [first, second] = await store.createAnnotations([input, { ...input, pageIndex: 1 }])
    await store.addReply(first.id, { content: 'Retry keeps this' })
    mockedDeleteAnnotations.mockRejectedValueOnce(new Error('Busy'))

    await expect(store.undo()).rejects.toThrow('Busy')
    expect(store.items.map(item => item.id)).toEqual([first.id, second.id])
    expect(store.canUndo).toBe(true)
    expect(store.canRedo).toBe(false)

    await store.undo()
    expect(store.items).toEqual([])
    expect(mockedDeleteAnnotations.mock.calls).toEqual([
      ['doc-1', [first.id, second.id]],
      ['doc-1', [first.id, second.id]],
    ])
    expect(mockedDeleteAnnotation).not.toHaveBeenCalled()
    mockedImportAnnotations.mockRejectedValueOnce(new Error('Busy'))
    await expect(store.redo()).rejects.toThrow('Busy')
    expect(store.items).toEqual([])
    expect(store.canUndo).toBe(false)
    expect(store.canRedo).toBe(true)

    await store.redo()
    expect(store.items.map(item => item.pageIndex)).toEqual([0, 1])
    expect(store.items[0].replies.map(reply => reply.content)).toEqual(['Retry keeps this'])
  })

  it('sends all redaction marks in one request and ignores its result on another tab', async () => {
    const pending = createDeferred<Annotation[]>()
    const input: AnnotationInput = {
      pageIndex: 0,
      annotationType: 'Redaction',
      bounds: { x: 1, y: 1, width: 10, height: 10 },
    }
    const inputs = [input, { ...input, pageIndex: 1 }]
    const other = { ...buildAnnotation('other'), docId: 'other-tab' }
    mockedGetAnnotations.mockResolvedValueOnce([]).mockResolvedValueOnce([other])
    mockedCreateAnnotations.mockReturnValueOnce(pending.promise)
    const store = createAnnotationStore()
    await store.loadAnnotations('doc-1')
    const saving = store.createAnnotations(inputs, {
      expectedDocId: 'doc-1',
      isCurrent: () => store.currentDocId === 'doc-1',
    })

    await store.loadAnnotations('other-tab')
    const created = [
      { ...buildAnnotation('redaction-1'), ...inputs[0] },
      { ...buildAnnotation('redaction-2'), ...inputs[1] },
    ]
    pending.resolve(created)
    await expect(saving).resolves.toEqual(created)

    expect(mockedCreateAnnotations).toHaveBeenCalledExactlyOnceWith('doc-1', inputs)
    expect(mockedCreateAnnotation).not.toHaveBeenCalled()
    expect(store.items).toEqual([other])
    expect(store.canUndo).toBe(false)
  })

  it('does not send a batch after its document guard expires', async () => {
    const input: AnnotationInput = {
      pageIndex: 0,
      annotationType: 'Redaction',
      bounds: { x: 1, y: 1, width: 10, height: 10 },
    }
    mockedGetAnnotations.mockResolvedValueOnce([])
    const store = createAnnotationStore()
    await store.loadAnnotations('doc-1')

    await expect(
      store.createAnnotations([input, input], { expectedDocId: 'doc-1', isCurrent: () => false })
    ).rejects.toThrow('Document changed before annotation creation')
    expect(mockedCreateAnnotations).not.toHaveBeenCalled()
    expect(mockedCreateAnnotation).not.toHaveBeenCalled()
  })

  it('leaves items and history intact when the batch create request fails', async () => {
    mockPersistedAnnotations()
    const input: AnnotationInput = {
      pageIndex: 0,
      annotationType: 'Redaction',
      bounds: { x: 1, y: 1, width: 10, height: 10 },
    }
    const store = createAnnotationStore()
    await store.loadAnnotations('doc-1')
    const original = await store.createAnnotation(input)
    mockedCreateAnnotations.mockRejectedValueOnce(new Error('Busy'))

    await expect(store.createAnnotations([input, input])).rejects.toThrow('Busy')
    expect(store.items).toEqual([original])
    expect(store.selectedId).toBe(original.id)
    expect(mockedCreateAnnotation).toHaveBeenCalledExactlyOnceWith('doc-1', input)

    await store.undo()
    expect(store.items).toEqual([])
    expect(mockedDeleteAnnotation).toHaveBeenCalledExactlyOnceWith('doc-1', original.id)
  })

  it('sends one batch undo to the originating tab even when the active tab changes', async () => {
    const pending = createDeferred()
    const input: AnnotationInput = {
      pageIndex: 0,
      annotationType: 'Redaction',
      bounds: { x: 1, y: 1, width: 10, height: 10 },
    }
    const first = buildAnnotation('first')
    const second = buildAnnotation('second')
    const other = { ...second, docId: 'other-tab' }
    mockedGetAnnotations.mockResolvedValueOnce([]).mockResolvedValueOnce([other])
    mockedCreateAnnotations.mockResolvedValueOnce([first, second])
    mockedDeleteAnnotations.mockReturnValueOnce(pending.promise)
    const store = createAnnotationStore()
    await store.loadAnnotations('doc-1')
    await store.createAnnotations([input, input])
    const undoing = store.undo()

    const loading = store.loadAnnotations('other-tab')
    expect(mockedGetAnnotations).toHaveBeenCalledTimes(1)
    pending.resolve()
    await Promise.all([undoing, loading])

    expect(mockedDeleteAnnotations).toHaveBeenCalledExactlyOnceWith('doc-1', [first.id, second.id])
    expect(mockedDeleteAnnotation).not.toHaveBeenCalled()
    expect(store.items).toEqual([other])
    expect(store.canUndo).toBe(false)
    expect(store.canRedo).toBe(false)
  })

  it('deduplicates concurrent selected annotation deletion', async () => {
    const existing = buildAnnotation('a1')
    const deleteDeferred = createDeferred()

    mockedGetAnnotations.mockResolvedValueOnce([existing])
    mockedDeleteAnnotation.mockReturnValueOnce(deleteDeferred.promise)

    const store = createAnnotationStore()
    await store.loadAnnotations('doc-1')
    store.selectAnnotation('a1')

    const firstDelete = store.deleteSelected()
    const secondDelete = store.deleteSelected()

    expect(mockedDeleteAnnotation).toHaveBeenCalledTimes(1)
    deleteDeferred.resolve()
    await Promise.all([firstDelete, secondDelete])

    expect(store.items).toHaveLength(0)
    expect(store.selectedId).toBeNull()
  })

  it('restores a deleted freehand stroke through undo', async () => {
    const stroke = [
      { x: 2, y: 3 },
      { x: 8, y: 9 },
      { x: 2, y: 3 },
    ]
    const existing = {
      ...buildAnnotation('ink-1'),
      annotationType: 'FreehandDraw' as const,
      stroke,
    }
    mockedGetAnnotations.mockResolvedValueOnce([existing])
    mockedDeleteAnnotation.mockResolvedValueOnce(undefined)
    mockedCreateAnnotation.mockResolvedValueOnce({ ...existing, id: 'ink-2' })
    const store = createAnnotationStore()
    await store.loadAnnotations('doc-1')
    await store.deleteAnnotation('ink-1')
    await store.undo()
    expect(mockedCreateAnnotation).toHaveBeenLastCalledWith(
      'doc-1',
      expect.objectContaining({ stroke })
    )
    expect(store.items[0].stroke).toEqual(stroke)
  })

  it('undoes and redoes annotation deletion by recreating the local record', async () => {
    const existing = buildAnnotation('a1')
    const restored = buildAnnotation('a2')

    mockedGetAnnotations.mockResolvedValueOnce([existing])
    mockedDeleteAnnotation.mockResolvedValueOnce(undefined)
    mockedCreateAnnotation.mockResolvedValueOnce(restored)
    mockedDeleteAnnotation.mockResolvedValueOnce(undefined)

    const store = createAnnotationStore()
    await store.loadAnnotations('doc-1')
    store.selectAnnotation('a1')

    await store.deleteSelected()
    expect(store.items).toHaveLength(0)

    await store.undo()
    expect(store.items.map(item => item.id)).toEqual(['a2'])
    expect(mockedCreateAnnotation).toHaveBeenCalledWith('doc-1', {
      pageIndex: 0,
      annotationType: 'Highlight',
      color: '#FFFF00',
      content: 'note-a1',
      status: 'open',
      bounds: { x: 1, y: 2, width: 10, height: 12 },
    })

    await store.redo()
    expect(store.items).toHaveLength(0)
    expect(mockedDeleteAnnotation).toHaveBeenLastCalledWith('doc-1', 'a2')
  })

  it('undoes and redoes annotation updates', async () => {
    const existing = buildAnnotation('a1')
    const updated = { ...existing, color: '#00FF00' }
    const reverted = { ...existing, updatedAt: '2026-03-07T00:01:00Z' }
    const redone = { ...updated, updatedAt: '2026-03-07T00:02:00Z' }

    mockedGetAnnotations.mockResolvedValueOnce([existing])
    mockedUpdateAnnotation.mockResolvedValueOnce(updated)
    mockedUpdateAnnotation.mockResolvedValueOnce(reverted)
    mockedUpdateAnnotation.mockResolvedValueOnce(redone)

    const store = createAnnotationStore()
    await store.loadAnnotations('doc-1')

    await store.updateAnnotation('a1', { color: '#00FF00' })
    expect(store.items[0].color).toBe('#00FF00')

    await store.undo()
    expect(store.items[0].color).toBe('#FFFF00')
    expect(mockedUpdateAnnotation).toHaveBeenNthCalledWith(2, 'doc-1', 'a1', {
      color: '#FFFF00',
      content: 'note-a1',
      status: 'open',
      bounds: { x: 1, y: 2, width: 10, height: 12 },
    })

    await store.redo()
    expect(store.items[0].color).toBe('#00FF00')
    expect(mockedUpdateAnnotation).toHaveBeenNthCalledWith(3, 'doc-1', 'a1', {
      color: '#00FF00',
      content: 'note-a1',
      status: 'open',
      bounds: { x: 1, y: 2, width: 10, height: 12 },
    })
  })

  it('adds replies without recording a broken annotation-update undo action', async () => {
    const existing = buildAnnotation('a1')
    const withReply = {
      ...existing,
      replies: [
        {
          id: 'reply-1',
          annotationId: 'a1',
          author: 'Reviewer',
          content: 'Looks good',
          createdAt: '2026-07-03T00:00:00Z',
        },
      ],
    }

    mockedGetAnnotations.mockResolvedValueOnce([existing])
    mockedAddAnnotationReply.mockResolvedValueOnce(withReply)

    const store = createAnnotationStore()
    await store.loadAnnotations('doc-1')

    await store.addReply('a1', { content: 'Looks good' })

    expect(store.items[0].replies).toHaveLength(1)
    expect(store.canUndo).toBe(false)
    await store.undo()
    expect(mockedUpdateAnnotation).not.toHaveBeenCalled()
  })

  it('exports/imports annotations with current doc safeguards', async () => {
    mockedGetAnnotations.mockResolvedValue([])
    mockedExportAnnotations.mockResolvedValueOnce('{"annotations":[]}')
    mockedExportAnnotationsToFile.mockResolvedValueOnce('/tmp/annotations.json')
    mockedExportReviewPackageToFile.mockResolvedValueOnce('/tmp/review.json')
    mockedExportAnnotationSummaryCsv.mockResolvedValueOnce('review.csv')
    mockedImportAnnotations.mockResolvedValueOnce([buildAnnotation('a1'), buildAnnotation('a2')])
    mockedImportAnnotationsFromFile.mockResolvedValueOnce([buildAnnotation('a3')])
    mockedImportReviewPackageFromFile.mockResolvedValueOnce([buildAnnotation('a4')])
    mockedGetAnnotations.mockResolvedValueOnce([buildAnnotation('a1')])
    mockedGetAnnotations.mockResolvedValueOnce([buildAnnotation('a3')])
    mockedGetAnnotations.mockResolvedValueOnce([buildAnnotation('a4')])

    const store = createAnnotationStore()
    await store.loadAnnotations('doc-1')

    await expect(store.exportAnnotations()).resolves.toBe('{"annotations":[]}')
    await expect(store.exportAnnotationsToFile('/tmp/annotations.json')).resolves.toBe(
      '/tmp/annotations.json'
    )
    await expect(store.exportReviewPackageToFile('/tmp/review.json')).resolves.toBe(
      '/tmp/review.json'
    )
    await expect(store.importAnnotations('{"annotations":[]}')).resolves.toBe(2)
    await expect(store.exportAnnotationSummaryCsv('review.csv')).resolves.toBe('review.csv')
    await expect(store.importAnnotationsFromFile('/tmp/annotations.json')).resolves.toBe(1)
    await expect(store.importReviewPackageFromFile('/tmp/review.json')).resolves.toBe(1)
    expect(mockedExportAnnotations).toHaveBeenCalledWith('doc-1')
    expect(mockedExportAnnotationsToFile).toHaveBeenCalledWith('doc-1', '/tmp/annotations.json')
    expect(mockedExportReviewPackageToFile).toHaveBeenCalledWith('doc-1', '/tmp/review.json')
    expect(mockedExportAnnotationSummaryCsv).toHaveBeenCalledWith('doc-1', 'review.csv')
    expect(mockedImportAnnotations).toHaveBeenCalledWith('doc-1', '{"annotations":[]}')
    expect(mockedImportAnnotationsFromFile).toHaveBeenCalledWith('doc-1', '/tmp/annotations.json')
    expect(mockedImportReviewPackageFromFile).toHaveBeenCalledWith('doc-1', '/tmp/review.json')
    expect(mockedGetAnnotations).toHaveBeenCalledTimes(4)
  })

  describe.each([
    [
      'JSON',
      mockedImportAnnotations,
      (store: ReturnType<typeof createAnnotationStore>) => store.importAnnotations('[]'),
    ],
    [
      'annotation file',
      mockedImportAnnotationsFromFile,
      (store: ReturnType<typeof createAnnotationStore>) =>
        store.importAnnotationsFromFile('/tmp/annotations.json'),
    ],
    [
      'review file',
      mockedImportReviewPackageFromFile,
      (store: ReturnType<typeof createAnnotationStore>) =>
        store.importReviewPackageFromFile('/tmp/review.json'),
    ],
  ])('%s import during tab changes', (_name, importMock, startImport) => {
    it.each(['finished', 'pending'] as const)(
      'refreshes A when the return-to-A load is %s',
      async ordering => {
        let finishImport!: (value: Annotation[]) => void
        let finishOldLoad!: (value: Annotation[]) => void
        const importResult = new Promise<Annotation[]>(resolve => {
          finishImport = resolve
        })
        const oldLoad = new Promise<Annotation[]>(resolve => {
          finishOldLoad = resolve
        })
        importMock.mockReturnValueOnce(importResult)
        mockedGetAnnotations.mockResolvedValue([])
        const store = createAnnotationStore()
        await store.loadAnnotations('doc-1')
        const importing = startImport(store)
        await store.loadAnnotations('doc-2')
        if (ordering === 'pending') mockedGetAnnotations.mockReturnValueOnce(oldLoad)
        const returning = store.loadAnnotations('doc-1')
        if (ordering === 'finished') await returning
        const imported = buildAnnotation('imported')
        mockedGetAnnotations.mockResolvedValueOnce([imported])
        finishImport([imported])
        await importing
        if (ordering === 'pending') {
          finishOldLoad([])
          await returning
        }
        expect(store.currentDocId).toBe('doc-1')
        expect(store.items.map(item => item.id)).toEqual(['imported'])
      }
    )

    it.each(['switch', 'close'] as const)(
      'does not refresh or replace the active tab after %s',
      async action => {
        let finishImport!: (value: Annotation[]) => void
        importMock.mockReturnValueOnce(
          new Promise(resolve => {
            finishImport = resolve
          })
        )

        mockedGetAnnotations.mockResolvedValue([])
        const store = createAnnotationStore()
        await store.loadAnnotations('doc-1')
        const importing = startImport(store)
        const other = { ...buildAnnotation('other'), docId: 'doc-2' }
        if (action === 'switch') {
          mockedGetAnnotations.mockResolvedValueOnce([other])
          await store.loadAnnotations('doc-2')
        } else store.clear()
        const calls = mockedGetAnnotations.mock.calls.length
        finishImport([buildAnnotation('imported')])
        await importing
        expect(mockedGetAnnotations).toHaveBeenCalledTimes(calls)
        expect(store.currentDocId).toBe(action === 'switch' ? 'doc-2' : null)
        expect(store.items).toEqual(action === 'switch' ? [other] : [])
      }
    )
    it('does not let the import refresh replace a newer tab', async () => {
      let finishRefresh!: (value: Annotation[]) => void
      const refresh = new Promise<Annotation[]>(resolve => {
        finishRefresh = resolve
      })
      mockedGetAnnotations.mockResolvedValue([])
      importMock.mockResolvedValueOnce([buildAnnotation('imported')])
      const store = createAnnotationStore()
      await store.loadAnnotations('doc-1')
      mockedGetAnnotations.mockReturnValueOnce(refresh)
      const importing = startImport(store)
      await vi.waitFor(() => expect(mockedGetAnnotations).toHaveBeenCalledTimes(2))
      const other = { ...buildAnnotation('other'), docId: 'doc-2' }
      mockedGetAnnotations.mockResolvedValueOnce([other])
      await store.loadAnnotations('doc-2')
      finishRefresh([buildAnnotation('imported')])
      await importing
      expect(store.currentDocId).toBe('doc-2')
      expect(store.items).toEqual([other])
    })
  })

  it('throws typed store errors when no document is loaded', async () => {
    const store = createAnnotationStore()

    await expect(
      store.createAnnotation({
        pageIndex: 0,
        annotationType: 'Highlight',
        bounds: { x: 0, y: 0, width: 1, height: 1 },
      })
    ).rejects.toMatchObject({
      name: 'StoreOperationException',
      message: 'No document loaded',
    })
  })
})
