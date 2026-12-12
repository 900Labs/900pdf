import { beforeEach, describe, expect, it, vi } from 'vitest'

const {
  createSynchronizedAnnotationStore,
  createSynchronizedFormStore,
  documentStore,
  synchronizedAnnotationStore,
  synchronizedFormStore,
} = vi.hoisted(() => ({
  createSynchronizedAnnotationStore: vi.fn(),
  createSynchronizedFormStore: vi.fn(),
  documentStore: {
    subscribeActiveDocument: vi.fn(),
  },
  synchronizedAnnotationStore: {
    currentDocId: 'doc-1',
    loadAnnotations: vi.fn(),
  },
  synchronizedFormStore: {
    currentDocId: 'doc-1',
    loadForms: vi.fn(),
  },
}))

vi.mock('./annotations/index.js', () => ({
  createSynchronizedAnnotationStore,
}))

vi.mock('./forms/index.js', () => ({
  createSynchronizedFormStore,
}))

vi.mock('./document/index.js', () => ({
  documentStore,
}))

beforeEach(() => {
  vi.resetModules()
  vi.clearAllMocks()
  createSynchronizedAnnotationStore.mockReturnValue(synchronizedAnnotationStore)
  createSynchronizedFormStore.mockReturnValue(synchronizedFormStore)
})

describe('app store composition', () => {
  it('lazily binds app stores to the shared document store', async () => {
    const appStores = await import('./app.js')

    expect(appStores.documentStore).toBe(documentStore)
    expect(createSynchronizedAnnotationStore).not.toHaveBeenCalled()
    expect(createSynchronizedFormStore).not.toHaveBeenCalled()

    expect(appStores.ensureDefaultAnnotationStore()).toBe(synchronizedAnnotationStore)
    expect(createSynchronizedAnnotationStore).toHaveBeenCalledWith(documentStore)
    expect(appStores.ensureDefaultFormStore()).toBe(synchronizedFormStore)
    expect(createSynchronizedFormStore).toHaveBeenCalledWith(documentStore)

    expect(appStores.annotationStore.currentDocId).toBe('doc-1')
    expect(appStores.formStore.currentDocId).toBe('doc-1')
    expect(createSynchronizedAnnotationStore).toHaveBeenCalledTimes(1)
    expect(createSynchronizedFormStore).toHaveBeenCalledTimes(1)
  })
})
