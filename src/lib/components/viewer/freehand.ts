import type { AnnotationBounds, StrokePoint } from '$lib/api/contracts/commands/annotations.js'

export function freehandBounds(points: readonly StrokePoint[]): AnnotationBounds {
  const xs = points.map(point => point.x)
  const ys = points.map(point => point.y)
  const x = Math.min(...xs)
  const y = Math.min(...ys)
  return { x, y, width: Math.max(1, Math.max(...xs) - x), height: Math.max(1, Math.max(...ys) - y) }
}

export function transformStroke(
  points: readonly StrokePoint[],
  source: AnnotationBounds,
  target: AnnotationBounds
): StrokePoint[] {
  return points.map(point => ({
    x: target.x + (source.width ? ((point.x - source.x) * target.width) / source.width : 0),
    y: target.y + (source.height ? ((point.y - source.y) * target.height) / source.height : 0),
  }))
}
