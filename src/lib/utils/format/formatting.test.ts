import { afterEach, describe, expect, it, vi } from 'vitest'
import { formatDate, formatFileSize, formatZoomPercent } from './formatting.js'

afterEach(() => {
  vi.useRealTimers()
})

describe('formatting utilities', () => {
  it('formats file sizes', () => {
    expect(formatFileSize(-1)).toBe('0 B')
    expect(formatFileSize(0)).toBe('0 B')
    expect(formatFileSize(1024)).toBe('1.0 KB')
    expect(formatFileSize(1536)).toBe('1.5 KB')
  })

  it('formats zoom percentages', () => {
    expect(formatZoomPercent(1)).toBe('100')
    expect(formatZoomPercent(1.255)).toBe('125')
  })

  it('formats relative and invalid dates', () => {
    vi.useFakeTimers()
    vi.setSystemTime(new Date('2026-03-05T12:00:00.000Z'))

    expect(formatDate('2026-03-05T11:59:30.000Z')).toBe('Just now')
    expect(formatDate('2026-03-05T11:55:00.000Z')).toBe('5 minutes ago')
    expect(formatDate('2026-03-03T12:00:00.000Z')).toBe('2 days ago')
    expect(formatDate('invalid-date')).toBe('invalid-date')
  })
})
