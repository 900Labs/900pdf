import { describe, expect, it } from 'vitest'
import { schemaFor } from './command-schema-builder.js'

describe('runtime contract command schema builder', () => {
  it('keeps command argument and result validators paired', () => {
    const schema = schemaFor<'close_document'>(
      (value): value is { docId: string } =>
        typeof value === 'object' &&
        value !== null &&
        typeof (value as { docId?: unknown }).docId === 'string',
      (value): value is void => value === undefined
    )

    expect(schema.args({ docId: 'doc-1' })).toBe(true)
    expect(schema.args({ docId: 1 })).toBe(false)
    expect(schema.result(undefined)).toBe(true)
    expect(schema.result(null)).toBe(false)
  })
})
