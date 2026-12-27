import { describe, expect, it } from 'vitest'
import { REGISTERED_LOCALE_CODES } from '../contracts/locales.js'
import { getLocaleCatalogImporter } from './catalog-loaders.js'
import { packCatalog, unpackCatalog } from './catalog-codec.js'

describe('bundled translations', () => {
  it.each(REGISTERED_LOCALE_CODES)('preserves every entry and placeholder in %s', async code => {
    const source = (await getLocaleCatalogImporter(code)()).default as Record<string, unknown>
    const packed = packCatalog(source)
    expect(unpackCatalog(packed)).toEqual(source)
    expect(() => unpackCatalog({ ...packed, values: packed.values.slice(1) })).toThrow(
      'Invalid translation count'
    )
  })

  it('refuses missing or non-text entries before bundling', () => {
    expect(() => packCatalog({})).toThrow('Missing translation')
    expect(() => packCatalog({ accessibility: { annotationTools: 42 } })).toThrow(
      'Invalid translation'
    )
  })
})
