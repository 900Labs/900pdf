import type { OpenDocument } from '$lib/domain/document/contracts.js'
import { SvelteMap } from 'svelte/reactivity'

interface DocumentStateShape {
  documents: Map<string, OpenDocument>
  activeDocId: string | null
}

export function getActiveDocument(
  state: Pick<DocumentStateShape, 'documents' | 'activeDocId'>
): OpenDocument | null {
  const id = state.activeDocId
  if (!id) return null
  return state.documents.get(id) ?? null
}

export function setDocument(
  state: Pick<DocumentStateShape, 'documents'>,
  document: OpenDocument
): void {
  const next = new SvelteMap(state.documents)
  next.set(document.docId, document)
  state.documents = next
}

export function deleteDocument(state: Pick<DocumentStateShape, 'documents'>, docId: string): void {
  const next = new SvelteMap(state.documents)
  next.delete(docId)
  state.documents = next
}

export function patchActiveDocument(
  state: Pick<DocumentStateShape, 'documents' | 'activeDocId'>,
  updates: Partial<OpenDocument>
): void {
  const id = state.activeDocId
  if (!id) return

  const existing = state.documents.get(id)
  if (!existing) return

  const next = new SvelteMap(state.documents)
  next.set(id, { ...existing, ...updates })
  state.documents = next
}
