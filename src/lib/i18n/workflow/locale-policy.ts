import { isRegisteredLocaleCode, type RegisteredLocaleCode } from '../contracts/locales.js'

export interface LocaleResolution {
  readonly resolvedCode: RegisteredLocaleCode
  readonly warning: string | null
}

export function detectInitialLocale(): RegisteredLocaleCode {
  if (typeof navigator !== 'undefined') {
    for (const lang of navigator.languages ?? [navigator.language]) {
      const code = lang.split('-')[0].toLowerCase()
      if (isRegisteredLocaleCode(code)) {
        return code
      }
    }
  }

  return 'en'
}

export function resolveLocaleRequest(requestedCode: string): LocaleResolution {
  if (isRegisteredLocaleCode(requestedCode)) {
    return { resolvedCode: requestedCode, warning: null }
  }

  if (requestedCode === 'en') {
    return { resolvedCode: 'en', warning: null }
  }

  return {
    resolvedCode: 'en',
    warning: `Locale "${requestedCode}" is not supported. Falling back to English.`,
  }
}
