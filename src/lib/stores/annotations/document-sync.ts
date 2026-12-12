import type { DocumentRekey } from '../document/index.svelte.js'

export type AnnotationSessionStore = {
  clear(): void
  loadAnnotations(docId: string, rekey?: DocumentRekey): Promise<void>
}

export type DocumentSessionSource = {
  subscribeActiveDocument(
    listener: (docId: string | null, rekey?: DocumentRekey) => void
  ): () => void
}

export type SyncErrorReporter = (docId: string, error: unknown) => void

export function bindAnnotationStoreToDocumentStore(
  annotationStore: AnnotationSessionStore,
  documentStore: DocumentSessionSource,
  reportError?: SyncErrorReporter
): () => void {
  let generation = 0

  return documentStore.subscribeActiveDocument((docId, rekey) => {
    generation += 1
    const currentGeneration = generation

    if (!docId) {
      annotationStore.clear()
      return
    }

    const load = rekey
      ? annotationStore.loadAnnotations(docId, rekey)
      : annotationStore.loadAnnotations(docId)
    void load.catch(error => {
      if (currentGeneration !== generation) {
        return
      }

      reportError?.(docId, error)
    })
  })
}
