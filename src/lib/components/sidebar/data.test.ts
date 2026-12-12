import { describe, expect, it } from 'vitest'
import type { Annotation } from '$lib/api/annotations/index.js'
import type { OutlineEntry } from '$lib/api/pdf/index.js'
import { createSidebarRequestGate, flattenOutline, groupAnnotationsByPage } from './data.js'

function annotation(id: string, pageIndex: number): Annotation {
  return {
    id,
    docId: 'doc-1',
    pageIndex,
    annotationType: 'Highlight',
    status: 'open',
    color: '#ffff00',
    bounds: { x: 0, y: 0, width: 10, height: 10 },
    content: null,
    replies: [],
    createdAt: '2026-05-13T00:00:00Z',
    updatedAt: '2026-05-13T00:00:00Z',
  }
}

describe('sidebar data helpers', () => {
  it('groups annotations by page in page order', () => {
    const groups = groupAnnotationsByPage('doc-1', [
      annotation('a', 2),
      annotation('b', 0),
      annotation('c', 2),
    ])

    expect(groups).toEqual([
      { pageIndex: 0, pageNum: 1, annotations: [annotation('b', 0)] },
      { pageIndex: 2, pageNum: 3, annotations: [annotation('a', 2), annotation('c', 2)] },
    ])
  })

  it('flattens nested outline entries without losing order', () => {
    const outline: OutlineEntry[] = [
      {
        title: 'Chapter',
        pageIndex: 0,
        level: 0,
        children: [{ title: 'Section', pageIndex: 2, level: 1, children: [] }],
      },
    ]

    expect(flattenOutline(outline).map(entry => entry.title)).toEqual(['Chapter', 'Section'])
  })

  it('invalidates stale sidebar resource requests', () => {
    const gate = createSidebarRequestGate()
    const first = gate.next()
    const second = gate.next()

    expect(gate.isLatest(first)).toBe(false)
    expect(gate.isLatest(second)).toBe(true)

    gate.reset()
    expect(gate.isLatest(second)).toBe(false)
  })
})
