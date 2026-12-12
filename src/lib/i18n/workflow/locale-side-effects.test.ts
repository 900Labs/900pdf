import { afterEach, describe, expect, it, vi } from 'vitest'
import { syncLocaleSideEffects } from './locale-side-effects.js'

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('i18n locale side effects', () => {
  it('synchronizes document language metadata', () => {
    vi.stubGlobal('document', {
      documentElement: { dir: 'ltr', lang: 'en' },
    })

    syncLocaleSideEffects('ar')

    expect(document.documentElement.lang).toBe('ar')
    expect(document.documentElement.dir).toBe('rtl')
  })
})
