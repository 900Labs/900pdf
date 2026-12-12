import type { TranslationKey } from '$lib/i18n/index.js'
import type { ShortcutRegistration } from '$lib/stores/ui/index.js'
import { matchesShortcut } from '$lib/utils/format/keyboard.js'

export type AnnotationHistoryCommand = 'undo' | 'redo'

export function getAnnotationHistoryShortcut(
  event: KeyboardEvent
): AnnotationHistoryCommand | null {
  if (
    event.repeat ||
    event.isComposing ||
    !(event.target instanceof Element) ||
    event.target.closest('input, textarea, select, [role="textbox"]') ||
    (event.target instanceof HTMLElement && event.target.isContentEditable)
  ) {
    return null
  }

  if (matchesShortcut(event, 'z', { ctrl: true })) return 'undo'
  if (matchesShortcut(event, 'z', { ctrl: true, shift: true })) return 'redo'
  if (event.ctrlKey && matchesShortcut(event, 'y', { ctrl: true })) return 'redo'
  return null
}

interface AppShellShortcutDeps {
  t: (key: TranslationKey) => string
  hasDocument: () => boolean
  register: (shortcut: ShortcutRegistration) => () => void
  openFile: () => void | Promise<void>
  saveFile: () => void | Promise<void>
  closeDocument: () => void | Promise<void>
  openSearch: () => void
  zoomIn: () => void
  zoomOut: () => void
  setActualSize: () => void
  previousPage: () => void
  nextPage: () => void
  firstPage: () => void
  lastPage: () => void
}

function whenDocumentOpen(
  deps: AppShellShortcutDeps,
  action: () => void | Promise<void>
): () => void | Promise<void> {
  return () => {
    if (deps.hasDocument()) {
      return action()
    }
    return undefined
  }
}

export function registerAppShellShortcuts(deps: AppShellShortcutDeps): Array<() => void> {
  const shortcuts: ShortcutRegistration[] = [
    {
      label: deps.t('toolbar.open'),
      key: 'o',
      ctrl: true,
      handler: () => deps.openFile(),
    },
    {
      label: deps.t('toolbar.save'),
      key: 's',
      ctrl: true,
      handler: () => deps.saveFile(),
    },
    {
      label: deps.t('toolbar.search'),
      key: 'f',
      ctrl: true,
      handler: whenDocumentOpen(deps, deps.openSearch),
    },
    {
      label: deps.t('actions.close'),
      key: 'w',
      ctrl: true,
      handler: whenDocumentOpen(deps, deps.closeDocument),
    },
    {
      label: deps.t('toolbar.zoomIn'),
      key: '+',
      ctrl: false,
      handler: whenDocumentOpen(deps, deps.zoomIn),
    },
    {
      label: deps.t('toolbar.zoomIn'),
      key: '=',
      ctrl: false,
      handler: whenDocumentOpen(deps, deps.zoomIn),
    },
    {
      label: deps.t('toolbar.zoomIn'),
      key: '+',
      ctrl: true,
      handler: whenDocumentOpen(deps, deps.zoomIn),
    },
    {
      label: deps.t('toolbar.zoomIn'),
      key: '=',
      ctrl: true,
      handler: whenDocumentOpen(deps, deps.zoomIn),
    },
    {
      label: deps.t('toolbar.zoomOut'),
      key: '-',
      ctrl: false,
      handler: whenDocumentOpen(deps, deps.zoomOut),
    },
    {
      label: deps.t('toolbar.zoomOut'),
      key: '-',
      ctrl: true,
      handler: whenDocumentOpen(deps, deps.zoomOut),
    },
    {
      label: deps.t('toolbar.zoomLevel'),
      key: '0',
      ctrl: true,
      handler: whenDocumentOpen(deps, deps.setActualSize),
    },
    {
      label: deps.t('toolbar.previousPage'),
      key: 'ArrowLeft',
      ctrl: false,
      handler: whenDocumentOpen(deps, deps.previousPage),
    },
    {
      label: deps.t('toolbar.nextPage'),
      key: 'ArrowRight',
      ctrl: false,
      handler: whenDocumentOpen(deps, deps.nextPage),
    },
    {
      label: deps.t('toolbar.previousPage'),
      key: '[',
      ctrl: true,
      handler: whenDocumentOpen(deps, deps.previousPage),
    },
    {
      label: deps.t('toolbar.nextPage'),
      key: ']',
      ctrl: true,
      handler: whenDocumentOpen(deps, deps.nextPage),
    },
    {
      label: deps.t('toolbar.firstPage'),
      key: 'Home',
      ctrl: false,
      handler: whenDocumentOpen(deps, deps.firstPage),
    },
    {
      label: deps.t('toolbar.lastPage'),
      key: 'End',
      ctrl: false,
      handler: whenDocumentOpen(deps, deps.lastPage),
    },
    {
      label: deps.t('actions.close'),
      key: 'Escape',
      ctrl: false,
      handler: () => undefined,
    },
  ]

  return shortcuts.map(shortcut => deps.register(shortcut))
}
