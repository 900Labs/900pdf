import widths from './base14-winansi-widths.json'

export type OverlayTextRole = 'signature' | 'initials' | 'stamp' | 'watermark'

// The exporter writes WinAnsi bytes. Invert the browser's Windows-1252 map,
// keeping the first byte for duplicate glyphs (their PDF advances are equal).
const winAnsi = new Map<string, number>()
const decoder = new TextDecoder('windows-1252')
for (let byte = 32; byte < 256; byte++) {
  const character = decoder.decode(new Uint8Array([byte]))
  if (!winAnsi.has(character)) winAnsi.set(character, byte)
}

export function overlayTextSize(
  role: OverlayTextRole,
  text: string,
  width: number,
  height: number
): number {
  const signature = role === 'signature' || role === 'initials'
  const preferred = signature
    ? Math.max(10, Math.min(height * 0.46, 36))
    : role === 'watermark'
      ? Math.max(18, Math.min(height * 0.42, 72))
      : Math.max(10, Math.min(height * 0.38, 34))
  const advances = signature ? widths['Times-Italic'] : widths['Helvetica-Bold']
  let units = 0
  for (const character of text.replace(/[\r\n]/g, ' ')) {
    const byte = winAnsi.get(character)
    // Native export refuses unsupported glyphs; do not pretend to measure them.
    if (/\p{Cc}/u.test(character) || byte === undefined || !advances[byte])
      return Math.min(preferred, height)
    units += advances[byte]
  }
  if (!units) return Math.min(preferred, height)
  const padding = Math.min(2, width * 0.1)
  const fit = Math.min(preferred, height, (width - 2 * padding) / (units / 1000))
  return Math.floor(fit * 1000) / 1000
}
