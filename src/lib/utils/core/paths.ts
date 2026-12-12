export function basename(path: string): string {
  const normalized = path.replace(/\\/g, '/')
  const idx = normalized.lastIndexOf('/')
  return idx >= 0 ? normalized.slice(idx + 1) : normalized
}

export function stripExtension(fileName: string): string {
  const idx = fileName.lastIndexOf('.')
  if (idx <= 0) {
    return fileName
  }
  return fileName.slice(0, idx)
}
