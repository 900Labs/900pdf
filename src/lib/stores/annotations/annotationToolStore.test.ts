import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest'

async function loadAnnotationToolStore() {
  vi.resetModules()
  vi.stubGlobal('$state', <T>(value: T) => value)
  vi.stubGlobal('$derived', <T>(value: T) => value)
  const module = await import('./annotationToolStore.js')
  return module.AnnotationToolStore
}

beforeEach(() => {
  vi.unstubAllGlobals()
})

afterEach(() => {
  vi.unstubAllGlobals()
})

describe('AnnotationToolStore', () => {
  it('starts with select tool and default color', async () => {
    const AnnotationToolStore = await loadAnnotationToolStore()
    const store = new AnnotationToolStore()

    expect(store.activeTool).toBe('select')
    expect(store.activeColor).toBe('#FFFF00')
  })

  it('switches tools and colors', async () => {
    const AnnotationToolStore = await loadAnnotationToolStore()
    const store = new AnnotationToolStore()

    store.setTool('draw')
    store.setColor('#00FF00')

    expect(store.activeTool).toBe('draw')
    expect(store.activeColor).toBe('#00FF00')
  })

  it('forces select tool when an annotation selection is active', async () => {
    const AnnotationToolStore = await loadAnnotationToolStore()
    const store = new AnnotationToolStore()
    store.setTool('highlight')

    store.syncSelection('ann-1')
    expect(store.activeTool).toBe('select')

    store.setTool('draw')
    store.syncSelection(null)
    expect(store.activeTool).toBe('draw')
  })

  it('classifies shape and markup tools as continuous annotation tools', async () => {
    vi.resetModules()
    vi.stubGlobal('$state', <T>(value: T) => value)
    vi.stubGlobal('$derived', <T>(value: T) => value)
    const module = await import('./annotationToolStore.js')

    expect(module.isContinuousAnnotationTool('highlight')).toBe(true)
    expect(module.isContinuousAnnotationTool('rectangle')).toBe(true)
    expect(module.isContinuousAnnotationTool('text-note')).toBe(false)
    expect(module.isContinuousAnnotationTool('select')).toBe(false)
  })
})
