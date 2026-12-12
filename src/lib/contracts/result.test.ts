import { describe, expect, it } from 'vitest'
import { err, ok } from './result.js'

describe('contracts/result', () => {
  it('builds successful result values', () => {
    expect(ok(42)).toEqual({
      ok: true,
      value: 42,
    })
  })

  it('builds error result values', () => {
    expect(err('boom')).toEqual({
      ok: false,
      error: 'boom',
    })
  })
})
