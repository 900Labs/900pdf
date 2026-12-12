import { describe, expect, it } from 'vitest'
import { getTextHighlightBounds } from './highlight-geometry.js'
import type { PageTextLayer } from '$lib/api/pdf/index.js'

function textLayer(spans: PageTextLayer['spans']): PageTextLayer {
  return { pageIndex: 0, spans }
}

describe('highlight geometry', () => {
  it('uses text span bounds instead of the raw drag rectangle', () => {
    const bounds = getTextHighlightBounds(
      textLayer([
        { text: 'Hello', bounds: { x: 50, y: 700, width: 40, height: 12 } },
        { text: 'world', bounds: { x: 95, y: 700, width: 45, height: 12 } },
      ]),
      { x: 40, y: 690, width: 160, height: 40 }
    )

    expect(bounds).toEqual([{ x: 50, y: 700, width: 90, height: 12 }])
  })

  it('returns separate line bounds for multi-line text selections', () => {
    const bounds = getTextHighlightBounds(
      textLayer([
        { text: 'Line one', bounds: { x: 72, y: 710, width: 120, height: 13 } },
        { text: 'Line two', bounds: { x: 72, y: 692, width: 104, height: 13 } },
        { text: 'Line three', bounds: { x: 72, y: 674, width: 140, height: 13 } },
      ]),
      { x: 60, y: 686, width: 180, height: 44 }
    )

    expect(bounds).toEqual([
      { x: 72, y: 710, width: 120, height: 13 },
      { x: 72, y: 692, width: 104, height: 13 },
    ])
  })

  it('returns no text bounds when the drag does not cross text', () => {
    const bounds = getTextHighlightBounds(
      textLayer([{ text: 'Outside', bounds: { x: 72, y: 710, width: 120, height: 13 } }]),
      { x: 240, y: 400, width: 80, height: 30 }
    )

    expect(bounds).toEqual([])
  })
})

it.each([90, 270] as const)('groups rotated text by column at %i degrees', rotation => {
  const layer = textLayer([
    { text: 'a', bounds: { x: 400, y: 460, width: 10, height: 12 } },
    { text: 'b', bounds: { x: 400, y: 445, width: 10, height: 12 } },
    { text: 'c', bounds: { x: 370, y: 460, width: 10, height: 12 } },
  ])
  const bounds = getTextHighlightBounds(
    { ...layer, rotation },
    { x: 350, y: 440, width: 80, height: 40 }
  )
  const expected = [
    { x: 400, y: 445, width: 10, height: 27 },
    { x: 370, y: 460, width: 10, height: 12 },
  ]
  expect(bounds).toEqual(rotation === 90 ? expected : expected.reverse())
})
