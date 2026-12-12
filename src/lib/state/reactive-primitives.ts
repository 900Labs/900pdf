type ReactiveFn = <T>(value: T) => T

const identity: ReactiveFn = value => value

function resolveReactiveGlobal(name: '$state' | '$derived'): ReactiveFn {
  let candidate: unknown
  try {
    candidate = (globalThis as Record<string, unknown>)[name]
  } catch {
    return identity
  }
  return typeof candidate === 'function' ? (candidate as ReactiveFn) : identity
}

export function reactiveState<T>(value: T): T {
  return resolveReactiveGlobal('$state')(value)
}

export function reactiveDerived<T>(value: T): T {
  return resolveReactiveGlobal('$derived')(value)
}
