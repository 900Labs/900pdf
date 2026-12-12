import type { Annotation } from '$lib/api/annotations/index.js'
import type {
  FlattenPdfRequest,
  PdfBatesNumberingOptions,
  PdfFlattenAnnotation,
  PdfFlattenAnnotationType,
  PdfFlattenPlacement,
  PdfHeaderFooterOptions,
} from '$lib/api/pdf/index.js'
import { decodeSignatureAnnotationContent } from './signature-content.js'

export type FlattenAnnotationScope = 'all' | 'selected' | 'none'

export interface BuildFlattenRequestOptions {
  docId: string
  outputPath: string
  annotations: readonly Annotation[]
  annotationScope: FlattenAnnotationScope
  selectedAnnotationId: string | null
  headerFooter: PdfHeaderFooterOptions | null
  bates: PdfBatesNumberingOptions | null
}

const FLATTENABLE_ANNOTATION_TYPES = new Set<PdfFlattenAnnotationType>([
  'Highlight',
  'Underline',
  'Strikethrough',
  'FreehandDraw',
  'TextNote',
  'Rectangle',
  'Circle',
  'Arrow',
  'Stamp',
])

function isFlattenableAnnotationType(
  annotationType: Annotation['annotationType']
): annotationType is PdfFlattenAnnotationType {
  return FLATTENABLE_ANNOTATION_TYPES.has(annotationType as PdfFlattenAnnotationType)
}

function signaturePayloadToPlacement(annotation: Annotation): PdfFlattenPlacement | null {
  const payload = decodeSignatureAnnotationContent(annotation.content)
  if (!payload) return null

  const isImage = payload.mode === 'image'
  const kind =
    payload.kind === 'signature'
      ? isImage
        ? 'signatureImage'
        : 'signatureText'
      : payload.kind === 'initials'
        ? isImage
          ? 'initialsImage'
          : 'initialsText'
        : payload.kind

  return {
    id: annotation.id,
    pageIndex: annotation.pageIndex,
    kind,
    bounds: annotation.bounds,
    text: isImage ? null : payload.value,
    imageData: isImage ? payload.value : null,
    color: annotation.color,
    opacity: payload.opacity,
  }
}

function annotationShouldFlatten(
  annotation: Annotation,
  scope: FlattenAnnotationScope,
  selectedAnnotationId: string | null
): boolean {
  if (scope === 'none') return false
  if (scope === 'selected') return annotation.id === selectedAnnotationId
  return true
}

function annotationToFlattenAnnotation(annotation: Annotation): PdfFlattenAnnotation | null {
  if (!isFlattenableAnnotationType(annotation.annotationType)) return null
  return {
    id: annotation.id,
    pageIndex: annotation.pageIndex,
    annotationType: annotation.annotationType,
    color: annotation.color,
    content: annotation.content,
    bounds: annotation.bounds,
    ...(annotation.stroke ? { stroke: annotation.stroke } : {}),
  }
}

export function buildFlattenPdfRequest(options: BuildFlattenRequestOptions): FlattenPdfRequest {
  const placements: PdfFlattenPlacement[] = []
  const annotations: PdfFlattenAnnotation[] = []

  for (const annotation of options.annotations) {
    const placement = signaturePayloadToPlacement(annotation)
    if (placement) {
      placements.push(placement)
      continue
    }

    if (
      !annotationShouldFlatten(annotation, options.annotationScope, options.selectedAnnotationId)
    ) {
      continue
    }
    const flattenAnnotation = annotationToFlattenAnnotation(annotation)
    if (flattenAnnotation) {
      annotations.push(flattenAnnotation)
    }
  }

  return {
    docId: options.docId,
    placements,
    annotations,
    headerFooter: options.headerFooter,
    bates: options.bates,
    outputPath: options.outputPath,
  }
}
