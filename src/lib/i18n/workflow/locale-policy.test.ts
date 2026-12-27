import { afterEach, describe, expect, it, vi } from 'vitest'
import { detectInitialLocale, resolveLocaleRequest } from './locale-policy.js'

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('i18n locale policy', () => {
  it('detects supported browser locale codes', () => {
    vi.stubGlobal('navigator', { languages: ['es-MX', 'fr-FR'] })

    expect(detectInitialLocale()).toBe('es')
  })

  it('resolves a Swedish regional browser language to the UI locale', () => {
    vi.stubGlobal('navigator', { languages: ['sv-SE', 'en-GB'] })
    expect(detectInitialLocale()).toBe('sv')
    expect(resolveLocaleRequest('sv')).toEqual({ resolvedCode: 'sv', warning: null })
  })

  it('falls back to English when browser locales are unsupported', () => {
    vi.stubGlobal('navigator', { languages: ['xx-YY'] })

    expect(detectInitialLocale()).toBe('en')
  })

  it('resolves unsupported locale requests with warning', () => {
    const resolution = resolveLocaleRequest('xx')

    expect(resolution.resolvedCode).toBe('en')
    expect(resolution.warning).toContain('not supported')
  })

  it('accepts registered locale requests without warning', () => {
    const resolution = resolveLocaleRequest('fr')

    expect(resolution.resolvedCode).toBe('fr')
    expect(resolution.warning).toBeNull()
  })
})
