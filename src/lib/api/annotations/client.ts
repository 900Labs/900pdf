import { createCommandHandler, type ApiCommandRunner } from '../protocol/client.js'
import type {
  Annotation,
  AnnotationInput,
  AnnotationReplyInput,
  AnnotationStatus,
  AnnotationType,
  AnnotationUpdate,
} from './types.js'

export interface AnnotationApiClient {
  createAnnotation(docId: string, annotation: AnnotationInput): Promise<Annotation>
  createAnnotations(docId: string, annotations: AnnotationInput[]): Promise<Annotation[]>
  updateAnnotation(
    docId: string,
    annotationId: string,
    updates: AnnotationUpdate
  ): Promise<Annotation>
  deleteAnnotation(docId: string, annotationId: string): Promise<void>
  deleteAnnotations(docId: string, annotationIds: string[]): Promise<void>
  getAnnotations(docId: string, pageIndex?: number): Promise<Annotation[]>
  getReviewComments(
    docId: string,
    filters?: {
      pageIndex?: number | null
      annotationType?: AnnotationType | null
      status?: AnnotationStatus | null
    }
  ): Promise<Annotation[]>
  addAnnotationReply(
    docId: string,
    annotationId: string,
    reply: AnnotationReplyInput
  ): Promise<Annotation>
  exportAnnotations(docId: string): Promise<string>
  exportAnnotationsToFile(docId: string, outputPath: string): Promise<string>
  importAnnotations(docId: string, jsonData: string): Promise<Annotation[]>
  importAnnotationsFromFile(docId: string, inputPath: string): Promise<Annotation[]>
  exportReviewPackage(docId: string): Promise<string>
  exportReviewPackageToFile(docId: string, outputPath: string): Promise<string>
  exportAnnotationSummaryCsv(docId: string, outputPath: string): Promise<string>
  importReviewPackage(docId: string, jsonData: string): Promise<Annotation[]>
  importReviewPackageFromFile(docId: string, inputPath: string): Promise<Annotation[]>
}

export function createAnnotationApiClient(runner?: ApiCommandRunner): AnnotationApiClient {
  return {
    createAnnotation: createCommandHandler(
      'create_annotation',
      (docId: string, annotation: AnnotationInput) => ({ docId, annotation }),
      runner
    ),
    createAnnotations: createCommandHandler(
      'create_annotations',
      (docId: string, annotations: AnnotationInput[]) => ({ docId, annotations }),
      runner
    ),
    updateAnnotation: createCommandHandler(
      'update_annotation',
      (docId: string, annotationId: string, updates: AnnotationUpdate) => ({
        docId,
        annotationId,
        updates,
      }),
      runner
    ),
    deleteAnnotation: createCommandHandler(
      'delete_annotation',
      (docId: string, annotationId: string) => ({ docId, annotationId }),
      runner
    ),
    deleteAnnotations: createCommandHandler(
      'delete_annotations',
      (docId: string, annotationIds: string[]) => ({ docId, annotationIds }),
      runner
    ),
    getAnnotations: createCommandHandler(
      'get_annotations',
      (docId: string, pageIndex?: number) => ({ docId, pageIndex: pageIndex ?? null }),
      runner
    ),
    getReviewComments: createCommandHandler(
      'get_review_comments',
      (
        docId: string,
        filters: {
          pageIndex?: number | null
          annotationType?: AnnotationType | null
          status?: AnnotationStatus | null
        } = {}
      ) => ({
        docId,
        pageIndex: filters.pageIndex ?? null,
        annotationType: filters.annotationType ?? null,
        status: filters.status ?? null,
      }),
      runner
    ),
    addAnnotationReply: createCommandHandler(
      'add_annotation_reply',
      (docId: string, annotationId: string, reply: AnnotationReplyInput) => ({
        docId,
        annotationId,
        reply,
      }),
      runner
    ),
    exportAnnotations: createCommandHandler(
      'export_annotations',
      (docId: string) => ({ docId }),
      runner
    ),
    exportAnnotationsToFile: createCommandHandler(
      'export_annotations_to_file',
      (docId: string, outputPath: string) => ({ docId, outputPath }),
      runner
    ),
    importAnnotations: createCommandHandler(
      'import_annotations',
      (docId: string, jsonData: string) => ({ docId, json: jsonData }),
      runner
    ),
    importAnnotationsFromFile: createCommandHandler(
      'import_annotations_from_file',
      (docId: string, inputPath: string) => ({ docId, inputPath }),
      runner
    ),
    exportReviewPackage: createCommandHandler(
      'export_review_package',
      (docId: string) => ({ docId }),
      runner
    ),
    exportReviewPackageToFile: createCommandHandler(
      'export_review_package_to_file',
      (docId: string, outputPath: string) => ({ docId, outputPath }),
      runner
    ),
    exportAnnotationSummaryCsv: createCommandHandler(
      'export_annotation_summary_csv',
      (docId: string, outputPath: string) => ({ docId, outputPath }),
      runner
    ),
    importReviewPackage: createCommandHandler(
      'import_review_package',
      (docId: string, jsonData: string) => ({ docId, json: jsonData }),
      runner
    ),
    importReviewPackageFromFile: createCommandHandler(
      'import_review_package_from_file',
      (docId: string, inputPath: string) => ({ docId, inputPath }),
      runner
    ),
  }
}

const annotationApiClient = createAnnotationApiClient()

export const {
  createAnnotation,
  createAnnotations,
  addAnnotationReply,
  deleteAnnotation,
  deleteAnnotations,
  exportAnnotations,
  exportAnnotationsToFile,
  exportReviewPackage,
  exportReviewPackageToFile,
  exportAnnotationSummaryCsv,
  getAnnotations,
  getReviewComments,
  importAnnotations,
  importAnnotationsFromFile,
  importReviewPackage,
  importReviewPackageFromFile,
  updateAnnotation,
} = annotationApiClient
