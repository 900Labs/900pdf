import { describe, expect, it } from 'vitest'
import { formatShortcut, matchesShortcut } from './keyboard.js'

describe('keyboard utilities', () => {
  it('formats shortcut labels', () => {
    expect(formatShortcut('o', ['ctrl'])).toMatch(/Ctrl\+O|⌘O/)
  })

  it('matches shortcut events', () => {
    const event = {
      key: 'o',
      code: 'KeyO',
      ctrlKey: true,
      metaKey: false,
      shiftKey: false,
      altKey: false,
    } as KeyboardEvent

    expect(matchesShortcut(event, 'o', { ctrl: true })).toBe(true)
    expect(matchesShortcut(event, 'o', { ctrl: false })).toBe(false)
  })
})
