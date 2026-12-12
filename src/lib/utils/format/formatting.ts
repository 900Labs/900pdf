const BYTES_PER_KILOBYTE = 1024
const KILOBYTES_PER_MEGABYTE = 1024
const MEGABYTES_PER_GIGABYTE = 1024
const ROUND_DOWN_DECIMAL_THRESHOLD = 100

export function formatZoomPercent(zoom: number): string {
  return `${Math.round(zoom * 100)}`
}

export function formatFileSize(bytes: number): string {
  if (!Number.isFinite(bytes) || bytes < 0) {
    return '0 B'
  }
  if (bytes < BYTES_PER_KILOBYTE) {
    return `${bytes} B`
  }

  const kb = bytes / BYTES_PER_KILOBYTE
  if (kb < KILOBYTES_PER_MEGABYTE) {
    return `${kb.toFixed(kb >= ROUND_DOWN_DECIMAL_THRESHOLD ? 0 : 1)} KB`
  }

  const mb = kb / KILOBYTES_PER_MEGABYTE
  if (mb < MEGABYTES_PER_GIGABYTE) {
    return `${mb.toFixed(mb >= ROUND_DOWN_DECIMAL_THRESHOLD ? 0 : 1)} MB`
  }

  const gb = mb / MEGABYTES_PER_GIGABYTE
  return `${gb.toFixed(gb >= ROUND_DOWN_DECIMAL_THRESHOLD ? 0 : 1)} GB`
}

export function formatDate(value: string): string {
  const date = new Date(value)
  if (Number.isNaN(date.getTime())) {
    return value
  }

  const now = Date.now()
  const diffMs = now - date.getTime()
  const diffSeconds = Math.floor(diffMs / 1000)
  const diffMinutes = Math.floor(diffSeconds / 60)
  const diffDays = Math.floor(diffMinutes / (60 * 24))

  if (diffSeconds >= 0 && diffSeconds < 60) {
    return 'Just now'
  }
  if (diffMinutes >= 1 && diffMinutes < 60) {
    return `${diffMinutes} minute${diffMinutes === 1 ? '' : 's'} ago`
  }
  if (diffDays >= 1 && diffDays < 7) {
    return `${diffDays} day${diffDays === 1 ? '' : 's'} ago`
  }

  return new Intl.DateTimeFormat(undefined, {
    year: 'numeric',
    month: 'short',
    day: 'numeric',
  }).format(date)
}
