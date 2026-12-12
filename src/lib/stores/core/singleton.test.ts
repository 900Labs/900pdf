import { describe, expect, it } from 'vitest'
import { createLazySingleton, createSingletonLifecycle } from './singleton.js'

describe('createLazySingleton', () => {
  it('defers instance creation until first property access', () => {
    let created = 0
    const singleton = createLazySingleton(() => {
      created += 1
      return { value: 42 }
    })

    expect(created).toBe(0)
    expect(singleton.value).toBe(42)
    expect(created).toBe(1)
    expect(singleton.value).toBe(42)
    expect(created).toBe(1)
  })
})

describe('createSingletonLifecycle', () => {
  it('reuses default instance and can reset lifecycle state', () => {
    let created = 0
    const lifecycle = createSingletonLifecycle(() => {
      created += 1
      return { id: created }
    })

    const first = lifecycle.ensureDefault()
    const second = lifecycle.ensureDefault()

    expect(first).toBe(second)
    expect(created).toBe(1)

    lifecycle.resetDefault()
    const third = lifecycle.ensureDefault()

    expect(third).not.toBe(first)
    expect(created).toBe(2)
    expect(lifecycle.singleton.id).toBe(2)
  })

  it('forwards singleton access to the current default after reset', () => {
    let created = 0
    const lifecycle = createSingletonLifecycle(() => {
      created += 1
      return { id: created, value: 'initial' }
    })

    lifecycle.singleton.value = 'first'
    const first = lifecycle.ensureDefault()

    lifecycle.resetDefault()
    lifecycle.singleton.value = 'second'
    const second = lifecycle.ensureDefault()

    expect(second).not.toBe(first)
    expect(first.value).toBe('first')
    expect(second.value).toBe('second')
  })

  it('disposes the current default instance on reset', () => {
    let created = 0
    const disposed: number[] = []
    const lifecycle = createSingletonLifecycle(
      () => {
        created += 1
        return { id: created }
      },
      {
        dispose: instance => {
          disposed.push(instance.id)
        },
      }
    )

    const first = lifecycle.ensureDefault()
    lifecycle.resetDefault()

    expect(disposed).toEqual([first.id])

    const second = lifecycle.ensureDefault()
    lifecycle.resetDefault()

    expect(disposed).toEqual([first.id, second.id])
  })
})
