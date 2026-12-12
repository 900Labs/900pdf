import type { AnnotationBounds } from '$lib/api/annotations/index.js'
import type { PageTextLayer, TextBounds } from '$lib/api/pdf/index.js'

type LineGroup = {
  spans: TextBounds[]
  center: number
  thickness: number
}

function rectIntersection(a: AnnotationBounds, b: TextBounds): AnnotationBounds | null {
  const x1 = Math.max(a.x, b.x)
  const y1 = Math.max(a.y, b.y)
  const x2 = Math.min(a.x + a.width, b.x + b.width)
  const y2 = Math.min(a.y + a.height, b.y + b.height)

  if (x2 <= x1 || y2 <= y1) return null
  return { x: x1, y: y1, width: x2 - x1, height: y2 - y1 }
}

function hasMeaningfulOverlap(
  selection: AnnotationBounds,
  span: TextBounds,
  sideways: boolean
): boolean {
  const intersection = rectIntersection(selection, span)
  if (!intersection) return false

  const verticalOverlap = intersection.height / Math.max(span.height, 1)
  const horizontalOverlap = intersection.width / Math.max(span.width, 1)
  return sideways
    ? horizontalOverlap >= 0.25 && verticalOverlap >= 0.05
    : verticalOverlap >= 0.25 && horizontalOverlap >= 0.05
}

function addSpanToLine(lines: LineGroup[], span: TextBounds, sideways: boolean): void {
  const thickness = sideways ? span.width : span.height
  const spanCenter = (sideways ? span.x : span.y) + thickness / 2
  const existingLine = lines.find(line => {
    const tolerance = Math.max(2, Math.max(line.thickness, thickness) * 0.55)
    return Math.abs(line.center - spanCenter) <= tolerance
  })

  if (existingLine) {
    existingLine.spans.push(span)
    const count = existingLine.spans.length
    existingLine.center = (existingLine.center * (count - 1) + spanCenter) / count
    existingLine.thickness = Math.max(existingLine.thickness, thickness)
    return
  }

  lines.push({
    spans: [span],
    center: spanCenter,
    thickness,
  })
}

function mergeLineBounds(spans: TextBounds[]): AnnotationBounds {
  const x1 = Math.min(...spans.map(span => span.x))
  const y1 = Math.min(...spans.map(span => span.y))
  const x2 = Math.max(...spans.map(span => span.x + span.width))
  const y2 = Math.max(...spans.map(span => span.y + span.height))

  return {
    x: x1,
    y: y1,
    width: x2 - x1,
    height: y2 - y1,
  }
}

export function getTextHighlightBounds(
  textLayer: PageTextLayer | null,
  selectionBounds: AnnotationBounds
): AnnotationBounds[] {
  if (!textLayer) return []

  const rotation = textLayer.rotation ?? 0
  const sideways = rotation === 90 || rotation === 270
  const lines: LineGroup[] = []
  for (const span of textLayer.spans) {
    if (span.text.trim().length === 0) continue
    if (!hasMeaningfulOverlap(selectionBounds, span.bounds, sideways)) continue
    addSpanToLine(lines, span.bounds, sideways)
  }

  return lines
    .sort((a, b) => (rotation >= 180 ? a.center - b.center : b.center - a.center))
    .map(line => mergeLineBounds(line.spans))
    .filter(bounds => bounds.width > 0 && bounds.height > 0)
}
