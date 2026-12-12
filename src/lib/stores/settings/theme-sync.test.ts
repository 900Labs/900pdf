import { afterEach, describe, expect, it, vi } from 'vitest'
import {
  applyThemeToDocument,
  attachSystemThemeListener,
  detachSystemThemeListener,
  resolveEffectiveTheme,
} from './theme-sync.js'

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('stores/settings/theme-sync', () => {
  it('resolves effective theme from app preference and system preference', () => {
    expect(resolveEffectiveTheme('light', true)).toBe('light')
    expect(resolveEffectiveTheme('dark', false)).toBe('dark')
    expect(resolveEffectiveTheme('system', true)).toBe('dark')
    expect(resolveEffectiveTheme('system', false)).toBe('light')
  })

  it('applies theme attributes to document when available', () => {
    const setAttribute = vi.fn()
    vi.stubGlobal('document', {
      documentElement: {
        setAttribute,
      },
    })

    applyThemeToDocument('system', true)

    expect(setAttribute).toHaveBeenNthCalledWith(1, 'data-theme', 'dark')
    expect(setAttribute).toHaveBeenNthCalledWith(2, 'data-theme-preference', 'system')
  })

  it('attaches and detaches system theme listener', () => {
    const addEventListener = vi.fn()
    const removeEventListener = vi.fn()
    const media = { addEventListener, removeEventListener } as unknown as MediaQueryList
    const matchMedia = vi.fn(() => media)
    vi.stubGlobal('window', { matchMedia })

    const onChange = vi.fn()
    const handle = attachSystemThemeListener(onChange)

    expect(matchMedia).toHaveBeenCalledWith('(prefers-color-scheme: dark)')
    expect(addEventListener).toHaveBeenCalledWith('change', expect.any(Function))
    expect(handle).not.toBeNull()

    if (handle) {
      const listener = addEventListener.mock.calls[0][1] as (event: MediaQueryListEvent) => void
      listener({ matches: true } as MediaQueryListEvent)
      expect(onChange).toHaveBeenCalledWith(true)
    }

    detachSystemThemeListener(handle)
    expect(removeEventListener).toHaveBeenCalledWith('change', expect.any(Function))
  })
})
