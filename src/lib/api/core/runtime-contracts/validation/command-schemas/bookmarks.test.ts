import { describe, expect, it } from 'vitest'
import { BOOKMARK_COMMAND_SCHEMAS } from './bookmarks.js'

const bookmark = {
  id: 'bookmark-1',
  docId: 'doc-1',
  pageIndex: 2,
  label: 'Chapter 1',
  createdAt: '2026-05-14T00:00:00Z',
} as const

describe('bookmark command schemas', () => {
  it('validates bookmark mutation request and response shapes', () => {
    expect(
      BOOKMARK_COMMAND_SCHEMAS.add_bookmark.args({
        docId: 'doc-1',
        pageIndex: 2,
        label: null,
      })
    ).toBe(true)
    expect(BOOKMARK_COMMAND_SCHEMAS.add_bookmark.result(bookmark)).toBe(true)
    expect(BOOKMARK_COMMAND_SCHEMAS.add_bookmark.result({ ...bookmark, pageIndex: '2' })).toBe(
      false
    )
  })

  it('validates bookmark list and delete contracts', () => {
    expect(BOOKMARK_COMMAND_SCHEMAS.get_bookmarks.args({ docId: 'doc-1' })).toBe(true)
    expect(BOOKMARK_COMMAND_SCHEMAS.get_bookmarks.result([bookmark])).toBe(true)
    expect(
      BOOKMARK_COMMAND_SCHEMAS.delete_bookmark.args({
        docId: 'doc-1',
        bookmarkId: 'bookmark-1',
      })
    ).toBe(true)
    expect(BOOKMARK_COMMAND_SCHEMAS.delete_bookmark.result(undefined)).toBe(true)
  })
})
