import { describe, expect, it } from 'vitest'
import type { Annotation } from '$lib/api/annotations/index.js'
import { buildFlattenPdfRequest } from './flattening.js'
import { encodeSignatureAnnotationContent } from './signature-content.js'

function annotation(overrides: Partial<Annotation>): Annotation {
  return {
    id: 'ann-1',
    docId: 'doc-1',
    pageIndex: 0,
    annotationType: 'Stamp',
    status: 'open',
    color: '#111111',
    content: 'Approved',
    bounds: { x: 10, y: 20, width: 100, height: 40 },
    replies: [],
    createdAt: '2026-07-02T12:00:00Z',
    updatedAt: '2026-07-02T12:00:00Z',
    ...overrides,
  }
}

describe('flattening request builder', () => {
  it('maps encoded image signatures to native placements', () => {
    const request = buildFlattenPdfRequest({
      docId: 'doc-1',
      outputPath: '/tmp/signed.pdf',
      annotations: [
        annotation({
          id: 'sig-1',
          content: encodeSignatureAnnotationContent({
            kind: 'signature',
            mode: 'image',
            label: 'Sam signature',
            value: 'data:image/png;base64,abc123',
            opacity: null,
          }),
        }),
      ],
      annotationScope: 'none',
      selectedAnnotationId: null,
      headerFooter: null,
      bates: null,
    })

    expect(request.placements).toEqual([
      expect.objectContaining({
        id: 'sig-1',
        kind: 'signatureImage',
        imageData: 'data:image/png;base64,abc123',
        text: null,
      }),
    ])
    expect(request.annotations).toEqual([])
  })

  it('honors selected-only annotation flattening without dropping signature placements', () => {
    const request = buildFlattenPdfRequest({
      docId: 'doc-1',
      outputPath: '/tmp/signed.pdf',
      annotations: [
        annotation({
          id: 'sig-1',
          content: encodeSignatureAnnotationContent({
            kind: 'initials',
            mode: 'text',
            label: 'Initials',
            value: 'SU',
            opacity: null,
          }),
        }),
        annotation({ id: 'note-1', annotationType: 'TextNote', content: 'Review this' }),
        annotation({ id: 'note-2', annotationType: 'Rectangle', content: null }),
      ],
      annotationScope: 'selected',
      selectedAnnotationId: 'note-2',
      headerFooter: null,
      bates: null,
    })

    expect(request.placements.map(placement => placement.id)).toEqual(['sig-1'])
    expect(request.annotations.map(flattenAnnotation => flattenAnnotation.id)).toEqual(['note-2'])
  })
})
