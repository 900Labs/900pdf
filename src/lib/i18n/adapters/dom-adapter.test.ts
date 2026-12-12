import { afterEach, describe, expect, it, vi } from 'vitest'
import { syncDocumentLanguage } from './dom-adapter.js'

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('i18n dom adapter', () => {
  it('is a no-op when document is unavailable', () => {
    expect(() => syncDocumentLanguage('en')).not.toThrow()
  })

  it('applies rtl metadata for rtl locales', () => {
    vi.stubGlobal('document', {
      documentElement: { dir: 'ltr', lang: 'en' },
    })

    syncDocumentLanguage('ar')

    expect(document.documentElement.lang).toBe('ar')
    expect(document.documentElement.dir).toBe('rtl')
  })

  it('falls back to ltr direction for unknown locale metadata', () => {
    vi.stubGlobal('document', {
      documentElement: { dir: 'rtl', lang: 'ar' },
    })

    syncDocumentLanguage('xx')

    expect(document.documentElement.lang).toBe('xx')
    expect(document.documentElement.dir).toBe('ltr')
  })
})
