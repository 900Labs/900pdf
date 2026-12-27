import { TRANSLATION_KEYS } from '../contracts/schema.js'

// Bundled languages share the application's existing key list. The original
// nested object is restored only when the user loads this language.
type Catalog = Record<string, unknown>
export interface PackedCatalog {
  meta: unknown
  values: string[]
}

export function packCatalog(source: Catalog): PackedCatalog {
  const values = TRANSLATION_KEYS.map(key => {
    let value: unknown = source
    for (const part of key.split('.')) {
      if (
        !value ||
        typeof value !== 'object' ||
        !Object.prototype.hasOwnProperty.call(value, part)
      ) {
        throw new Error(`Missing translation for ${key}`)
      }
      value = (value as Catalog)[part]
    }
    if (typeof value !== 'string') throw new Error(`Invalid translation for ${key}`)
    return value
  })
  return { meta: source._meta, values }
}

export function unpackCatalog({ meta, values }: PackedCatalog): Catalog {
  if (values.length !== TRANSLATION_KEYS.length) throw new Error('Invalid translation count')
  const result: Catalog = { _meta: meta }
  TRANSLATION_KEYS.forEach((key, index) => {
    const parts = key.split('.')
    const leaf = parts.pop()!
    let node = result
    for (const part of parts) {
      node[part] ??= {}
      node = node[part] as Catalog
    }
    node[leaf] = values[index]
  })
  return result
}
