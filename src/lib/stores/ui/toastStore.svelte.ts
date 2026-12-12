import { generateId } from '$lib/utils/core/id.js'
import { SvelteMap } from 'svelte/reactivity'
import type { Toast } from './types/feedback.js'

export class ToastStore {
  toasts = $state<Toast[]>([])
  private readonly timeoutHandles = new SvelteMap<string, ReturnType<typeof setTimeout>>()

  toast(message: string, type: Toast['type'] = 'info', duration = 3500): string {
    const id = generateId()
    this.toasts = [...this.toasts, { id, message, type, duration }]

    if (duration > 0) {
      const timeout = setTimeout(() => this.dismissToast(id), duration)
      this.timeoutHandles.set(id, timeout)
    }

    return id
  }

  toastSuccess(message: string): string {
    return this.toast(message, 'success')
  }

  toastError(message: string): string {
    return this.toast(message, 'error', 6000)
  }

  dismissToast(id: string): void {
    const timeout = this.timeoutHandles.get(id)
    if (timeout) {
      clearTimeout(timeout)
      this.timeoutHandles.delete(id)
    }

    this.toasts = this.toasts.filter((toast: Toast) => toast.id !== id)
  }

  clearToasts(): void {
    for (const timeout of this.timeoutHandles.values()) {
      clearTimeout(timeout)
    }
    this.timeoutHandles.clear()
    this.toasts = []
  }
}

export function createToastStore(): ToastStore {
  return new ToastStore()
}
