import { vi } from 'vitest'

type HarnessOptions = {
  derived?: boolean
}

type DerivedFn = (<T>(value: T) => T) & {
  by: <T>(compute: () => T) => T
}

export function resetModulesWithSvelteGlobals(options: HarnessOptions = {}): void {
  vi.resetModules()
  vi.stubGlobal('$state', <T>(value: T) => value)
  if (options.derived) {
    const derived = (<T>(value: T) => value) as DerivedFn
    derived.by = <T>(compute: () => T) => {
      const next = compute()
      return next
    }
    vi.stubGlobal('$derived', derived)
  }
}

export function stubDocumentLanguage(lang = 'en', dir: 'ltr' | 'rtl' = 'ltr'): void {
  vi.stubGlobal('document', {
    documentElement: { dir, lang },
  })
}

export function clearStubbedGlobals(): void {
  vi.unstubAllGlobals()
}
