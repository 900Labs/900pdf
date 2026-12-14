import { TRANSLATION_KEYS, type CanonicalTranslationKey } from './schema.js'

export const TRANSLATION_KEY_CONVENTION = 'dot-delimited camelCase segments' as const

export type TranslationKey = CanonicalTranslationKey
export type LegacyTranslationKey = `${string}_${string}` | `${string}-${string}`
export type IngressTranslationKey = TranslationKey | LegacyTranslationKey
export type RuntimeTranslationKey = TranslationKey

const translationKeySet: ReadonlySet<TranslationKey> = new Set(TRANSLATION_KEYS)

function lowerFirst(value: string): string {
  return value.length === 0 ? value : value.charAt(0).toLowerCase() + value.slice(1)
}

function upperFirst(value: string): string {
  return value.length === 0 ? value : value.charAt(0).toUpperCase() + value.slice(1)
}

function normalizeSegment(segment: string): string {
  const parts = segment.split(/[_-]+/).filter(Boolean)

  if (parts.length === 0) {
    return segment
  }

  return [lowerFirst(parts[0]), ...parts.slice(1).map(part => upperFirst(part))].join('')
}

function toSnakeSegment(segment: string): string {
  return segment.replace(/[A-Z]/g, char => `_${char.toLowerCase()}`)
}

function buildLegacyAliasMap(): Readonly<Record<string, TranslationKey>> {
  const aliases: Record<string, TranslationKey> = {}

  for (const canonical of TRANSLATION_KEYS) {
    const legacy = canonical
      .split('.')
      .map(segment => toSnakeSegment(segment))
      .join('.')

    if (legacy !== canonical) {
      aliases[legacy] = canonical
    }
  }

  return Object.freeze(aliases)
}

export const TRANSLATION_KEY_ALIASES = buildLegacyAliasMap()

export function isTranslationKey(value: string): value is TranslationKey {
  return translationKeySet.has(value as TranslationKey)
}

export function normalizeIngressTranslationKey(key: string): TranslationKey | null {
  // An exact catalog key can end in a language tag such as pt-BR. Treat
  // hyphens as legacy separators only when the full key is unknown.
  if (isTranslationKey(key)) return key

  const aliased = TRANSLATION_KEY_ALIASES[key]
  if (aliased !== undefined) {
    return aliased
  }

  const normalized = key
    .split('.')
    .map(segment => normalizeSegment(segment))
    .join('.')

  if (isTranslationKey(normalized)) {
    return normalized
  }

  const normalizedAlias = TRANSLATION_KEY_ALIASES[normalized]
  if (normalizedAlias !== undefined) {
    return normalizedAlias
  }

  return null
}

export const TRANSLATION_KEY_MIGRATION_BOUNDARY = Object.freeze({
  canonicalConvention: TRANSLATION_KEY_CONVENTION,
  acceptedLegacyConventions: Object.freeze(['snake_case segments', 'kebab-case segments']),
  acceptedAt: 'catalog ingress only',
  aliases: TRANSLATION_KEY_ALIASES,
})

export type { CanonicalTranslationKey }
export { TRANSLATION_KEYS }
