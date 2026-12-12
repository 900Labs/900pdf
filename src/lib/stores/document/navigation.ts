import { ZOOM_STEPS } from './state/zoom.js'

export function clampDocumentPage(page: number, pageCount: number): number {
  return Math.min(Math.max(Math.round(page), 1), pageCount)
}

export function clampDocumentZoom(level: number): number {
  return Math.min(Math.max(level, 0.1), 10.0)
}

export function getNextZoomInLevel(currentZoom: number): number {
  return ZOOM_STEPS.find(step => step > currentZoom + 0.001) ?? ZOOM_STEPS[ZOOM_STEPS.length - 1]
}

export function getNextZoomOutLevel(currentZoom: number): number {
  return [...ZOOM_STEPS].reverse().find(step => step < currentZoom - 0.001) ?? ZOOM_STEPS[0]
}
