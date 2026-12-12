import { describe, expect, it, vi } from 'vitest'
import type { DocumentRekey } from '../document/index.svelte.js'
import { bindAnnotationStoreToDocumentStore } from './document-sync.js'

describe('bindAnnotationStoreToDocumentStore', () => {
  it('loads annotations for the current document and clears when no document is active', async () => {
    const listeners = new Set<(docId: string | null, rekey?: DocumentRekey) => void>()
    const documentStore = {
      subscribeActiveDocument(listener: (docId: string | null, rekey?: DocumentRekey) => void) {
        listeners.add(listener)
        listener(null)
        return () => {
          listeners.delete(listener)
        }
      },
    }
    const annotationStore = {
      clear: vi.fn(),
      loadAnnotations: vi.fn().mockResolvedValue(undefined),
    }

    const unsubscribe = bindAnnotationStoreToDocumentStore(annotationStore, documentStore)
    const [listener] = [...listeners]

    listener('doc-1')
    await Promise.resolve()

    expect(annotationStore.clear).toHaveBeenCalledTimes(1)
    expect(annotationStore.loadAnnotations).toHaveBeenCalledWith('doc-1')
    const rekey = { kind: 'rekeyed', previousId: 'doc-1', docId: 'doc-2' } as const
    listener('doc-2', rekey)
    expect(annotationStore.loadAnnotations).toHaveBeenCalledWith('doc-2', rekey)

    listener(null)

    expect(annotationStore.clear).toHaveBeenCalledTimes(2)

    unsubscribe()
    expect(listeners.size).toBe(0)
  })

  it('suppresses stale load failures after a newer document becomes active', async () => {
    const listeners = new Set<(docId: string | null) => void>()
    const documentStore = {
      subscribeActiveDocument(listener: (docId: string | null) => void) {
        listeners.add(listener)
        return () => {
          listeners.delete(listener)
        }
      },
    }

    let rejectFirst: ((error?: unknown) => void) | undefined
    const annotationStore = {
      clear: vi.fn(),
      loadAnnotations: vi
        .fn()
        .mockImplementationOnce(
          () =>
            new Promise<void>((_resolve, reject) => {
              rejectFirst = reject
            })
        )
        .mockResolvedValueOnce(undefined),
    }
    const reportError = vi.fn()

    bindAnnotationStoreToDocumentStore(annotationStore, documentStore, reportError)
    const [listener] = [...listeners]

    listener('doc-1')
    listener('doc-2')
    expect(rejectFirst).toBeTypeOf('function')
    rejectFirst?.(new Error('stale'))
    await Promise.resolve()

    expect(annotationStore.loadAnnotations).toHaveBeenNthCalledWith(1, 'doc-1')
    expect(annotationStore.loadAnnotations).toHaveBeenNthCalledWith(2, 'doc-2')
    expect(reportError).not.toHaveBeenCalled()
  })
})
