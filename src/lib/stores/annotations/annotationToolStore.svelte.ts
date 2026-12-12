import type { AnnotationType } from '$lib/api/annotations/index.js'

export type AnnotationTool =
  | 'select'
  | 'hand'
  | 'highlight'
  | 'underline'
  | 'strikethrough'
  | 'draw'
  | 'text-note'
  | 'rectangle'
  | 'circle'
  | 'arrow'
  | 'redaction'

export const TOOL_TO_ANNOTATION_TYPE: Partial<Record<AnnotationTool, AnnotationType>> = {
  highlight: 'Highlight',
  underline: 'Underline',
  strikethrough: 'Strikethrough',
  draw: 'FreehandDraw',
  'text-note': 'TextNote',
  rectangle: 'Rectangle',
  circle: 'Circle',
  arrow: 'Arrow',
  redaction: 'Redaction',
}

export const CONTINUOUS_ANNOTATION_TOOLS = [
  'highlight',
  'underline',
  'strikethrough',
  'draw',
  'rectangle',
  'circle',
  'arrow',
  'redaction',
] as const satisfies readonly AnnotationTool[]

export const ANNOTATION_COLORS = [
  { name: 'Yellow', hex: '#FFFF00' },
  { name: 'Green', hex: '#00FF00' },
  { name: 'Blue', hex: '#00BFFF' },
  { name: 'Pink', hex: '#FF69B4' },
  { name: 'Orange', hex: '#FFA500' },
  { name: 'Red', hex: '#FF0000' },
  { name: 'Purple', hex: '#9370DB' },
  { name: 'Gray', hex: '#808080' },
] as const

export function isContinuousAnnotationTool(tool: AnnotationTool): boolean {
  return (CONTINUOUS_ANNOTATION_TOOLS as readonly AnnotationTool[]).includes(tool)
}

export class AnnotationToolStore {
  activeTool = $state<AnnotationTool>('select')
  activeColor = $state<string>('#FFFF00')

  isDrawingTool = $derived<boolean>(this.activeTool !== 'select' && this.activeTool !== 'hand')

  setTool(tool: AnnotationTool): void {
    this.activeTool = tool
  }

  setColor(color: string): void {
    this.activeColor = color
  }

  syncSelection(selectedId: string | null): void {
    if (selectedId !== null) {
      this.activeTool = 'select'
    }
  }
}

export function createAnnotationToolStore(): AnnotationToolStore {
  return new AnnotationToolStore()
}

export const annotationToolStore = createAnnotationToolStore()
