import type { PdfDirectObjectEdit } from '$lib/api/pdf/index.js'
import { MAX_PDF_DIRECT_OBJECT_EDITS } from '$lib/api/contracts/pdf/types.js'

export const MAX_QUEUED_EDITS = MAX_PDF_DIRECT_OBJECT_EDITS

type Change = { key: string; before: PdfDirectObjectEdit | null; after: PdfDirectObjectEdit | null }
export type EditHistory = {
  edits: Map<string, PdfDirectObjectEdit>
  changes: Change[]
  cursor: number
}

export function editKey(edit: Pick<PdfDirectObjectEdit, 'pageIndex' | 'objectId'>): string {
  return JSON.stringify([edit.pageIndex, edit.objectId])
}

export function emptyEditHistory(): EditHistory {
  return { edits: new Map(), changes: [], cursor: 0 }
}

function record(history: EditHistory, key: string, after: PdfDirectObjectEdit | null): EditHistory {
  const before = history.edits.get(key) ?? null
  if (JSON.stringify(before) === JSON.stringify(after)) return history
  if (!before && after && history.edits.size >= MAX_QUEUED_EDITS) return history
  const edits = new Map(history.edits)
  if (after) edits.set(key, after)
  else edits.delete(key)
  const changes = [...history.changes.slice(0, history.cursor), { key, before, after }]
  return { edits, changes, cursor: changes.length }
}

export function queueEdit(history: EditHistory, edit: PdfDirectObjectEdit): EditHistory {
  return record(
    history,
    editKey(edit),
    edit.action === 'transform' ? { ...edit, bounds: { ...edit.bounds } } : { ...edit }
  )
}

export function removeEdit(history: EditHistory, key: string): EditHistory {
  return record(history, key, null)
}

export function moveHistory(history: EditHistory, direction: 'undo' | 'redo'): EditHistory {
  if (direction === 'undo' && history.cursor === 0) return history
  if (direction === 'redo' && history.cursor === history.changes.length) return history
  const cursor = direction === 'undo' ? history.cursor - 1 : history.cursor
  const change = history.changes[cursor]
  const value = direction === 'undo' ? change.before : change.after
  const edits = new Map(history.edits)
  if (value) edits.set(change.key, value)
  else edits.delete(change.key)
  return { edits, changes: history.changes, cursor: direction === 'undo' ? cursor : cursor + 1 }
}
