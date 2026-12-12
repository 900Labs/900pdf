import { createCommandHandler, type ApiCommandRunner } from '../protocol/client.js'
import type { Bookmark } from '../contracts/commands/bookmarks.js'

export type { Bookmark }

export interface BookmarkApiClient {
  addBookmark(docId: string, pageIndex: number, label?: string): Promise<Bookmark>
  getBookmarks(docId: string): Promise<Bookmark[]>
  deleteBookmark(docId: string, bookmarkId: string): Promise<void>
}

export function createBookmarkApiClient(runner?: ApiCommandRunner): BookmarkApiClient {
  return {
    addBookmark: createCommandHandler(
      'add_bookmark',
      (docId: string, pageIndex: number, label?: string) => ({
        docId,
        pageIndex,
        label: label ?? null,
      }),
      runner
    ),
    getBookmarks: createCommandHandler('get_bookmarks', (docId: string) => ({ docId }), runner),
    deleteBookmark: createCommandHandler(
      'delete_bookmark',
      (docId: string, bookmarkId: string) => ({ docId, bookmarkId }),
      runner
    ),
  }
}
