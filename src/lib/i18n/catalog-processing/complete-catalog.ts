import { TRANSLATION_KEYS, type CanonicalTranslationKey } from '../contracts/schema.js'
import type { CompleteTranslationCatalog, PartialTranslationCatalog } from '../contracts/types.js'

function createCompleteCatalog(seed?: PartialTranslationCatalog): CompleteTranslationCatalog {
  const complete = {} as Record<CanonicalTranslationKey, string>

  for (const key of TRANSLATION_KEYS) {
    complete[key] = seed?.[key] ?? key
  }

  return Object.freeze(complete)
}

export function createEmptyCompleteCatalog(): CompleteTranslationCatalog {
  return createCompleteCatalog()
}

export function ensureCompleteCatalog(
  catalog: PartialTranslationCatalog
): CompleteTranslationCatalog {
  return createCompleteCatalog(catalog)
}
