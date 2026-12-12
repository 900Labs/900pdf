import { describe, expect, it } from 'vitest'
import { TRANSLATION_KEY_CONVENTION } from './contracts/keys.js'

describe('i18n key contract', () => {
  it('documents the canonical translation key naming convention', () => {
    expect(TRANSLATION_KEY_CONVENTION).toBe('dot-delimited camelCase segments')
  })
})
