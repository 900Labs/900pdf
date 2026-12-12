import { describe, expect, it } from 'vitest'
import { basename, stripExtension } from './paths.js'

describe('path utilities', () => {
  it('extracts basename and strips extension', () => {
    expect(basename('/tmp/path/report.pdf')).toBe('report.pdf')
    expect(stripExtension('archive.tar.gz')).toBe('archive.tar')
    expect(stripExtension('README')).toBe('README')
  })
})
