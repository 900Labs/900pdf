export function formatPageRange(start: number, end: number): string {
  return start === end ? `${start}` : `${start}\u2013${end}`
}

function parseRangeToken(token: string): [number, number] | null {
  const cleaned = token.trim()
  if (!cleaned) {
    return null
  }

  const normalized = cleaned.replace(/[–—]/g, '-')

  if (!normalized.includes('-')) {
    const page = Number.parseInt(normalized, 10)
    if (!Number.isFinite(page)) {
      return null
    }
    return [page, page]
  }

  const [startRaw, endRaw] = normalized.split('-', 2)
  const start = Number.parseInt(startRaw.trim(), 10)
  const end = Number.parseInt(endRaw.trim(), 10)
  if (!Number.isFinite(start) || !Number.isFinite(end)) {
    return null
  }
  return [start, end]
}

export function parsePageRanges(input: string, pageCount: number): number[] {
  if (!input.trim()) {
    return []
  }

  const selected = new Set<number>()
  const tokens = input
    .split(',')
    .map(token => token.trim())
    .filter(Boolean)

  for (const token of tokens) {
    const range = parseRangeToken(token)
    if (!range) {
      continue
    }

    const [start, end] = range
    const low = Math.min(start, end)
    const high = Math.max(start, end)

    for (let page = low; page <= high; page++) {
      if (page < 1 || page > pageCount) {
        continue
      }
      selected.add(page - 1)
    }
  }

  return Array.from(selected).sort((a, b) => a - b)
}

export function isValidPageRange(input: string, pageCount: number): boolean {
  if (!input.trim()) {
    return true
  }

  const tokens = input
    .split(',')
    .map(token => token.trim())
    .filter(Boolean)
  if (tokens.length === 0) {
    return false
  }

  for (const token of tokens) {
    const range = parseRangeToken(token)
    if (!range) {
      return false
    }

    const [start, end] = range
    if (start > end) {
      return false
    }
    if (start < 1 || end < 1 || start > pageCount || end > pageCount) {
      return false
    }
  }

  return parsePageRanges(input, pageCount).length > 0
}

export interface ContiguousIndexRange {
  start: number
  end: number
}

export function indicesToContiguousRanges(indices: number[]): ContiguousIndexRange[] {
  if (indices.length === 0) {
    return []
  }

  const sorted = Array.from(new Set(indices)).sort((a, b) => a - b)
  const ranges: ContiguousIndexRange[] = []

  let start = sorted[0]
  let end = sorted[0]

  for (let i = 1; i <= sorted.length; i++) {
    const current = sorted[i]
    if (current === end + 1) {
      end = current
      continue
    }

    ranges.push({ start, end })
    if (i < sorted.length) {
      start = current
      end = current
    }
  }

  return ranges
}

export function indicesToRangeString(indices: number[]): string {
  return indicesToContiguousRanges(indices)
    .map(({ start, end }) => formatPageRange(start + 1, end + 1))
    .join(', ')
}
