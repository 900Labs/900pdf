import { beforeEach, describe, expect, it, vi } from 'vitest'
import type { ApiCommandRunner } from '../protocol/client.js'
import { createBookmarkApiClient, type Bookmark } from './client.js'

let runner: ReturnType<typeof vi.fn> & ApiCommandRunner
let client: ReturnType<typeof createBookmarkApiClient>

describe('bookmarks API', () => {
  beforeEach(() => {
    runner = vi.fn(async () => undefined) as ReturnType<typeof vi.fn> & ApiCommandRunner
    client = createBookmarkApiClient(runner)
  })

  it('adds bookmark with nullable label forwarding', async () => {
    const bookmark: Bookmark = {
      id: 'b1',
      docId: 'd1',
      pageIndex: 4,
      label: 'Page 5',
      createdAt: '2026-03-05T00:00:00Z',
    }
    runner.mockResolvedValueOnce(bookmark)

    const result = await client.addBookmark('d1', 4)

    expect(result).toEqual(bookmark)
    expect(runner).toHaveBeenCalledWith('add_bookmark', {
      docId: 'd1',
      pageIndex: 4,
      label: null,
    })
  })

  it('fetches and deletes bookmarks', async () => {
    runner.mockResolvedValueOnce([]).mockResolvedValueOnce(undefined)

    await client.getBookmarks('d1')
    await client.deleteBookmark('d1', 'b1')

    expect(runner).toHaveBeenNthCalledWith(1, 'get_bookmarks', { docId: 'd1' })
    expect(runner).toHaveBeenNthCalledWith(2, 'delete_bookmark', {
      docId: 'd1',
      bookmarkId: 'b1',
    })
  })
})
