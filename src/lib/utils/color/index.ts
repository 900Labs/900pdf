import { clamp } from '../core/numbers.js'

const STRICT_HEX_COLOR = /^#[0-9A-Fa-f]{6}$/

/** Returns `color` only when it is a strict 6-digit hex string; otherwise a safe fallback. */
export function safeHexColor(color: string, fallback = '#FFFF00'): string {
  return STRICT_HEX_COLOR.test(color) ? color : fallback
}

export function hexToRgba(hex: string, alpha = 1): string {
  const original = hex.trim()
  const hasHash = original.startsWith('#')
  const normalized = original.replace('#', '')
  const value =
    normalized.length === 3 && hasHash
      ? normalized
          .split('')
          .map(chunk => chunk + chunk)
          .join('')
      : normalized

  if (!/^[0-9a-fA-F]{6}$/.test(value)) {
    return original
  }

  const r = Number.parseInt(value.slice(0, 2), 16)
  const g = Number.parseInt(value.slice(2, 4), 16)
  const b = Number.parseInt(value.slice(4, 6), 16)
  return `rgba(${r}, ${g}, ${b}, ${clamp(alpha, 0, 1)})`
}
