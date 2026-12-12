import type { Annotation } from '$lib/api/annotations/index.js'
import type { OutlineEntry } from '$lib/api/pdf/index.js'

export interface AnnotationPageGroup {
  pageIndex: number
  pageNum: number
  annotations: Annotation[]
}

export function groupAnnotationsByPage(
  docId: string | null,
  annotations: readonly Annotation[]
): AnnotationPageGroup[] {
  if (!docId) return []

  const byPage = new Map<number, Annotation[]>()
  for (const annotation of annotations) {
    const list = byPage.get(annotation.pageIndex) ?? []
    list.push(annotation)
    byPage.set(annotation.pageIndex, list)
  }

  return Array.from(byPage.keys())
    .sort((a, b) => a - b)
    .map(pageIndex => ({
      pageIndex,
      pageNum: pageIndex + 1,
      annotations: byPage.get(pageIndex) ?? [],
    }))
}

export function flattenOutline(entries: readonly OutlineEntry[]): OutlineEntry[] {
  const flat: OutlineEntry[] = []

  function walk(items: readonly OutlineEntry[]): void {
    for (const entry of items) {
      flat.push(entry)
      if (entry.children.length > 0) walk(entry.children)
    }
  }

  walk(entries)
  return flat
}

export interface SidebarRequestGate {
  next: () => number
  isLatest: (requestId: number) => boolean
  reset: () => void
}

export function createSidebarRequestGate(): SidebarRequestGate {
  let latestRequestId = 0
  return {
    next() {
      latestRequestId += 1
      return latestRequestId
    },
    isLatest(requestId) {
      return requestId === latestRequestId
    },
    reset() {
      latestRequestId += 1
    },
  }
}
