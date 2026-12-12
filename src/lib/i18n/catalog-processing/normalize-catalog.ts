import { normalizeIngressTranslationKey, type TranslationKey } from '../contracts/keys.js'
import type { PartialTranslationCatalog } from '../contracts/types.js'

export type CatalogNormalizationIssueKind = 'non_string_leaf' | 'unknown_key' | 'alias_collision'

export interface CatalogNormalizationIssue {
  readonly kind: CatalogNormalizationIssueKind
  readonly path: string
  readonly canonicalKey: string | null
  readonly dropped: boolean
  readonly message: string
}

export interface CatalogNormalizationDiagnostics {
  readonly acceptedEntries: number
  readonly droppedEntries: number
  readonly unknownKeys: number
  readonly aliasCollisions: number
  readonly nonStringLeaves: number
  readonly issues: readonly CatalogNormalizationIssue[]
}

export interface CatalogNormalizationResult {
  readonly catalog: PartialTranslationCatalog
  readonly diagnostics: CatalogNormalizationDiagnostics
}

const EMPTY_DIAGNOSTICS: CatalogNormalizationDiagnostics = Object.freeze({
  acceptedEntries: 0,
  droppedEntries: 0,
  unknownKeys: 0,
  aliasCollisions: 0,
  nonStringLeaves: 0,
  issues: Object.freeze([]),
})

function isObjectRecord(value: unknown): value is Record<string, unknown> {
  return value != null && typeof value === 'object' && !Array.isArray(value)
}

export function createEmptyCatalogDiagnostics(): CatalogNormalizationDiagnostics {
  return EMPTY_DIAGNOSTICS
}

export function normalizeLocaleCatalog(value: unknown): CatalogNormalizationResult {
  if (!isObjectRecord(value)) {
    return {
      catalog: Object.freeze({}),
      diagnostics: EMPTY_DIAGNOSTICS,
    }
  }

  const flattened = new Map<string, string>()
  const issues: CatalogNormalizationIssue[] = []

  const walk = (node: unknown, prefix = ''): void => {
    if (!isObjectRecord(node)) {
      issues.push({
        kind: 'non_string_leaf',
        path: prefix,
        canonicalKey: null,
        dropped: true,
        message: `Non-object leaf encountered at "${prefix}".`,
      })
      return
    }

    for (const [key, child] of Object.entries(node)) {
      if (key === '_meta') {
        continue
      }

      const nextPath = prefix ? `${prefix}.${key}` : key
      if (typeof child === 'string') {
        flattened.set(nextPath, child)
        continue
      }

      if (isObjectRecord(child)) {
        walk(child, nextPath)
        continue
      }

      issues.push({
        kind: 'non_string_leaf',
        path: nextPath,
        canonicalKey: null,
        dropped: true,
        message: `Non-string value dropped at "${nextPath}".`,
      })
    }
  }

  walk(value)

  const catalog: Partial<Record<TranslationKey, string>> = {}
  const canonicalSources = new Map<TranslationKey, string>()

  for (const [rawKey, text] of flattened) {
    const canonicalKey = normalizeIngressTranslationKey(rawKey)

    if (canonicalKey == null) {
      issues.push({
        kind: 'unknown_key',
        path: rawKey,
        canonicalKey: null,
        dropped: true,
        message: `Unknown translation key "${rawKey}" dropped during normalization.`,
      })
      continue
    }

    const existing = canonicalSources.get(canonicalKey)
    if (existing !== undefined && existing !== rawKey) {
      issues.push({
        kind: 'alias_collision',
        path: rawKey,
        canonicalKey,
        dropped: true,
        message: `Alias collision for canonical key "${canonicalKey}" between "${existing}" and "${rawKey}".`,
      })
      continue
    }

    catalog[canonicalKey] = text
    canonicalSources.set(canonicalKey, rawKey)
  }

  const diagnostics: CatalogNormalizationDiagnostics = Object.freeze({
    acceptedEntries: Object.keys(catalog).length,
    droppedEntries: issues.length,
    unknownKeys: issues.filter(issue => issue.kind === 'unknown_key').length,
    aliasCollisions: issues.filter(issue => issue.kind === 'alias_collision').length,
    nonStringLeaves: issues.filter(issue => issue.kind === 'non_string_leaf').length,
    issues: Object.freeze(issues),
  })

  return {
    catalog: Object.freeze(catalog),
    diagnostics,
  }
}
