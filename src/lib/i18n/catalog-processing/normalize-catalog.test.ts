import { describe, expect, it } from 'vitest'
import { normalizeLocaleCatalog } from './normalize-catalog.js'

describe('catalog normalization', () => {
  it('normalizes canonical and legacy keys into canonical catalog entries', () => {
    const result = normalizeLocaleCatalog({
      toolbar: {
        open: 'Open',
      },
      viewer: {
        no_document: 'No document',
      },
    })

    expect(result.catalog['toolbar.open']).toBe('Open')
    expect(result.catalog['viewer.noDocument']).toBe('No document')
    expect(result.diagnostics.acceptedEntries).toBe(2)
    expect(result.diagnostics.droppedEntries).toBe(0)
  })

  it('reports unknown keys, alias collisions, and non-string leaves', () => {
    const result = normalizeLocaleCatalog({
      toolbar: {
        zoomLevel: 'Zoom level',
        zoom_level: 'Legacy zoom level',
      },
      invalid: {
        nested: 42,
      },
      unknown_area: {
        thing: 'ignored',
      },
    })

    expect(result.catalog['toolbar.zoomLevel']).toBe('Zoom level')
    expect(result.diagnostics.aliasCollisions).toBeGreaterThan(0)
    expect(result.diagnostics.unknownKeys).toBeGreaterThan(0)
    expect(result.diagnostics.nonStringLeaves).toBeGreaterThan(0)
    expect(result.diagnostics.droppedEntries).toBeGreaterThan(0)
  })
})
