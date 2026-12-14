import { describe, expect, expectTypeOf, it } from 'vitest'
import { ANNOTATION_COMMANDS, type AnnotationApiCommandMap } from './annotations.js'

describe('api/contracts/commands/annotations', () => {
  it('exports canonical annotation command ordering', () => {
    expect(ANNOTATION_COMMANDS).toEqual([
      'create_annotation',
      'create_annotations',
      'update_annotation',
      'delete_annotation',
      'delete_annotations',
      'get_annotations',
      'get_review_comments',
      'add_annotation_reply',
      'export_annotations',
      'export_annotations_to_file',
      'import_annotations',
      'import_annotations_from_file',
      'export_review_package',
      'export_review_package_to_file',
      'export_annotation_summary_csv',
      'import_review_package',
      'import_review_package_from_file',
    ])
    expect(ANNOTATION_COMMANDS).toHaveLength(17)
  })

  it('keeps annotation command map request/response contracts aligned', () => {
    expectTypeOf<AnnotationApiCommandMap['create_annotation']['args']>().toEqualTypeOf<{
      docId: string
      annotation: AnnotationApiCommandMap['create_annotation']['args']['annotation']
    }>()
    expectTypeOf<AnnotationApiCommandMap['update_annotation']['args']>().toEqualTypeOf<{
      docId: string
      annotationId: string
      updates: AnnotationApiCommandMap['update_annotation']['args']['updates']
    }>()
    expectTypeOf<AnnotationApiCommandMap['delete_annotation']['args']>().toEqualTypeOf<{
      docId: string
      annotationId: string
    }>()
    expectTypeOf<AnnotationApiCommandMap['get_annotations']['args']>().toEqualTypeOf<{
      docId: string
      pageIndex: number | null
    }>()
    expectTypeOf<AnnotationApiCommandMap['get_review_comments']['args']>().toEqualTypeOf<{
      docId: string
      pageIndex: number | null
      annotationType:
        | AnnotationApiCommandMap['create_annotation']['args']['annotation']['annotationType']
        | null
      status: NonNullable<
        AnnotationApiCommandMap['create_annotation']['args']['annotation']['status']
      > | null
    }>()
    expectTypeOf<AnnotationApiCommandMap['add_annotation_reply']['args']>().toEqualTypeOf<{
      docId: string
      annotationId: string
      reply: AnnotationApiCommandMap['add_annotation_reply']['args']['reply']
    }>()
    expectTypeOf<AnnotationApiCommandMap['import_annotations']['result']>().toEqualTypeOf<
      AnnotationApiCommandMap['get_annotations']['result']
    >()
    expectTypeOf<AnnotationApiCommandMap['export_annotations_to_file']['args']>().toEqualTypeOf<{
      docId: string
      outputPath: string
    }>()
    expectTypeOf<AnnotationApiCommandMap['import_annotations_from_file']['args']>().toEqualTypeOf<{
      docId: string
      inputPath: string
    }>()
    expectTypeOf<AnnotationApiCommandMap['import_annotations_from_file']['result']>().toEqualTypeOf<
      AnnotationApiCommandMap['get_annotations']['result']
    >()
    expectTypeOf<
      AnnotationApiCommandMap['import_review_package_from_file']['result']
    >().toEqualTypeOf<AnnotationApiCommandMap['get_annotations']['result']>()
  })
})
