/*
  UI stores entrypoint: aggregate barrel and lifecycle boundary for shell,
  search, toast, and shortcut stores plus their singleton instances.
*/

import { createSingletonLifecycle } from '../core/singleton.js'
import { createSearchStore } from './searchStore.js'
import { createShortcutStore } from './shortcutStore.js'
import { createShellStore } from './shellStore.js'
import { createToastStore } from './toastStore.js'
import { t } from '$lib/i18n/index.js'
import { presentUiOperationError } from './operation-errors.js'

const shellStoreLifecycle = createSingletonLifecycle(createShellStore)
const searchStoreLifecycle = createSingletonLifecycle(createSearchStore)
const toastStoreLifecycle = createSingletonLifecycle(createToastStore)
export const toastStore = toastStoreLifecycle.singleton
const shortcutStoreLifecycle = createSingletonLifecycle(() =>
  createShortcutStore({
    onHandlerError: error =>
      presentUiOperationError(error, {
        t,
        toastError: message => toastStore.toastError(message),
        logPrefix: '[ShortcutStore] Handler failed',
        fallbackKey: 'errors.unknown',
      }),
  })
)

export type { SidebarTab } from './types/navigation.js'
export type { ActiveModal } from './types/modal.js'
export type { Toast } from './types/feedback.js'
export type { ShortcutRegistration } from './types/shortcuts.js'
export type { SearchState } from './types/search.js'
export type { SearchTransitionDiagnostic, SearchTransitionResult } from './searchStore.js'

export { createShellStore } from './shellStore.js'
export { createSearchStore } from './searchStore.js'
export { createToastStore } from './toastStore.js'
export { createShortcutStore } from './shortcutStore.js'
export { presentUiOperationError } from './operation-errors.js'

export const ensureDefaultShellStore = shellStoreLifecycle.ensureDefault
export const ensureDefaultSearchStore = searchStoreLifecycle.ensureDefault
export const ensureDefaultToastStore = toastStoreLifecycle.ensureDefault
export const ensureDefaultShortcutStore = shortcutStoreLifecycle.ensureDefault

export const shellStore = shellStoreLifecycle.singleton
export const searchStore = searchStoreLifecycle.singleton
export const shortcutStore = shortcutStoreLifecycle.singleton
