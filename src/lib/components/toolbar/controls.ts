import type { AnnotationTool } from '$lib/stores/annotations/annotationToolStore.js'
import type { ZoomMode } from '$lib/domain/document/contracts.js'
import { formatZoomPercent } from '$lib/utils/format/formatting.js'

export type ToolbarDocumentControls = {
  currentPage: number
  zoomLevel: number
  zoomMode: ZoomMode
  setPage(page: number): void
  setZoom(level: number): void
  setZoomWithMode(level: number, mode: ZoomMode): void
}

export type ToolbarAnnotationTools = {
  setTool(tool: AnnotationTool): void
  setColor(colorHex: string): void
}

export type ToolbarAnnotationSelection = {
  selectAnnotation(id: string | null): void
}

export function getZoomDropdownValue(zoomMode: ZoomMode, zoomLevel: number): string {
  if (zoomMode === 'fit-width') return 'fit-width'
  if (zoomMode === 'fit-page') return 'fit-page'
  return formatZoomPercent(zoomLevel)
}

export function commitPageInput(
  documentStore: ToolbarDocumentControls,
  inputValue: string
): string {
  const page = parseInt(inputValue, 10)
  if (!Number.isNaN(page)) {
    documentStore.setPage(page)
  }
  return String(documentStore.currentPage)
}

export function commitZoomInput(
  documentStore: ToolbarDocumentControls,
  inputValue: string
): string {
  const percent = parseFloat(inputValue.replace('%', '').trim())
  if (!Number.isNaN(percent) && percent > 0) {
    documentStore.setZoom(percent / 100)
  }
  return formatZoomPercent(documentStore.zoomLevel)
}

export function applyZoomPreset(documentStore: ToolbarDocumentControls, value: string): void {
  if (value === 'fit-width') {
    documentStore.setZoomWithMode(documentStore.zoomLevel, 'fit-width')
    return
  }

  if (value === 'fit-page') {
    documentStore.setZoomWithMode(documentStore.zoomLevel, 'fit-page')
    return
  }

  const percent = parseFloat(value)
  if (!Number.isNaN(percent)) {
    documentStore.setZoom(percent / 100)
  }
}

export function selectAnnotationTool(
  annotationTools: ToolbarAnnotationTools,
  annotationSelection: ToolbarAnnotationSelection,
  tool: AnnotationTool
): void {
  annotationTools.setTool(tool)
  if (tool !== 'select') {
    annotationSelection.selectAnnotation(null)
  }
}

export function selectAnnotationColor(
  annotationTools: ToolbarAnnotationTools,
  colorHex: string
): void {
  annotationTools.setColor(colorHex)
}
