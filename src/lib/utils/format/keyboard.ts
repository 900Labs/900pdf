type ShortcutModifier = 'ctrl' | 'shift' | 'alt' | 'meta'

export function formatShortcut(key: string, modifiers: ShortcutModifier[] = []): string {
  const isMac = typeof navigator !== 'undefined' && /Mac|iPhone|iPad/.test(navigator.platform)
  const labels: Record<ShortcutModifier, string> = {
    ctrl: isMac ? '⌘' : 'Ctrl',
    shift: isMac ? '⇧' : 'Shift',
    alt: isMac ? '⌥' : 'Alt',
    meta: isMac ? '⌘' : 'Meta',
  }

  const head = modifiers.map(modifier => labels[modifier])
  const parts = [...head, key.toUpperCase()]
  return isMac ? parts.join('') : parts.join('+')
}

export function matchesShortcut(
  event: KeyboardEvent,
  key: string,
  modifiers: { ctrl?: boolean; shift?: boolean; alt?: boolean } = {}
): boolean {
  // A printed Latin letter takes priority over its physical US keyboard position.
  // On AZERTY, for example, Ctrl+Z reports KeyW and must never close the tab.
  const keyMatch =
    event.key.toLowerCase() === key.toLowerCase() ||
    (!/^[a-z]$/i.test(event.key) && event.code === `Key${key.toUpperCase()}`)
  if (!keyMatch) {
    return false
  }

  const ctrlHeld = event.ctrlKey || event.metaKey
  const ctrlMatch = (modifiers.ctrl ?? false) === ctrlHeld
  const shiftMatch = (modifiers.shift ?? false) === event.shiftKey
  const altMatch = (modifiers.alt ?? false) === event.altKey
  return ctrlMatch && shiftMatch && altMatch
}
