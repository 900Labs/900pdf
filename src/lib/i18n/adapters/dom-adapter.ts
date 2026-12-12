import { getLocaleInfo } from '../contracts/locales.js'

export function syncDocumentLanguage(localeCode: string): void {
  if (typeof document === 'undefined') {
    return
  }

  const info = getLocaleInfo(localeCode)
  document.documentElement.dir = info?.direction ?? 'ltr'
  document.documentElement.lang = localeCode
}
