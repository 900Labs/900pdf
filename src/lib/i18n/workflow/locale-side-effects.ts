import { syncDocumentLanguage } from '../adapters/dom-adapter.js'
import type { RegisteredLocaleCode } from '../contracts/locales.js'

export function syncLocaleSideEffects(localeCode: RegisteredLocaleCode): void {
  syncDocumentLanguage(localeCode)
}
