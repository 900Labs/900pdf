import { describe, expect, it, vi } from 'vitest'
import type { ShortcutRegistration } from '$lib/stores/ui/index.js'
import { registerAppShellShortcuts } from './shortcuts.js'

describe('app shell shortcuts', () => {
  it('registers the route-level shortcut catalog in one place', () => {
    const registered: ShortcutRegistration[] = []

    registerAppShellShortcuts({
      t: key => key,
      hasDocument: () => true,
      register: shortcut => {
        registered.push(shortcut)
        return () => undefined
      },
      openFile: vi.fn(),
      saveFile: vi.fn(),
      closeDocument: vi.fn(),
      openSearch: vi.fn(),
      zoomIn: vi.fn(),
      zoomOut: vi.fn(),
      setActualSize: vi.fn(),
      previousPage: vi.fn(),
      nextPage: vi.fn(),
      firstPage: vi.fn(),
      lastPage: vi.fn(),
    })

    expect(registered.map(shortcut => `${shortcut.ctrl ? 'Ctrl+' : ''}${shortcut.key}`)).toEqual([
      'Ctrl+o',
      'Ctrl+s',
      'Ctrl+f',
      'Ctrl+w',
      '+',
      '=',
      'Ctrl++',
      'Ctrl+=',
      '-',
      'Ctrl+-',
      'Ctrl+0',
      'ArrowLeft',
      'ArrowRight',
      'Ctrl+[',
      'Ctrl+]',
      'Home',
      'End',
      'Escape',
    ])
  })

  it('guards document-only shortcuts while no document is open', () => {
    const search = vi.fn()
    let searchShortcut: ShortcutRegistration | undefined

    registerAppShellShortcuts({
      t: key => key,
      hasDocument: () => false,
      register: shortcut => {
        if (shortcut.key === 'f') searchShortcut = shortcut
        return () => undefined
      },
      openFile: vi.fn(),
      saveFile: vi.fn(),
      closeDocument: vi.fn(),
      openSearch: search,
      zoomIn: vi.fn(),
      zoomOut: vi.fn(),
      setActualSize: vi.fn(),
      previousPage: vi.fn(),
      nextPage: vi.fn(),
      firstPage: vi.fn(),
      lastPage: vi.fn(),
    })

    searchShortcut?.handler()

    expect(search).not.toHaveBeenCalled()
  })

  it('returns async document shortcut failures to the shortcut store', async () => {
    const failure = new Error('close failed')
    let closeShortcut: ShortcutRegistration | undefined

    registerAppShellShortcuts({
      t: key => key,
      hasDocument: () => true,
      register: shortcut => {
        if (shortcut.key === 'w') closeShortcut = shortcut
        return () => undefined
      },
      openFile: vi.fn(),
      saveFile: vi.fn(),
      closeDocument: vi.fn().mockRejectedValue(failure),
      openSearch: vi.fn(),
      zoomIn: vi.fn(),
      zoomOut: vi.fn(),
      setActualSize: vi.fn(),
      previousPage: vi.fn(),
      nextPage: vi.fn(),
      firstPage: vi.fn(),
      lastPage: vi.fn(),
    })

    await expect(closeShortcut?.handler()).rejects.toBe(failure)
  })

  it('returns async open and save failures to the shortcut store', async () => {
    const openFailure = new Error('open failed')
    const saveFailure = new Error('save failed')
    let openShortcut: ShortcutRegistration | undefined
    let saveShortcut: ShortcutRegistration | undefined

    registerAppShellShortcuts({
      t: key => key,
      hasDocument: () => true,
      register: shortcut => {
        if (shortcut.key === 'o') openShortcut = shortcut
        if (shortcut.key === 's') saveShortcut = shortcut
        return () => undefined
      },
      openFile: vi.fn().mockRejectedValue(openFailure),
      saveFile: vi.fn().mockRejectedValue(saveFailure),
      closeDocument: vi.fn(),
      openSearch: vi.fn(),
      zoomIn: vi.fn(),
      zoomOut: vi.fn(),
      setActualSize: vi.fn(),
      previousPage: vi.fn(),
      nextPage: vi.fn(),
      firstPage: vi.fn(),
      lastPage: vi.fn(),
    })

    await expect(openShortcut?.handler()).rejects.toBe(openFailure)
    await expect(saveShortcut?.handler()).rejects.toBe(saveFailure)
  })
})
