import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'
import type { Toast } from './types/feedback.js'

async function loadToastStore() {
  vi.resetModules()
  vi.stubGlobal('$state', <T>(value: T) => value)
  const module = await import('./toastStore.js')
  return module.ToastStore
}

describe('ToastStore', () => {
  beforeEach(() => {
    vi.unstubAllGlobals()
    vi.useFakeTimers()
  })

  afterEach(() => {
    vi.unstubAllGlobals()
    vi.useRealTimers()
  })

  it('adds a toast and auto-dismisses it after duration', async () => {
    const ToastStore = await loadToastStore()
    const store = new ToastStore()
    const id = store.toast('Saved', 'success', 1000)

    expect(store.toasts).toHaveLength(1)
    expect(store.toasts[0]).toMatchObject({
      id,
      message: 'Saved',
      type: 'success',
      duration: 1000,
    })

    vi.advanceTimersByTime(999)
    expect(store.toasts).toHaveLength(1)

    vi.advanceTimersByTime(1)
    expect(store.toasts).toEqual([])
  })

  it('creates expected presets for success and error toasts', async () => {
    const ToastStore = await loadToastStore()
    const store = new ToastStore()

    const successId = store.toastSuccess('Done')
    const errorId = store.toastError('Failed')

    expect(store.toasts).toHaveLength(2)
    expect(store.toasts.find((toast: Toast) => toast.id === successId)).toMatchObject({
      message: 'Done',
      type: 'success',
      duration: 3500,
    })
    expect(store.toasts.find((toast: Toast) => toast.id === errorId)).toMatchObject({
      message: 'Failed',
      type: 'error',
      duration: 6000,
    })
  })

  it('dismisses a toast immediately when requested', async () => {
    const ToastStore = await loadToastStore()
    const store = new ToastStore()
    const id = store.toast('Warning', 'warning', 4000)

    store.dismissToast(id)

    expect(store.toasts).toEqual([])
    vi.runAllTimers()
    expect(store.toasts).toEqual([])
  })

  it('clears all toasts and pending timers', async () => {
    const ToastStore = await loadToastStore()
    const store = new ToastStore()
    store.toast('one', 'info', 1000)
    store.toast('two', 'info', 1500)

    store.clearToasts()

    expect(store.toasts).toEqual([])
    vi.runAllTimers()
    expect(store.toasts).toEqual([])
  })
})
