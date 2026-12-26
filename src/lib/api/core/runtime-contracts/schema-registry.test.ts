import { describe, expect, it } from 'vitest'
import { API_COMMAND_MANIFEST, type ApiDomainName } from '../../contracts/commands/index.js'
import {
  assertRuntimeSchemaHandshake,
  COMMAND_SCHEMA_MANIFEST,
  getCommandSchema,
} from './validation/schema-registry.js'

describe('runtime contract schema registry', () => {
  it('passes manifest/schema handshake checks', () => {
    expect(() => assertRuntimeSchemaHandshake()).not.toThrow()
  })

  it('keeps domain schema ownership aligned with the command manifest', () => {
    for (const [domain, commands] of Object.entries(API_COMMAND_MANIFEST.domains)) {
      const schemaCommands = Object.keys(COMMAND_SCHEMA_MANIFEST.domains[domain as ApiDomainName])

      expect(schemaCommands).toEqual(commands)
    }
  })

  it('validates open_file request and response with typed schema', () => {
    const schema = getCommandSchema('open_file')

    expect(schema.args({ path: '/tmp/doc.pdf', password: null })).toBe(true)
    expect(schema.args({ path: 12, password: null })).toBe(false)

    expect(
      schema.result({
        docId: 'doc-1',
        pageCount: 1,
        title: 'Doc',
        author: 'Author',
        fileName: 'doc.pdf',
        fileSize: 1024,
        hasForms: false,
        hasDigitalSignatures: false,
        isEncrypted: false,
        pdfVersion: '1.7',
      })
    ).toBe(true)
    expect(schema.result({ docId: 'doc-1' })).toBe(false)
  })

  it('validates export command request and response contracts', () => {
    const imageSchema = getCommandSchema('export_page_as_image')
    const textSchema = getCommandSchema('export_text')

    expect(
      imageSchema.args({
        docId: 'doc-1',
        pageIndex: 0,
        format: 'png',
        dpi: 144,
        outputPath: '/tmp/page.png',
      })
    ).toBe(true)
    expect(
      imageSchema.args({
        docId: 'doc-1',
        pageIndex: 0,
        format: 'tiff',
        dpi: 144,
        outputPath: '/tmp/page.tiff',
      })
    ).toBe(true)
    expect(
      imageSchema.args({
        docId: 'doc-1',
        pageIndex: 0,
        format: 'gif',
        dpi: 144,
        outputPath: 'page.gif',
      })
    ).toBe(false)
    expect(imageSchema.result('/tmp/page.png')).toBe(true)

    expect(textSchema.args({ docId: 'doc-1', outputPath: '/tmp/doc.txt' })).toBe(true)
    expect(textSchema.result('/tmp/doc.txt')).toBe(true)
  })

  it('validates annotation backup file command contracts', () => {
    const exportSchema = getCommandSchema('export_annotations_to_file')
    const importSchema = getCommandSchema('import_annotations_from_file')

    expect(exportSchema.args({ docId: 'doc-1', outputPath: '/tmp/annotations.json' })).toBe(true)
    expect(exportSchema.args({ docId: 'doc-1', outputPath: 42 })).toBe(false)
    expect(exportSchema.result('/tmp/annotations.json')).toBe(true)

    expect(importSchema.args({ docId: 'doc-1', inputPath: '/tmp/annotations.json' })).toBe(true)
    expect(importSchema.args({ docId: 'doc-1', inputPath: null })).toBe(false)
    expect(importSchema.result([])).toBe(true)
  })

  it('validates non-empty settings records by known setting key', () => {
    const schema = getCommandSchema('get_all_settings')

    expect(schema.result({ theme: 'dark', language: 'en' })).toBe(true)
    expect(schema.result({ theme: 12 })).toBe(false)
    expect(schema.result({ unknown_setting: 'value' })).toBe(false)
  })
})
