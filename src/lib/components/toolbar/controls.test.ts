import { describe, expect, it, vi } from 'vitest'
import {
  applyZoomPreset,
  commitPageInput,
  commitZoomInput,
  getZoomDropdownValue,
  selectAnnotationColor,
  selectAnnotationTool,
  type ToolbarDocumentControls,
} from './controls.js'

function createDocumentControls(overrides: Partial<ToolbarDocumentControls> = {}) {
  return {
    currentPage: 3,
    zoomLevel: 1.25,
    zoomMode: 'custom',
    setPage: vi.fn(),
    setZoom: vi.fn(),
    setZoomWithMode: vi.fn(),
    ...overrides,
  } satisfies ToolbarDocumentControls
}

describe('toolbar controls', () => {
  it('formats zoom dropdown values from document zoom state', () => {
    expect(getZoomDropdownValue('fit-width', 1.5)).toBe('fit-width')
    expect(getZoomDropdownValue('fit-page', 1.5)).toBe('fit-page')
    expect(getZoomDropdownValue('custom', 1.5)).toBe('150')
  })

  it('commits valid page input and returns the displayed current page', () => {
    const documentStore = createDocumentControls({ currentPage: 7 })

    const displayValue = commitPageInput(documentStore, ' 4 ')

    expect(documentStore.setPage).toHaveBeenCalledWith(4)
    expect(displayValue).toBe('7')
  })

  it('ignores invalid page and zoom input values', () => {
    const documentStore = createDocumentControls()

    commitPageInput(documentStore, 'abc')
    commitZoomInput(documentStore, '0%')

    expect(documentStore.setPage).not.toHaveBeenCalled()
    expect(documentStore.setZoom).not.toHaveBeenCalled()
  })

  it('commits zoom text input as a decimal zoom level', () => {
    const documentStore = createDocumentControls({ zoomLevel: 1.5 })

    const displayValue = commitZoomInput(documentStore, '200%')

    expect(documentStore.setZoom).toHaveBeenCalledWith(2)
    expect(displayValue).toBe('150')
  })

  it('applies fit and numeric zoom presets', () => {
    const documentStore = createDocumentControls({ zoomLevel: 1.25 })

    applyZoomPreset(documentStore, 'fit-width')
    applyZoomPreset(documentStore, 'fit-page')
    applyZoomPreset(documentStore, '150')

    expect(documentStore.setZoomWithMode).toHaveBeenNthCalledWith(1, 1.25, 'fit-width')
    expect(documentStore.setZoomWithMode).toHaveBeenNthCalledWith(2, 1.25, 'fit-page')
    expect(documentStore.setZoom).toHaveBeenCalledWith(1.5)
  })

  it('updates annotation tool state and clears selection for drawing tools', () => {
    const annotationTools = { setTool: vi.fn(), setColor: vi.fn() }
    const annotationSelection = { selectAnnotation: vi.fn() }

    selectAnnotationTool(annotationTools, annotationSelection, 'select')
    selectAnnotationTool(annotationTools, annotationSelection, 'highlight')
    selectAnnotationColor(annotationTools, '#ffcc00')

    expect(annotationTools.setTool).toHaveBeenNthCalledWith(1, 'select')
    expect(annotationTools.setTool).toHaveBeenNthCalledWith(2, 'highlight')
    expect(annotationSelection.selectAnnotation).toHaveBeenCalledTimes(1)
    expect(annotationSelection.selectAnnotation).toHaveBeenCalledWith(null)
    expect(annotationTools.setColor).toHaveBeenCalledWith('#ffcc00')
  })
})
