import { describe, expect, it } from 'vitest'
import { ANNOTATION_COMMAND_SCHEMAS } from './annotations.js'

const annotation = {
  id: 'annotation-1',
  docId: 'doc-1',
  pageIndex: 0,
  annotationType: 'TextNote',
  status: 'open',
  color: '#20808d',
  content: 'review',
  bounds: { x: 1, y: 2, width: 3, height: 4 },
  replies: [
    {
      id: 'reply-1',
      annotationId: 'annotation-1',
      author: 'Reviewer',
      content: 'Looks good',
      createdAt: '2026-05-14T00:01:00Z',
    },
  ],
  createdAt: '2026-05-14T00:00:00Z',
  updatedAt: '2026-05-14T00:00:00Z',
} as const

describe('annotation command schemas', () => {
  it('validates create/update annotation request and response shapes', () => {
    expect(
      ANNOTATION_COMMAND_SCHEMAS.create_annotation.args({
        docId: 'doc-1',
        annotation: {
          pageIndex: 0,
          annotationType: 'TextNote',
          status: 'open',
          color: '#20808d',
          content: 'review',
          bounds: { x: 1, y: 2, width: 3, height: 4 },
        },
      })
    ).toBe(true)
    expect(
      ANNOTATION_COMMAND_SCHEMAS.update_annotation.args({
        docId: 'doc-1',
        annotationId: 'annotation-1',
        updates: { content: 'updated', status: 'resolved' },
      })
    ).toBe(true)
    expect(
      ANNOTATION_COMMAND_SCHEMAS.add_annotation_reply.args({
        docId: 'doc-1',
        annotationId: 'annotation-1',
        reply: { author: 'Sam', content: 'Accepted' },
      })
    ).toBe(true)
    expect(ANNOTATION_COMMAND_SCHEMAS.create_annotation.result(annotation)).toBe(true)
    expect(
      ANNOTATION_COMMAND_SCHEMAS.create_annotation.result({ ...annotation, pageIndex: '0' })
    ).toBe(false)
  })

  it('checks every member of a bulk creation or deletion', () => {
    const input = { pageIndex: 0, annotationType: 'Highlight', bounds: annotation.bounds }
    const { create_annotations: create, delete_annotations: remove } = ANNOTATION_COMMAND_SCHEMAS
    expect(create.args({ docId: 'doc-1', annotations: [input, input] })).toBe(true)
    expect(create.args({ docId: 'doc-1', annotations: [input, {}] })).toBe(false)
    expect(create.result([annotation])).toBe(true)
    expect(remove.args({ docId: 'doc-1', annotationIds: ['a', 'b'] })).toBe(true)
    expect(remove.args({ docId: 'doc-1', annotationIds: ['a', null] })).toBe(false)
  })

  it('validates annotation collection import and query contracts', () => {
    expect(
      ANNOTATION_COMMAND_SCHEMAS.get_annotations.args({ docId: 'doc-1', pageIndex: null })
    ).toBe(true)
    expect(
      ANNOTATION_COMMAND_SCHEMAS.get_review_comments.args({
        docId: 'doc-1',
        pageIndex: 0,
        annotationType: 'TextNote',
        status: 'open',
      })
    ).toBe(true)
    expect(ANNOTATION_COMMAND_SCHEMAS.import_annotations.args({ docId: 'doc-1', json: '[]' })).toBe(
      true
    )
    expect(
      ANNOTATION_COMMAND_SCHEMAS.export_review_package_to_file.args({
        docId: 'doc-1',
        outputPath: '/tmp/review.json',
      })
    ).toBe(true)
    const csv = ANNOTATION_COMMAND_SCHEMAS.export_annotation_summary_csv
    expect(csv.args({ docId: 'doc-1', outputPath: 'review.csv' })).toBe(true)
    expect(csv.args({ docId: 'doc-1' })).toBe(false)
    expect(csv.result('review.csv')).toBe(true)
    expect(csv.result({ outputPath: 'review.csv' })).toBe(false)
    expect(ANNOTATION_COMMAND_SCHEMAS.import_annotations.result([annotation])).toBe(true)
    expect(
      ANNOTATION_COMMAND_SCHEMAS.import_annotations.result([{ ...annotation, bounds: null }])
    ).toBe(false)
  })
})
