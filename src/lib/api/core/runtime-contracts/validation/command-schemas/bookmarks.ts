import type { ApiCommandArgs } from '../../../../contracts/commands/index.js'
import { hasStrictShape, isNullableString, isNumber, isString, isUndefined } from '../../guards.js'
import { schemaFor, type DomainCommandSchemas } from '../shared/command-schema-builder.js'
import { isArrayOfBookmarks, isBookmark } from '../shared/domain-validators.js'

export const BOOKMARK_COMMAND_SCHEMAS = {
  add_bookmark: schemaFor<'add_bookmark'>(
    (value): value is ApiCommandArgs<'add_bookmark'> =>
      hasStrictShape(value, { docId: isString, pageIndex: isNumber, label: isNullableString }),
    isBookmark
  ),
  get_bookmarks: schemaFor<'get_bookmarks'>(
    (value): value is ApiCommandArgs<'get_bookmarks'> => hasStrictShape(value, { docId: isString }),
    isArrayOfBookmarks
  ),
  delete_bookmark: schemaFor<'delete_bookmark'>(
    (value): value is ApiCommandArgs<'delete_bookmark'> =>
      hasStrictShape(value, { docId: isString, bookmarkId: isString }),
    isUndefined
  ),
} as const satisfies DomainCommandSchemas<'bookmarks'>
