import { readFileSync } from 'node:fs'
import { describe, expect, expectTypeOf, it } from 'vitest'
import type { Annotation, AnnotationInput, AnnotationUpdate, Bookmark } from '../index.js'
import { API_COMMAND_LIST, type ApiCommandMap } from './index.js'

function extractRustInvokeHandlerCommands(source: string): string[] {
  const handlerMatch = source.match(/tauri::generate_handler!\[\s*([\s\S]*?)\s*\]\)/)
  if (!handlerMatch) {
    throw new Error('Unable to find tauri::generate_handler! command manifest.')
  }

  return handlerMatch[1]
    .replace(/\/\/[^\n]*/g, '')
    .split(',')
    .map(entry => entry.trim())
    .filter(Boolean)
    .map(entry => {
      const match = entry.match(/^commands::(?:[a-z_][a-z0-9_]*::)+([a-z_][a-z0-9_]*)$/)
      if (!match) throw new Error(`Unsupported invoke handler entry: ${entry}`)
      return match[1]
    })
}

describe('api command contracts', () => {
  it('extracts command names from nested handler paths', () => {
    expect(
      extractRustInvokeHandlerCommands(
        'tauri::generate_handler![commands::search::ipc::search_document, commands::file::open_file,])'
      )
    ).toEqual(['search_document', 'open_file'])
  })

  it('uses annotation DTO contracts for annotation commands', () => {
    expectTypeOf<
      ApiCommandMap['create_annotation']['args']['annotation']
    >().toEqualTypeOf<AnnotationInput>()
    expectTypeOf<ApiCommandMap['create_annotation']['result']>().toEqualTypeOf<Annotation>()
    expectTypeOf<
      ApiCommandMap['update_annotation']['args']['updates']
    >().toEqualTypeOf<AnnotationUpdate>()
  })

  it('uses bookmark DTO contracts for bookmark commands', () => {
    expectTypeOf<ApiCommandMap['add_bookmark']['result']>().toEqualTypeOf<Bookmark>()
    expectTypeOf<ApiCommandMap['get_bookmarks']['result']>().toEqualTypeOf<Bookmark[]>()
  })

  it('keeps the Rust invoke handler command manifest aligned with TypeScript contracts', () => {
    const rustSource = readFileSync(
      new URL('../../../../../src-tauri/src/lib.rs', import.meta.url),
      'utf8'
    )
    const rustCommands = extractRustInvokeHandlerCommands(rustSource)

    expect(new Set(rustCommands).size).toBe(rustCommands.length)
    expect([...rustCommands].sort()).toEqual([...API_COMMAND_LIST].sort())
  })
})
