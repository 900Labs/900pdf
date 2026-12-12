/// <reference types="vite/client" />

// See https://kit.svelte.dev/docs/types#app
// for information about these interfaces
declare global {
  interface Window {
    __NINEHUNDREDPDF_FRONTEND_READY__?: boolean
  }

  namespace App {
    interface Error {
      message: string
      code?: string
      details?: unknown
    }

    interface Locals {}

    interface PageData {}

    interface Platform {}
  }
}

declare module '@tauri-apps/api/core' {
  export function invoke<T>(command: string, args?: Record<string, unknown>): Promise<T>
}

export {}
