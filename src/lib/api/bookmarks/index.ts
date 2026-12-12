import { createBookmarkApiClient } from './client.js'

export { createBookmarkApiClient } from './client.js'
export type { Bookmark, BookmarkApiClient } from './client.js'

const bookmarkApiClient = createBookmarkApiClient()

export const { addBookmark, deleteBookmark, getBookmarks } = bookmarkApiClient
