import { describe, expect, it } from 'vitest'
import { generateId } from './id.js'

describe('id utilities', () => {
  it('generates a non-empty identifier', () => {
    const value = generateId()
    expect(typeof value).toBe('string')
    expect(value.length).toBeGreaterThan(0)
  })
})
