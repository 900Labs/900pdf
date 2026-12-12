import { afterEach, describe, expect, it, vi } from 'vitest'
import { ShortcutStore } from './shortcutStore.js'

function createKeyEvent(overrides: Partial<KeyboardEvent> = {}): KeyboardEvent {
  const baseTarget = {
    tagName: 'DIV',
    isContentEditable: false,
  } as unknown as EventTarget

  const event = {
    key: 'k',
    code: 'KeyK',
    ctrlKey: false,
    shiftKey: false,
    altKey: false,
    metaKey: false,
    target: baseTarget,
    preventDefault: vi.fn(),
    ...overrides,
  } as unknown as KeyboardEvent
  return event
}

describe('ShortcutStore', () => {
  afterEach(() => {
    vi.restoreAllMocks()
  })

  it('invokes a matching shortcut handler and prevents default', () => {
    const store = new ShortcutStore()
    const handler = vi.fn()
    store.register({ label: 'Search', key: 'k', ctrl: true, handler })
    const event = createKeyEvent({ ctrlKey: true })

    const handled = store.handleKeyDown(event)

    expect(handled).toBe(true)
    expect(handler).toHaveBeenCalledTimes(1)
    expect(event.preventDefault).toHaveBeenCalledTimes(1)
  })

  it('ignores keyboard events from editable targets', () => {
    const store = new ShortcutStore()
    const handler = vi.fn()
    store.register({ label: 'Search', key: 'k', ctrl: true, handler })
    const event = createKeyEvent({
      ctrlKey: true,
      target: { tagName: 'INPUT', isContentEditable: false } as unknown as EventTarget,
    })

    const handled = store.handleKeyDown(event)

    expect(handled).toBe(false)
    expect(handler).not.toHaveBeenCalled()
    expect(event.preventDefault).not.toHaveBeenCalled()
  })

  it('stops invoking a shortcut after unregister is called', () => {
    const store = new ShortcutStore()
    const handler = vi.fn()
    const unregister = store.register({ label: 'Search', key: 'k', ctrl: true, handler })
    const event = createKeyEvent({ ctrlKey: true })

    unregister()
    const handled = store.handleKeyDown(event)

    expect(handled).toBe(false)
    expect(handler).not.toHaveBeenCalled()
  })

  it('reports async shortcut handler failures instead of dropping them', async () => {
    const onHandlerError = vi.fn()
    const store = new ShortcutStore({ onHandlerError })
    const error = new Error('close failed')
    store.register({
      label: 'Close',
      key: 'w',
      ctrl: true,
      handler: async () => {
        throw error
      },
    })
    const event = createKeyEvent({ key: 'w', code: 'KeyW', ctrlKey: true })

    const handled = store.handleKeyDown(event)
    await Promise.resolve()

    expect(handled).toBe(true)
    expect(store.lastHandlerError).toBe(error)
    expect(onHandlerError).toHaveBeenCalledWith(error)
  })

  it('reports synchronous shortcut handler failures instead of throwing through keydown', () => {
    const onHandlerError = vi.fn()
    const store = new ShortcutStore({ onHandlerError })
    const error = new Error('shortcut failed')
    store.register({
      label: 'Close',
      key: 'w',
      ctrl: true,
      handler: () => {
        throw error
      },
    })
    const event = createKeyEvent({ key: 'w', code: 'KeyW', ctrlKey: true })

    const handled = store.handleKeyDown(event)

    expect(handled).toBe(true)
    expect(store.lastHandlerError).toBe(error)
    expect(onHandlerError).toHaveBeenCalledWith(error)
  })

  it('lists shortcut metadata without exposing handlers', () => {
    const store = new ShortcutStore()
    store.register({
      label: 'Next result',
      key: 'g',
      ctrl: true,
      shift: true,
      handler: () => undefined,
    })

    const shortcuts = store.list()

    expect(shortcuts).toEqual([
      {
        label: 'Next result',
        key: 'g',
        ctrl: true,
        shift: true,
        alt: undefined,
      },
    ])
    expect('handler' in shortcuts[0]).toBe(false)
  })
})
