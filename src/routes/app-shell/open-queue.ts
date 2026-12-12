/** Serializes document requests, including time spent waiting for a password. */
export function createOpenQueue(
  open: (path: string) => Promise<void>,
  canStart: () => boolean = () => true
) {
  const pending: string[] = []
  let running = false
  let active: string | null = null
  let disposed = false
  async function pump(): Promise<void> {
    if (running || disposed) return
    running = true
    try {
      while (pending.length && !disposed && canStart()) {
        const path = pending.shift()!
        active = path
        try {
          await open(path)
        } catch (error) {
          console.error('[open-queue] Open failed:', error)
        } finally {
          active = null
        }
      }
    } finally {
      running = false
    }
  }
  return {
    enqueue(paths: readonly string[]) {
      const batch = new Set(paths.filter(path => /\.pdf$/i.test(path)))
      for (const path of batch) if (path !== active && !pending.includes(path)) pending.push(path)
      void pump()
    },
    resume() {
      void pump()
    },
    dispose() {
      disposed = true
      pending.length = 0
    },
  }
}
