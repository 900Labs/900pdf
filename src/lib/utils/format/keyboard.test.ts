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

  it.each([
    ['z', 'KeyW', 'w'], // AZERTY Undo must never match Close Tab.
    ['y', 'KeyZ', 'z'], // QWERTZ Redo must never match Undo.
    ['Z', 'KeyY', 'y'],
  ])('prefers the letter %s over physical %s', (key, code, physicalLetter) => {
    const event = { key, code, ctrlKey: true, shiftKey: false, altKey: false } as KeyboardEvent
    expect(matchesShortcut(event, key.toLowerCase(), { ctrl: true })).toBe(true)
    expect(matchesShortcut(event, physicalLetter, { ctrl: true })).toBe(false)
  })

  it('keeps physical letter shortcuts for non-Latin layouts', () => {
    const event = {
      key: 'ئ',
      code: 'KeyZ',
      ctrlKey: true,
      shiftKey: false,
      altKey: false,
    } as KeyboardEvent
    expect(matchesShortcut(event, 'z', { ctrl: true })).toBe(true)
  })
})
