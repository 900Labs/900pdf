function createForwardingProxy<T extends object>(getInstance: () => T): T {
  return new Proxy({} as T, {
    get(_target, property) {
      return Reflect.get(getInstance(), property)
    },
    set(_target, property, value) {
      return Reflect.set(getInstance(), property, value)
    },
    has(_target, property) {
      return Reflect.has(getInstance(), property)
    },
    ownKeys() {
      return Reflect.ownKeys(getInstance())
    },
    defineProperty(_target, property, attributes) {
      return Reflect.defineProperty(getInstance(), property, attributes)
    },
    deleteProperty(_target, property) {
      return Reflect.deleteProperty(getInstance(), property)
    },
    getOwnPropertyDescriptor(_target, property) {
      return Reflect.getOwnPropertyDescriptor(getInstance(), property)
    },
  })
}

export function createLazySingleton<T extends object>(factory: () => T): T {
  let instance: T | null = null

  const getInstance = (): T => {
    if (instance == null) {
      instance = factory()
    }
    return instance
  }

  return createForwardingProxy(getInstance)
}

export interface SingletonLifecycle<T extends object> {
  readonly ensureDefault: () => T
  readonly resetDefault: () => void
  readonly singleton: T
}

export interface SingletonLifecycleOptions<T extends object> {
  readonly dispose?: (instance: T) => void
}

export function createSingletonLifecycle<T extends object>(
  factory: () => T,
  options: SingletonLifecycleOptions<T> = {}
): SingletonLifecycle<T> {
  let defaultInstance: T | null = null

  const ensureDefault = (): T => {
    if (defaultInstance == null) {
      defaultInstance = factory()
    }
    return defaultInstance
  }

  return {
    ensureDefault,
    resetDefault: () => {
      const previous = defaultInstance
      defaultInstance = null
      if (previous != null) {
        options.dispose?.(previous)
      }
    },
    singleton: createForwardingProxy(ensureDefault),
  }
}
