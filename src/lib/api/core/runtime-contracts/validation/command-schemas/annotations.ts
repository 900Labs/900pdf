import type { ApiCommandArgs } from '../../../../contracts/commands/index.js'
import {
  ANNOTATION_STATUS_LITERALS,
  ANNOTATION_TYPE_LITERALS,
} from '../../../../contracts/commands/annotations.js'
import {
  hasStrictShape,
  isArrayOf,
  isNumber,
  isOneOf,
  isString,
  isUndefined,
} from '../../guards.js'
import { schemaFor, type DomainCommandSchemas } from '../shared/command-schema-builder.js'
import {
  isAnnotation,
  isAnnotationReplyInput,
  isAnnotationInput,
  isAnnotationUpdate,
  isArrayOfAnnotations,
  isArrayOfStrings,
} from '../shared/domain-validators.js'

export const ANNOTATION_COMMAND_SCHEMAS = {
  create_annotation: schemaFor<'create_annotation'>(
    (value): value is ApiCommandArgs<'create_annotation'> =>
      hasStrictShape(value, { docId: isString, annotation: isAnnotationInput }),
    isAnnotation
  ),
  create_annotations: schemaFor<'create_annotations'>(
    (value): value is ApiCommandArgs<'create_annotations'> =>
      hasStrictShape(value, {
        docId: isString,
        annotations: candidate => isArrayOf(candidate, isAnnotationInput),
      }),
    isArrayOfAnnotations
  ),
  update_annotation: schemaFor<'update_annotation'>(
    (value): value is ApiCommandArgs<'update_annotation'> =>
      hasStrictShape(value, {
        docId: isString,
        annotationId: isString,
        updates: isAnnotationUpdate,
      }),
    isAnnotation
  ),
  delete_annotation: schemaFor<'delete_annotation'>(
    (value): value is ApiCommandArgs<'delete_annotation'> =>
      hasStrictShape(value, { docId: isString, annotationId: isString }),
    isUndefined
  ),
  delete_annotations: schemaFor<'delete_annotations'>(
    (value): value is ApiCommandArgs<'delete_annotations'> =>
      hasStrictShape(value, { docId: isString, annotationIds: isArrayOfStrings }),
    isUndefined
  ),
  get_annotations: schemaFor<'get_annotations'>(
    (value): value is ApiCommandArgs<'get_annotations'> =>
      hasStrictShape(value, {
        docId: isString,
        pageIndex: (candidate): candidate is number | null =>
          candidate === null || isNumber(candidate),
      }),
    isArrayOfAnnotations
  ),
  get_review_comments: schemaFor<'get_review_comments'>(
    (value): value is ApiCommandArgs<'get_review_comments'> =>
      hasStrictShape(value, {
        docId: isString,
        pageIndex: (candidate): candidate is number | null =>
          candidate === null || isNumber(candidate),
        annotationType: candidate =>
          candidate === null || isOneOf(...ANNOTATION_TYPE_LITERALS)(candidate),
        status: candidate =>
          candidate === null || isOneOf(...ANNOTATION_STATUS_LITERALS)(candidate),
      }),
    isArrayOfAnnotations
  ),
  add_annotation_reply: schemaFor<'add_annotation_reply'>(
    (value): value is ApiCommandArgs<'add_annotation_reply'> =>
      hasStrictShape(value, {
        docId: isString,
        annotationId: isString,
        reply: isAnnotationReplyInput,
      }),
    isAnnotation
  ),
  export_annotations: schemaFor<'export_annotations'>(
    (value): value is ApiCommandArgs<'export_annotations'> =>
      hasStrictShape(value, { docId: isString }),
    isString
  ),
  export_annotations_to_file: schemaFor<'export_annotations_to_file'>(
    (value): value is ApiCommandArgs<'export_annotations_to_file'> =>
      hasStrictShape(value, { docId: isString, outputPath: isString }),
    isString
  ),
  import_annotations: schemaFor<'import_annotations'>(
    (value): value is ApiCommandArgs<'import_annotations'> =>
      hasStrictShape(value, { docId: isString, json: isString }),
    isArrayOfAnnotations
  ),
  import_annotations_from_file: schemaFor<'import_annotations_from_file'>(
    (value): value is ApiCommandArgs<'import_annotations_from_file'> =>
      hasStrictShape(value, { docId: isString, inputPath: isString }),
    isArrayOfAnnotations
  ),
  export_review_package: schemaFor<'export_review_package'>(
    (value): value is ApiCommandArgs<'export_review_package'> =>
      hasStrictShape(value, { docId: isString }),
    isString
  ),
  export_review_package_to_file: schemaFor<'export_review_package_to_file'>(
    (value): value is ApiCommandArgs<'export_review_package_to_file'> =>
      hasStrictShape(value, { docId: isString, outputPath: isString }),
    isString
  ),
  export_annotation_summary_csv: schemaFor<'export_annotation_summary_csv'>(
    (value): value is ApiCommandArgs<'export_annotation_summary_csv'> =>
      hasStrictShape(value, { docId: isString, outputPath: isString }),
    isString
  ),
  import_review_package: schemaFor<'import_review_package'>(
    (value): value is ApiCommandArgs<'import_review_package'> =>
      hasStrictShape(value, { docId: isString, json: isString }),
    isArrayOfAnnotations
  ),
  import_review_package_from_file: schemaFor<'import_review_package_from_file'>(
    (value): value is ApiCommandArgs<'import_review_package_from_file'> =>
      hasStrictShape(value, { docId: isString, inputPath: isString }),
    isArrayOfAnnotations
  ),
} as const satisfies DomainCommandSchemas<'annotations'>
