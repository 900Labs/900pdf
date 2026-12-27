/** Keep only installed OCR language codes accepted by the native command. */
export function installedOcrLanguages(codes: readonly string[]): string[] {
  return [
    ...new Set(
      codes.filter(code => code.toLowerCase() !== 'osd' && /^[A-Za-z0-9_-]{1,96}$/.test(code))
    ),
  ]
}

export function validOcrSelection(
  selected: readonly string[],
  installed: readonly string[]
): boolean {
  const language = selected.join('+')
  return (
    !!language &&
    language.length <= 96 &&
    selected.every(code => installed.includes(code)) &&
    new Set(selected.map(code => code.toLowerCase())).size === selected.length
  )
}
