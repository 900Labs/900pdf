import { describe, expect, it } from 'vitest'
import { freehandBounds, transformStroke } from './freehand.js'
import { isAnnotationInput } from '$lib/api/core/runtime-contracts/validation/shared/domain-validators.js'

describe('freehand geometry', () => {
  it('keeps loop extents even when endpoints coincide and transforms all points', () => {
    const points = [
      { x: 10, y: 20 },
      { x: 50, y: 40 },
      { x: 10, y: 20 },
    ]
    const bounds = freehandBounds(points)
    expect(bounds).toEqual({ x: 10, y: 20, width: 40, height: 20 })
    expect(transformStroke(points, bounds, { x: 20, y: 40, width: 80, height: 40 })).toEqual([
      { x: 20, y: 40 },
      { x: 100, y: 80 },
      { x: 20, y: 40 },
    ])
  })
  it('passes runtime validation without a text content field', () => {
    const stroke = [
      { x: 2, y: 3 },
      { x: 6, y: 3 },
    ]
    expect(
      isAnnotationInput({
        pageIndex: 0,
        annotationType: 'FreehandDraw',
        color: '#000000',
        bounds: freehandBounds(stroke),
        stroke,
      })
    ).toBe(true)
  })
  it('keeps degenerate horizontal strokes and points exportable', () => {
    expect(
      freehandBounds([
        { x: 2, y: 3 },
        { x: 6, y: 3 },
      ])
    ).toEqual({ x: 2, y: 3, width: 4, height: 1 })
    expect(
      freehandBounds([
        { x: 2, y: 3 },
        { x: 2, y: 3 },
      ])
    ).toEqual({ x: 2, y: 3, width: 1, height: 1 })
  })
})
