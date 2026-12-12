import { createSynchronizedAnnotationStore } from './annotations/index.js'
import { createSingletonLifecycle } from './core/singleton.js'
import { documentStore } from './document/index.js'
import { createSynchronizedFormStore } from './forms/index.js'

type AnnotationStore = ReturnType<typeof createSynchronizedAnnotationStore>
type FormStore = ReturnType<typeof createSynchronizedFormStore>

const appAnnotationStoreLifecycle = createSingletonLifecycle<AnnotationStore>(() =>
  createSynchronizedAnnotationStore(documentStore)
)
const appFormStoreLifecycle = createSingletonLifecycle<FormStore>(() =>
  createSynchronizedFormStore(documentStore)
)

export { documentStore } from './document/index.js'
export const ensureDefaultAnnotationStore = appAnnotationStoreLifecycle.ensureDefault
export const ensureDefaultFormStore = appFormStoreLifecycle.ensureDefault
export const annotationStore = appAnnotationStoreLifecycle.singleton
export const formStore = appFormStoreLifecycle.singleton
