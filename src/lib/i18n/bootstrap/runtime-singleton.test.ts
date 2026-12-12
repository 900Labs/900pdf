import { beforeEach, describe, expect, it, vi } from 'vitest'

const getDefaultI18nRuntimeServicesMock = vi.fn()

vi.mock('./locale-boundary.js', () => ({
  createI18nRuntimeServices: vi.fn(),
  getDefaultI18nRuntimeServices: getDefaultI18nRuntimeServicesMock,
}))

describe('i18n/bootstrap/runtime-singleton', () => {
  beforeEach(() => {
    vi.resetModules()
    getDefaultI18nRuntimeServicesMock.mockReset()
  })

  it('returns the runtime from the default runtime services', async () => {
    const runtime = { t: vi.fn() }

    getDefaultI18nRuntimeServicesMock.mockReturnValue({ runtime })

    const singleton = await import('./runtime-singleton.js')

    expect(singleton.getDefaultI18nRuntime()).toBe(runtime)
    expect(getDefaultI18nRuntimeServicesMock).toHaveBeenCalledTimes(1)
  })

  it('routes translation calls through the default runtime translator', async () => {
    const runtime = { t: vi.fn().mockReturnValue('translated') }

    getDefaultI18nRuntimeServicesMock.mockReturnValue({ runtime })

    const singleton = await import('./runtime-singleton.js')
    const result = singleton.t('toolbar.open')

    expect(result).toBe('translated')
    expect(runtime.t).toHaveBeenCalledWith('toolbar.open', undefined)
  })
})
