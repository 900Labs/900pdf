import type { ZoomMode } from '$lib/domain/document/contracts.js'

export const ZOOM_STEPS = [0.1, 0.25, 0.33, 0.5, 0.67, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0]

export const ZOOM_PRESETS: Array<{ label: string; value: number | ZoomMode }> = [
  { label: '25%', value: 0.25 },
  { label: '50%', value: 0.5 },
  { label: '75%', value: 0.75 },
  { label: '100%', value: 1.0 },
  { label: '125%', value: 1.25 },
  { label: '150%', value: 1.5 },
  { label: '200%', value: 2.0 },
  { label: '300%', value: 3.0 },
  { label: 'Fit Width', value: 'fit-width' as ZoomMode },
  { label: 'Fit Page', value: 'fit-page' as ZoomMode },
]
