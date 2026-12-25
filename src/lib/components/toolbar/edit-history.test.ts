import { describe, expect, it } from 'vitest'
import {
  editKey,
  emptyEditHistory,
  MAX_QUEUED_EDITS,
  moveHistory,
  queueEdit,
  removeEdit,
} from './edit-history.js'

const remove = (pageIndex: number, objectId: string) => ({
  pageIndex,
  objectId,
  action: 'delete' as const,
})

describe('direct edit history', () => {
  it('updates one entry per object and undoes, redoes and removes changes', () => {
    const one = remove(0, 'a')
    const transformed = {
      pageIndex: 0,
      objectId: 'a',
      action: 'transform' as const,
      bounds: { x: 1, y: 2, width: 3, height: 4 },
    }
    let h = queueEdit(emptyEditHistory(), one)
    h = queueEdit(h, remove(1, 'a'))
    h = queueEdit(h, transformed)
    expect(h.edits.size).toBe(2)
    expect(h.edits.get(editKey(one))).toEqual(transformed)
    h = moveHistory(h, 'undo')
    expect(h.edits.get(editKey(one))).toEqual(one)
    h = moveHistory(h, 'redo')
    expect(h.edits.get(editKey(one))).toEqual(transformed)
    h = removeEdit(h, editKey(one))
    expect(h.edits.size).toBe(1)
    h = moveHistory(h, 'undo')
    expect(h.edits.get(editKey(one))).toEqual(transformed)
  })

  it('drops the redo branch after a new change and ignores identical changes', () => {
    let h = queueEdit(emptyEditHistory(), remove(0, 'a'))
    expect(queueEdit(h, remove(0, 'a'))).toBe(h)
    h = queueEdit(h, remove(0, 'b'))
    h = moveHistory(h, 'undo')
    h = queueEdit(h, remove(0, 'c'))
    expect(moveHistory(h, 'redo')).toBe(h)
    expect([...h.edits.values()].map(item => item.objectId)).toEqual(['a', 'c'])
  })

  it('enforces the limit for distinct objects while allowing updates', () => {
    let h = emptyEditHistory()
    for (let i = 0; i < MAX_QUEUED_EDITS; i++) h = queueEdit(h, remove(0, String(i)))
    expect(queueEdit(h, remove(0, 'extra'))).toBe(h)
    const changed = {
      pageIndex: 0,
      objectId: '0',
      action: 'replace' as const,
      searchText: 'old',
      replacementText: 'new',
    }
    expect(queueEdit(h, changed).edits.get(editKey(changed))).toEqual(changed)
  })
})
