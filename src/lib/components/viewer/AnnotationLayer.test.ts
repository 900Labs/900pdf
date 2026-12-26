// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest'
import { mount, unmount } from 'svelte'
import type { Annotation } from '$lib/api/annotations/index.js'
import {
  textToSignaturePayload,
  encodeSignatureAnnotationContent,
} from '$lib/signatures/signature-content.js'
import AnnotationLayer from './AnnotationLayer.svelte'

vi.mock('$lib/stores/app.js', () => ({ annotationStore: { selectedId: null } }))
vi.mock('$lib/stores/annotations/annotationToolStore.js', () => ({
  annotationToolStore: { activeTool: 'select' },
  isContinuousAnnotationTool: () => false,
  TOOL_TO_ANNOTATION_TYPE: {},
}))

const annotation = (
  id: string,
  type: Annotation['annotationType'],
  content: string | null
): Annotation => ({
  id,
  docId: 'doc-1',
  pageIndex: 0,
  annotationType: type,
  status: 'open',
  color: '#111111',
  content,
  bounds: { x: 20, y: 30, width: 100, height: 40 },
  replies: [],
  createdAt: '2026-01-01T00:00:00Z',
  updatedAt: '2026-01-01T00:00:00Z',
  ...(type === 'FreehandDraw'
    ? {
        stroke: [
          { x: 20, y: 30 },
          { x: 120, y: 70 },
        ],
      }
    : {}),
})
const overlay = (kind: 'signature' | 'initials' | 'stamp' | 'watermark') =>
  annotation(
    kind,
    'Stamp',
    encodeSignatureAnnotationContent(textToSignaturePayload({ kind, label: kind, value: kind }))
  )

let component: ReturnType<typeof mount> | undefined
afterEach(async () => {
  if (component) await unmount(component)
  component = undefined
  document.body.innerHTML = ''
})

describe('displayed page overlays', () => {
  it('fits a watermark on a narrow page and honors explicit opacity', () => {
    const watermark = annotation(
      'watermark',
      'Stamp',
      encodeSignatureAnnotationContent({
        kind: 'watermark',
        mode: 'text',
        label: 'Confidential',
        value: 'Confidential',
        opacity: 0.25,
      })
    )
    watermark.bounds = { x: 2, y: 30, width: 24, height: 40 }
    component = mount(AnnotationLayer, {
      target: document.body,
      props: {
        pageIndex: 0,
        pageWidth: 40,
        pageHeight: 300,
        pdfWidth: 40,
        pdfHeight: 300,
        annotations: [watermark],
        onPanBy: () => {},
      },
    })
    const group = document.querySelector('.annotation-shape g')!
    const text = group.querySelector('text')!
    expect(group.getAttribute('opacity')).toBe('0.25')
    expect(Number(text.getAttribute('font-size'))).toBeLessThan(18)
    expect(Number(text.getAttribute('font-size'))).toBeGreaterThan(1)
  })

  it('fits image signatures inside their displayed bounds', () => {
    const image = annotation(
      'image',
      'Stamp',
      encodeSignatureAnnotationContent({
        kind: 'signature',
        mode: 'image',
        label: 'Signature',
        value: 'data:image/png;base64,abc123',
        opacity: null,
      })
    )
    component = mount(AnnotationLayer, {
      target: document.body,
      props: {
        pageIndex: 0,
        pageWidth: 400,
        pageHeight: 600,
        pdfWidth: 200,
        pdfHeight: 300,
        annotations: [image],
        onPanBy: () => {},
      },
    })
    const preview = document.querySelector('.annotation-shape image')!
    expect(preview.getAttribute('preserveAspectRatio')).toBe('xMidYMid meet')
    expect(['x', 'y', 'width', 'height'].map(name => Number(preview.getAttribute(name)))).toEqual([
      40, 460, 200, 80,
    ])
  })

  it.each([0.5, 1, 2])('scales placement and export-sized marks at zoom %s', scale => {
    component = mount(AnnotationLayer, {
      target: document.body,
      props: {
        pageIndex: 0,
        pageWidth: 200 * scale,
        pageHeight: 300 * scale,
        pdfWidth: 200,
        pdfHeight: 300,
        annotations: [
          overlay('signature'),
          overlay('initials'),
          overlay('stamp'),
          overlay('watermark'),
          annotation('ink', 'FreehandDraw', null),
        ],
        onPanBy: () => {},
      },
    })
    const groups = document.querySelectorAll('.annotation-shape')
    expect(groups).toHaveLength(5)
    expect(groups[0].querySelector('g')!.getAttribute('opacity')).toBe('1')
    expect(groups[1].querySelector('g')!.getAttribute('opacity')).toBe('1')
    expect(groups[2].querySelector('g')!.getAttribute('opacity')).toBe('0.7')
    expect(groups[3].querySelector('g')!.getAttribute('opacity')).toBe('0.18')
    for (const index of [0, 1]) {
      const text = groups[index].querySelector('text')!
      expect(Number(text.getAttribute('x'))).toBe(70 * scale)
      expect(Number(text.getAttribute('y'))).toBeCloseTo((250 + 18.4 * 0.3) * scale)
      expect(text.getAttribute('dominant-baseline')).toBe('alphabetic')
      expect(Number(text.getAttribute('font-size'))).toBeCloseTo(18.4 * scale)
    }
    expect(Number(groups[2].querySelector('text')!.getAttribute('font-size'))).toBeCloseTo(
      15.2 * scale
    )
    expect(Number(groups[2].querySelector('text')!.getAttribute('y'))).toBeCloseTo(
      (250 + 15.2 * 0.3) * scale
    )
    expect(Number(groups[2].querySelector('rect')!.getAttribute('stroke-width'))).toBe(2 * scale)
    expect(Number(groups[3].querySelector('text')!.getAttribute('font-size'))).toBe(18 * scale)
    expect(Number(groups[3].querySelector('text')!.getAttribute('y'))).toBeCloseTo(
      (250 + 18 * 0.3) * scale
    )
    const ink = groups[4].querySelector('polyline')!
    expect(ink.getAttribute('points')).toBe(
      `${20 * scale},${270 * scale} ${120 * scale},${230 * scale}`
    )
    expect(Number(ink.getAttribute('stroke-width'))).toBe(1.5 * scale)
  })

  it.each([0.5, 2])('scales flattened annotation strokes at zoom %s', scale => {
    component = mount(AnnotationLayer, {
      target: document.body,
      props: {
        pageIndex: 0,
        pageWidth: 200 * scale,
        pageHeight: 300 * scale,
        pdfWidth: 200,
        pdfHeight: 300,
        annotations: [
          annotation('underline', 'Underline', null),
          annotation('strike', 'Strikethrough', null),
          annotation('rectangle', 'Rectangle', null),
          annotation('circle', 'Circle', null),
          annotation('arrow', 'Arrow', null),
          { ...annotation('legacy-ink', 'FreehandDraw', null), stroke: null },
        ],
        onPanBy: () => {},
      },
    })
    const groups = document.querySelectorAll('.annotation-shape')
    const shapes = ['line', 'line', 'rect', 'ellipse', 'line', 'rect']
    for (let i = 0; i < shapes.length; i++) {
      const shape = groups[i].querySelector(shapes[i])!
      expect(Number(shape.getAttribute('stroke-width'))).toBe((i < 2 || i === 5 ? 1.5 : 2) * scale)
    }
    expect(groups[5].querySelector('rect')!.getAttribute('stroke-dasharray')).toBe(
      `${3 * scale} ${2 * scale}`
    )
  })
})
