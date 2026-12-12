import { describe, expect, it } from 'vitest'
import { createShellStore } from './shellStore.js'
import { ensureDefaultShellStore, shellStore } from './index.js'

describe('ShellStore', () => {
  it('starts with expected shell defaults', () => {
    const store = createShellStore()

    expect(store.sidebarOpen).toBe(true)
    expect(store.sidebarTab).toBe('thumbnails')
    expect(store.activeModal).toBeNull()
    expect(store.loadingFlags.size).toBe(0)
  })

  it('toggles and sets sidebar open state', () => {
    const store = createShellStore()

    store.toggleSidebar()
    expect(store.sidebarOpen).toBe(false)

    store.setSidebarOpen(true)
    expect(store.sidebarOpen).toBe(true)
  })

  it('switches sidebar tab and keeps sidebar visible', () => {
    const store = createShellStore()
    store.setSidebarOpen(false)

    store.setSidebarTab('bookmarks')

    expect(store.sidebarTab).toBe('bookmarks')
    expect(store.sidebarOpen).toBe(true)
  })

  it('opens and closes modals', () => {
    const store = createShellStore()

    store.openModal('merge')
    expect(store.activeModal).toBe('merge')

    store.closeModal()
    expect(store.activeModal).toBeNull()
  })

  it('tracks loading flags without duplicates and clears them by key', () => {
    const store = createShellStore()

    store.setLoading('save')
    store.setLoading('save')
    store.setLoading('open')

    expect(store.loadingFlags.size).toBe(2)

    store.clearLoading('save')
    expect(store.loadingFlags.has('save')).toBe(false)
    expect(store.loadingFlags.has('open')).toBe(true)

    store.clearLoading('open')
    expect(store.loadingFlags.size).toBe(0)
  })

  it('exposes default shell state via composition-root defaults', () => {
    expect(shellStore).toBeInstanceOf(Object)
    expect(ensureDefaultShellStore()).toBeInstanceOf(Object)
    expect(typeof shellStore.toggleSidebar).toBe('function')
  })
})
