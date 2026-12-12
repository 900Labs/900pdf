import type { AppSettings } from '../../domain/settings/contracts.js'

export function resolveEffectiveTheme(
  theme: AppSettings['theme'],
  systemPrefersDark: boolean
): 'light' | 'dark' {
  return theme === 'system' ? (systemPrefersDark ? 'dark' : 'light') : theme
}

export function applyThemeToDocument(
  theme: AppSettings['theme'],
  systemPrefersDark: boolean
): void {
  if (typeof document === 'undefined') {
    return
  }

  document.documentElement.setAttribute(
    'data-theme',
    resolveEffectiveTheme(theme, systemPrefersDark)
  )
  document.documentElement.setAttribute('data-theme-preference', theme)
}

export function attachSystemThemeListener(onChange: (prefersDark: boolean) => void): {
  readonly media: MediaQueryList
  readonly listener: (event: MediaQueryListEvent) => void
} | null {
  if (typeof window === 'undefined') {
    return null
  }

  const media = window.matchMedia('(prefers-color-scheme: dark)')
  const listener = (event: MediaQueryListEvent) => onChange(event.matches)
  media.addEventListener('change', listener)
  return { media, listener }
}

export function detachSystemThemeListener(
  handle: {
    readonly media: MediaQueryList
    readonly listener: (event: MediaQueryListEvent) => void
  } | null
): void {
  if (handle == null) {
    return
  }
  handle.media.removeEventListener('change', handle.listener)
}
