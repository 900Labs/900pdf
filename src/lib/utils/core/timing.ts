type DebouncedFn<T extends (...args: never[]) => unknown> = ((...args: Parameters<T>) => void) & {
  cancel: () => void
}

export function debounce<T extends (...args: never[]) => unknown>(
  fn: T,
  waitMs: number
): DebouncedFn<T> {
  let timer: ReturnType<typeof setTimeout> | null = null

  const debounced = ((...args: Parameters<T>) => {
    if (timer) {
      clearTimeout(timer)
    }
    timer = setTimeout(() => {
      timer = null
      fn(...args)
    }, waitMs)
  }) as DebouncedFn<T>

  debounced.cancel = () => {
    if (!timer) {
      return
    }
    clearTimeout(timer)
    timer = null
  }

  return debounced
}

export function throttle<T extends (...args: never[]) => unknown>(
  fn: T,
  waitMs: number
): (...args: Parameters<T>) => void {
  let lastCall = 0
  let trailingTimer: ReturnType<typeof setTimeout> | null = null

  return (...args: Parameters<T>) => {
    const now = Date.now()
    const elapsed = now - lastCall

    if (elapsed >= waitMs) {
      lastCall = now
      fn(...args)
      return
    }

    if (trailingTimer) {
      clearTimeout(trailingTimer)
    }

    trailingTimer = setTimeout(() => {
      lastCall = Date.now()
      trailingTimer = null
      fn(...args)
    }, waitMs - elapsed)
  }
}
