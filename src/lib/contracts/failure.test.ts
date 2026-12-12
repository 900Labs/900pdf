import { describe, expect, it } from 'vitest'
import {
  BoundaryFailureException,
  createBoundaryFailure,
  failResult,
  normalizeFailureMessage,
} from './failure.js'

describe('contracts/failure', () => {
  it('normalizes fallback messages from string causes and Error causes', () => {
    expect(normalizeFailureMessage('explicit message', 'fallback')).toBe('explicit message')
    expect(normalizeFailureMessage(new Error('error message'), 'fallback')).toBe('error message')
    expect(normalizeFailureMessage('', 'fallback')).toBe('fallback')
    expect(normalizeFailureMessage(new Error(''), 'fallback')).toBe('fallback')
  })

  it('creates boundary failures with optional cause and details', () => {
    const failure = createBoundaryFailure('Broken', 'Something failed', {
      cause: new Error('cause'),
      details: { area: 'contracts', retryable: false },
    })

    expect(failure).toMatchObject({
      code: 'Broken',
      message: 'Something failed',
      details: { area: 'contracts', retryable: false },
    })
    expect(failure.cause).toBeInstanceOf(Error)

    expect(createBoundaryFailure('Minimal', 'Minimal failure')).toEqual({
      code: 'Minimal',
      message: 'Minimal failure',
    })
  })

  it('wraps boundary failures in Result.err', () => {
    const result = failResult<number, 'ValidationError'>('ValidationError', 'Invalid payload', {
      details: { field: 'docId' },
    })

    expect(result.ok).toBe(false)
    if (!result.ok) {
      expect(result.error).toEqual({
        code: 'ValidationError',
        message: 'Invalid payload',
        details: { field: 'docId' },
      })
    }
  })

  it('creates exception wrappers that preserve failure metadata', () => {
    const failure = createBoundaryFailure('Forbidden', 'No access', {
      details: { role: 'guest' },
      cause: 'policy',
    })
    const error = new BoundaryFailureException(failure)

    expect(error.name).toBe('BoundaryFailureException')
    expect(error.message).toBe('No access')
    expect(error.code).toBe('Forbidden')
    expect(error.details).toEqual({ role: 'guest' })
    expect(error.cause).toBe('policy')
  })
})
