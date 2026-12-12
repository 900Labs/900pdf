export interface Bookmark {
  id: string
  docId: string
  pageIndex: number
  label: string
  createdAt: string
}

export interface BookmarkApiCommandMap {
  add_bookmark: {
    args: { docId: string; pageIndex: number; label: string | null }
    result: Bookmark
  }
  get_bookmarks: {
    args: { docId: string }
    result: Bookmark[]
  }
  delete_bookmark: {
    args: { docId: string; bookmarkId: string }
    result: void
  }
}

export const BOOKMARK_COMMANDS = [
  'add_bookmark',
  'get_bookmarks',
  'delete_bookmark',
] as const satisfies readonly (keyof BookmarkApiCommandMap)[]
