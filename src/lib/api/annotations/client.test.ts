import { beforeEach, describe, expect, it, vi } from 'vitest'
import {
  createAnnotation,
  createAnnotationApiClient,
  deleteAnnotation,
  exportAnnotations,
  exportAnnotationsToFile,
  exportReviewPackageToFile,
  exportAnnotationSummaryCsv,
  getAnnotations,
  importAnnotations,
  importAnnotationsFromFile,
  importReviewPackageFromFile,
  updateAnnotation,
} from './client.js'
import type { Annotation } from './types.js'
import { invokeApiCommand } from '../protocol/invoke.js'
import type { ApiCommandRunner } from '../protocol/client.js'

vi.mock('../protocol/invoke.js', () => ({
  invokeApiCommand: vi.fn(),
}))

const mockedInvoke = vi.mocked(invokeApiCommand)
const HIGHLIGHT_COLOR = '#ffff00'
const BLACK_COLOR = '#000000'

describe('annotations API', () => {
  beforeEach(() => {
    vi.clearAllMocks()
  })

  it('sends a single document-scoped request per bulk change', async () => {
    const runner = vi.fn(async () => undefined) as ApiCommandRunner
    const client = createAnnotationApiClient(runner)
    const input = {
      annotationType: 'Highlight' as const,
      pageIndex: 0,
      bounds: { x: 1, y: 1, width: 10, height: 10 },
    }
    await client.createAnnotations('doc-1', [input, input])
    await client.deleteAnnotations('doc-1', ['a', 'b'])
    expect(runner).toHaveBeenCalledTimes(2)
    expect(runner).toHaveBeenCalledWith('create_annotations', {
      docId: 'doc-1',
      annotations: [input, input],
    })
    expect(runner).toHaveBeenCalledWith('delete_annotations', {
      docId: 'doc-1',
      annotationIds: ['a', 'b'],
    })
  })

  it('builds annotation command payloads through an injectable runner', async () => {
    const runner = vi.fn(async () => undefined) as ApiCommandRunner
    const client = createAnnotationApiClient(runner)

    await client.createAnnotation('d1', {
      pageIndex: 0,
      annotationType: 'Highlight',
      bounds: { x: 1, y: 2, width: 3, height: 4 },
    })
    await client.getAnnotations('d1')
    await client.getReviewComments('d1', { pageIndex: 0, status: 'open' })
    await client.addAnnotationReply('d1', 'a1', { content: 'Looks good' })
    await client.importAnnotations('d1', '[{}]')

    expect(runner).toHaveBeenNthCalledWith(1, 'create_annotation', {
      docId: 'd1',
      annotation: {
        pageIndex: 0,
        annotationType: 'Highlight',
        bounds: { x: 1, y: 2, width: 3, height: 4 },
      },
    })
    expect(runner).toHaveBeenNthCalledWith(2, 'get_annotations', {
      docId: 'd1',
      pageIndex: null,
    })
    expect(runner).toHaveBeenNthCalledWith(3, 'get_review_comments', {
      docId: 'd1',
      pageIndex: 0,
      annotationType: null,
      status: 'open',
    })
    expect(runner).toHaveBeenNthCalledWith(4, 'add_annotation_reply', {
      docId: 'd1',
      annotationId: 'a1',
      reply: { content: 'Looks good' },
    })
    expect(runner).toHaveBeenNthCalledWith(5, 'import_annotations', {
      docId: 'd1',
      json: '[{}]',
    })
  })

  it('creates annotations via invoke boundary', async () => {
    const annotation: Annotation = {
      id: 'a1',
      docId: 'd1',
      pageIndex: 0,
      annotationType: 'Highlight',
      status: 'open',
      color: HIGHLIGHT_COLOR,
      content: null,
      bounds: { x: 1, y: 2, width: 3, height: 4 },
      replies: [],
      createdAt: '2026-03-05T00:00:00Z',
      updatedAt: '2026-03-05T00:00:00Z',
    }
    mockedInvoke.mockResolvedValueOnce(annotation)

    const result = await createAnnotation('d1', {
      pageIndex: 0,
      annotationType: 'Highlight',
      bounds: { x: 1, y: 2, width: 3, height: 4 },
    })

    expect(result).toEqual(annotation)
    expect(mockedInvoke).toHaveBeenCalledWith('create_annotation', {
      docId: 'd1',
      annotation: {
        pageIndex: 0,
        annotationType: 'Highlight',
        bounds: { x: 1, y: 2, width: 3, height: 4 },
      },
    })
  })

  it('loads/updates/deletes annotations with expected command names', async () => {
    mockedInvoke
      .mockResolvedValueOnce([])
      .mockResolvedValueOnce({ id: 'a1' } as Annotation)
      .mockResolvedValueOnce(undefined)

    await getAnnotations('d1', 2)
    await updateAnnotation('d1', 'a1', { color: BLACK_COLOR })
    await deleteAnnotation('d1', 'a1')

    expect(mockedInvoke).toHaveBeenNthCalledWith(1, 'get_annotations', {
      docId: 'd1',
      pageIndex: 2,
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(2, 'update_annotation', {
      docId: 'd1',
      annotationId: 'a1',
      updates: { color: BLACK_COLOR },
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(3, 'delete_annotation', {
      docId: 'd1',
      annotationId: 'a1',
    })
  })

  it('exports a CSV summary using a separate document-scoped command', async () => {
    mockedInvoke.mockResolvedValueOnce('review.csv')
    await expect(exportAnnotationSummaryCsv('doc-1', 'review.csv')).resolves.toBe('review.csv')
    expect(mockedInvoke).toHaveBeenCalledExactlyOnceWith('export_annotation_summary_csv', {
      docId: 'doc-1',
      outputPath: 'review.csv',
    })
  })

  it('exports/imports annotations using the protocol result shape', async () => {
    const imported = [{ id: 'a1' } as Annotation, { id: 'a2' } as Annotation]
    mockedInvoke
      .mockResolvedValueOnce('{"ok":true}')
      .mockResolvedValueOnce('/tmp/annotations.json')
      .mockResolvedValueOnce('/tmp/review.json')
      .mockResolvedValueOnce([...imported])
      .mockResolvedValueOnce([...imported])
      .mockResolvedValueOnce([...imported])

    const exported = await exportAnnotations('d1')
    const exportPath = await exportAnnotationsToFile('d1', '/tmp/annotations.json')
    const reviewPath = await exportReviewPackageToFile('d1', '/tmp/review.json')
    const created = await importAnnotations('d1', '[{}]')
    const importedFromFile = await importAnnotationsFromFile('d1', '/tmp/annotations.json')
    const reviewImported = await importReviewPackageFromFile('d1', '/tmp/review.json')

    expect(exported).toBe('{"ok":true}')
    expect(exportPath).toBe('/tmp/annotations.json')
    expect(reviewPath).toBe('/tmp/review.json')
    expect(created).toEqual(imported)
    expect(importedFromFile).toEqual(imported)
    expect(reviewImported).toEqual(imported)
    expect(mockedInvoke).toHaveBeenNthCalledWith(1, 'export_annotations', { docId: 'd1' })
    expect(mockedInvoke).toHaveBeenNthCalledWith(2, 'export_annotations_to_file', {
      docId: 'd1',
      outputPath: '/tmp/annotations.json',
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(3, 'export_review_package_to_file', {
      docId: 'd1',
      outputPath: '/tmp/review.json',
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(4, 'import_annotations', {
      docId: 'd1',
      json: '[{}]',
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(5, 'import_annotations_from_file', {
      docId: 'd1',
      inputPath: '/tmp/annotations.json',
    })
    expect(mockedInvoke).toHaveBeenNthCalledWith(6, 'import_review_package_from_file', {
      docId: 'd1',
      inputPath: '/tmp/review.json',
    })
  })
})
