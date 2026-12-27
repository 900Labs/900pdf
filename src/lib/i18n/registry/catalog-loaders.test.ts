import { describe, expect, it } from 'vitest'
import { getLocaleCatalogImporter } from './catalog-loaders.js'

describe('i18n catalog loaders', () => {
  it('returns stable importer functions for registered locales', () => {
    expect(getLocaleCatalogImporter('en')).toBeTypeOf('function')
    expect(getLocaleCatalogImporter('fr')).toBeTypeOf('function')
    expect(getLocaleCatalogImporter('en')).toBe(getLocaleCatalogImporter('en'))
  })

  it.each(['en', 'sv'] as const)('loads %s through the importer map', async code => {
    const importer = getLocaleCatalogImporter(code)
    const module = (await importer()) as {
      default: {
        toolbar: {
          open: string
        }
      }
    }

    expect(module.default).toBeTypeOf('object')
    expect(module.default.toolbar).toBeTypeOf('object')
    expect(module.default.toolbar.open).toBeTypeOf('string')
  })
})
