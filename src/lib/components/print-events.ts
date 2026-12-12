export const PRINT_PREPARE_EVENT = '900pdf:prepare-print'
export const PRINT_READY_EVENT = '900pdf:print-ready'
export const PRINT_CLEANUP_EVENT = '900pdf:cleanup-print'

export interface PrintPrepareDetail {
  requestId: string
  pageIndices: number[]
  onPageRendered?: () => void
}

export interface PrintReadyDetail {
  requestId: string
  ok: boolean
  error?: PrintFormError
}

export type PrintFormError = 'forms.printClipped' | 'forms.printOverlap'
