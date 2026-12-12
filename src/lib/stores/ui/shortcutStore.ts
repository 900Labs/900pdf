import { matchesShortcut } from '$lib/utils/format/keyboard.js'
import type { ShortcutRegistration } from './types/shortcuts.js'

export interface ShortcutStoreOptions {
  readonly onHandlerError?: (error: unknown) => void
}

export class ShortcutStore {
  private shortcuts: ShortcutRegistration[] = []
  private readonly onHandlerError?: (error: unknown) => void
  lastHandlerError: unknown = null

  constructor(options: ShortcutStoreOptions = {}) {
    this.onHandlerError = options.onHandlerError
  }

  private reportHandlerFailure(error: unknown): void {
    this.lastHandlerError = error
    this.onHandlerError?.(error)
  }

  register(shortcut: ShortcutRegistration): () => void {
    this.shortcuts.push(shortcut)
    return () => {
      this.shortcuts = this.shortcuts.filter(entry => entry !== shortcut)
    }
  }

  handleKeyDown(event: KeyboardEvent): boolean {
    const target = event.target as HTMLElement
    if (target.tagName === 'INPUT' || target.tagName === 'TEXTAREA' || target.isContentEditable) {
      return false
    }

    for (const shortcut of this.shortcuts) {
      if (
        matchesShortcut(event, shortcut.key, {
          ctrl: shortcut.ctrl,
          shift: shortcut.shift,
          alt: shortcut.alt,
        })
      ) {
        event.preventDefault()
        try {
          void Promise.resolve(shortcut.handler()).catch(error => {
            this.reportHandlerFailure(error)
          })
        } catch (error) {
          this.reportHandlerFailure(error)
        }
        return true
      }
    }

    return false
  }

  list(): ReadonlyArray<Omit<ShortcutRegistration, 'handler'>> {
    return this.shortcuts.map(({ label, key, ctrl, shift, alt }) => ({
      label,
      key,
      ctrl,
      shift,
      alt,
    }))
  }
}

export function createShortcutStore(options?: ShortcutStoreOptions): ShortcutStore {
  return new ShortcutStore(options)
}
