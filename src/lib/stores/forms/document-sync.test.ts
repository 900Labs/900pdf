import { describe, expect, it, vi } from 'vitest'
import type { DocumentTabChange } from '../document/index.svelte.js'
import { bindFormStoreToDocumentStore } from './document-sync.js'

describe('bindFormStoreToDocumentStore', () => {
  it('loads forms for the active document and clears when no document is active', async () => {
    const listeners = new Set<(docId: string | null) => void>()
    const tabListeners = new Set<(change: DocumentTabChange) => void>()
    const documentStore = {
      subscribeActiveDocument(listener: (docId: string | null) => void) {
        listeners.add(listener)
        listener(null)
        return () => {
          listeners.delete(listener)
        }
      },
      subscribeDocumentTabChanges(listener: (change: DocumentTabChange) => void) {
        tabListeners.add(listener)
        return () => tabListeners.delete(listener)
      },
    }
    const formStore = {
      clear: vi.fn(),
      loadForms: vi.fn().mockResolvedValue(undefined),
      handleDocumentTabChange: vi.fn(),
    }

    const unsubscribe = bindFormStoreToDocumentStore(formStore, documentStore)
    const [listener] = [...listeners]

    listener('doc-1')
    await Promise.resolve()

    expect(formStore.clear).toHaveBeenCalledTimes(1)
    expect(formStore.loadForms).toHaveBeenCalledWith('doc-1')
    const rekey = { kind: 'rekeyed', previousId: 'doc-1', docId: 'new-doc-1' } as const
    for (const listener of tabListeners) listener(rekey)
    expect(formStore.handleDocumentTabChange).toHaveBeenCalledWith(rekey)

    listener(null)

    expect(formStore.clear).toHaveBeenCalledTimes(2)

    unsubscribe()
    expect(listeners.size).toBe(0)
    expect(tabListeners.size).toBe(0)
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
      subscribeDocumentTabChanges: vi.fn(() => vi.fn()),
    }

    let rejectFirst: ((error?: unknown) => void) | undefined
    const formStore = {
      clear: vi.fn(),
      handleDocumentTabChange: vi.fn(),
      loadForms: vi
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

    bindFormStoreToDocumentStore(formStore, documentStore, reportError)
    const [listener] = [...listeners]

    listener('doc-1')
    listener('doc-2')
    expect(rejectFirst).toBeTypeOf('function')
    rejectFirst?.(new Error('stale'))
    await Promise.resolve()

    expect(formStore.loadForms).toHaveBeenNthCalledWith(1, 'doc-1')
    expect(formStore.loadForms).toHaveBeenNthCalledWith(2, 'doc-2')
    expect(reportError).not.toHaveBeenCalled()
  })
})
