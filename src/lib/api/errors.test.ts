import { describe, expect, it } from 'vitest'
import { ApiError, toApiError } from './core/errors.js'

describe('ApiError', () => {
  it('parses structured backend errors into code and message', () => {
    const error = new ApiError('Database(connection failed)')

    expect(error.name).toBe('ApiError')
    expect(error.code).toBe('Database')
    expect(error.message).toBe('connection failed')
    expect(error.rawMessage).toBe('Database(connection failed)')
  })

  it('uses the raw message when only a code-like token is provided', () => {
    const error = new ApiError('Unauthorized')

    expect(error.code).toBe('Unauthorized')
    expect(error.message).toBe('Unauthorized')
  })

  it('falls back to Unknown when the message is not in a parseable format', () => {
    const error = new ApiError('something went wrong')

    expect(error.code).toBe('Unknown')
    expect(error.message).toBe('something went wrong')
  })

  it('parses serialized backend AppError objects into code and message', () => {
    const error = toApiError({ kind: 'FileSystem', message: 'permission denied' })

    expect(error.code).toBe('FileSystem')
    expect(error.message).toBe('permission denied')
    expect(error.rawMessage).toBe('FileSystem(permission denied)')
  })

  it('preserves Error instances as causes with structured details', () => {
    const cause = new Error('request payload failed') as Error & {
      code: string
      details: { command: string }
    }
    cause.code = 'InvalidInput'
    cause.details = { command: 'open_file' }

    const error = toApiError(cause)

    expect(error.code).toBe('InvalidInput')
    expect(error.message).toBe('request payload failed')
    expect(error.cause).toBe(cause)
    expect(error.details).toEqual({ command: 'open_file' })
  })

  it('maps runtime validation failures to InvalidInput while retaining source code', () => {
    const error = toApiError({
      code: 'runtime_contract_validation_failed',
      message: 'bad response',
      details: { command: 'render_page' },
    })

    expect(error.code).toBe('InvalidInput')
    expect(error.message).toBe('bad response')
    expect(error.details).toEqual({
      command: 'render_page',
      sourceCode: 'runtime_contract_validation_failed',
    })
  })
})
