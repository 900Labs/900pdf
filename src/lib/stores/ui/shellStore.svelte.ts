import { SvelteSet } from 'svelte/reactivity'
import type { ActiveModal } from './types/modal.js'
import type { SidebarTab } from './types/navigation.js'

export class ShellStore {
  sidebarOpen = $state<boolean>(true)
  sidebarTab = $state<SidebarTab>('thumbnails')
  activeModal = $state<ActiveModal>(null)
  loadingFlags = $state<Set<string>>(new SvelteSet())
  isDragOver = $state<boolean>(false)

  get isLoading(): boolean {
    return this.loadingFlags.size > 0
  }

  get hasModal(): boolean {
    return this.activeModal !== null
  }

  toggleSidebar(): void {
    this.sidebarOpen = !this.sidebarOpen
  }

  setSidebarOpen(open: boolean): void {
    this.sidebarOpen = open
  }

  setSidebarTab(tab: SidebarTab): void {
    this.sidebarTab = tab
    this.sidebarOpen = true
  }

  openModal(modal: ActiveModal): void {
    this.activeModal = modal
  }

  closeModal(): void {
    this.activeModal = null
  }

  setLoading(flag: string): void {
    this.loadingFlags.add(flag)
  }

  clearLoading(flag: string): void {
    this.loadingFlags.delete(flag)
  }
}

export function createShellStore(): ShellStore {
  return new ShellStore()
}
