export const ANNOTATION_TYPE_LITERALS = [
  'Highlight',
  'Underline',
  'Strikethrough',
  'FreehandDraw',
  'TextNote',
  'Rectangle',
  'Circle',
  'Arrow',
  'Stamp',
  'Redaction',
] as const

export type AnnotationType = (typeof ANNOTATION_TYPE_LITERALS)[number]

export const ANNOTATION_STATUS_LITERALS = ['open', 'resolved', 'accepted', 'rejected'] as const

export type AnnotationStatus = (typeof ANNOTATION_STATUS_LITERALS)[number]

export interface StrokePoint {
  x: number
  y: number
}

export interface AnnotationBounds {
  x: number
  y: number
  width: number
  height: number
}

export interface Annotation {
  id: string
  docId: string
  pageIndex: number
  annotationType: AnnotationType
  status: AnnotationStatus
  color: string
  content: string | null
  bounds: AnnotationBounds
  stroke?: StrokePoint[] | null
  replies: AnnotationReply[]
  createdAt: string
  updatedAt: string
}

export interface AnnotationReply {
  id: string
  annotationId: string
  author: string
  content: string
  createdAt: string
}

export interface AnnotationInput {
  pageIndex: number
  annotationType: AnnotationType
  status?: AnnotationStatus
  color?: string
  content?: string
  bounds: AnnotationBounds
  stroke?: StrokePoint[]
}

export interface AnnotationUpdate {
  status?: AnnotationStatus
  color?: string
  content?: string | null
  bounds?: AnnotationBounds
  stroke?: StrokePoint[]
}

export interface AnnotationReplyInput {
  author?: string
  content: string
}

export interface ReviewPackage {
  format: '900pdf.review-package'
  version: 1
  exportedAt: string
  annotations: Annotation[]
  unsupportedFormats: string[]
}

export interface AnnotationApiCommandMap {
  create_annotation: {
    args: { docId: string; annotation: AnnotationInput }
    result: Annotation
  }
  create_annotations: {
    args: { docId: string; annotations: AnnotationInput[] }
    result: Annotation[]
  }
  update_annotation: {
    args: { docId: string; annotationId: string; updates: AnnotationUpdate }
    result: Annotation
  }
  delete_annotation: {
    args: { docId: string; annotationId: string }
    result: void
  }
  delete_annotations: {
    args: { docId: string; annotationIds: string[] }
    result: void
  }
  get_annotations: {
    args: { docId: string; pageIndex: number | null }
    result: Annotation[]
  }
  get_review_comments: {
    args: {
      docId: string
      pageIndex: number | null
      annotationType: AnnotationType | null
      status: AnnotationStatus | null
    }
    result: Annotation[]
  }
  add_annotation_reply: {
    args: { docId: string; annotationId: string; reply: AnnotationReplyInput }
    result: Annotation
  }
  export_annotations: {
    args: { docId: string }
    result: string
  }
  export_annotations_to_file: {
    args: { docId: string; outputPath: string }
    result: string
  }
  import_annotations: {
    args: { docId: string; json: string }
    result: Annotation[]
  }
  import_annotations_from_file: {
    args: { docId: string; inputPath: string }
    result: Annotation[]
  }
  export_review_package: {
    args: { docId: string }
    result: string
  }
  export_review_package_to_file: {
    args: { docId: string; outputPath: string }
    result: string
  }
  export_annotation_summary_csv: {
    args: { docId: string; outputPath: string }
    result: string
  }
  import_review_package: {
    args: { docId: string; json: string }
    result: Annotation[]
  }
  import_review_package_from_file: {
    args: { docId: string; inputPath: string }
    result: Annotation[]
  }
}

export const ANNOTATION_COMMANDS = [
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
] as const satisfies readonly (keyof AnnotationApiCommandMap)[]
