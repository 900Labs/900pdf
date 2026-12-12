import type { DocumentTabChange } from '../document/index.svelte.js'

export type FormSessionStore = {
  clear(): void
  loadForms(docId: string): Promise<void>
  handleDocumentTabChange(change: DocumentTabChange): void
}

export type DocumentSessionSource = {
  subscribeActiveDocument(listener: (docId: string | null) => void): () => void
  subscribeDocumentTabChanges(listener: (change: DocumentTabChange) => void): () => void
}

export type SyncErrorReporter = (docId: string, error: unknown) => void

export function bindFormStoreToDocumentStore(
  formStore: FormSessionStore,
  documentStore: DocumentSessionSource,
  reportError?: SyncErrorReporter
): () => void {
  let generation = 0

  const unsubscribeTabs = documentStore.subscribeDocumentTabChanges(change =>
    formStore.handleDocumentTabChange(change)
  )
  const unsubscribeActive = documentStore.subscribeActiveDocument(docId => {
    generation += 1
    const currentGeneration = generation

    if (!docId) {
      formStore.clear()
      return
    }

    void formStore.loadForms(docId).catch(error => {
      if (currentGeneration !== generation) return
      reportError?.(docId, error)
    })
  })
  return () => {
    generation += 1
    unsubscribeActive()
    unsubscribeTabs()
  }
}
