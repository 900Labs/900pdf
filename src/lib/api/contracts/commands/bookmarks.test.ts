import { describe, expect, expectTypeOf, it } from 'vitest'
import { BOOKMARK_COMMANDS, type BookmarkApiCommandMap } from './bookmarks.js'

describe('api/contracts/commands/bookmarks', () => {
  it('exports canonical bookmark command ordering', () => {
    expect(BOOKMARK_COMMANDS).toEqual(['add_bookmark', 'get_bookmarks', 'delete_bookmark'])
    expect(BOOKMARK_COMMANDS).toHaveLength(3)
  })

  it('keeps bookmark command map request/response contracts aligned', () => {
    expectTypeOf<BookmarkApiCommandMap['add_bookmark']['args']>().toEqualTypeOf<{
      docId: string
      pageIndex: number
      label: string | null
    }>()
    expectTypeOf<BookmarkApiCommandMap['get_bookmarks']['args']>().toEqualTypeOf<{
      docId: string
    }>()
    expectTypeOf<BookmarkApiCommandMap['get_bookmarks']['result']>().toEqualTypeOf<
      BookmarkApiCommandMap['add_bookmark']['result'][]
    >()
    expectTypeOf<BookmarkApiCommandMap['delete_bookmark']['args']>().toEqualTypeOf<{
      docId: string
      bookmarkId: string
    }>()
    expectTypeOf<BookmarkApiCommandMap['delete_bookmark']['result']>().toEqualTypeOf<void>()
  })
})
