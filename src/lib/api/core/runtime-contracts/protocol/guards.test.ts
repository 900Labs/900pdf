import { describe, expect, it } from 'vitest'
import {
  hasShape,
  hasStrictShape,
  isArrayOf,
  isBoolean,
  isLiteral,
  isNullableString,
  isNumber,
  isObject,
  isOneOf,
  isString,
  validateShape,
} from '../guards.js'

describe('api/runtime-contracts/guards', () => {
  it('provides primitive guard helpers', () => {
    expect(isObject({})).toBe(true)
    expect(isObject([])).toBe(false)
    expect(isString('ok')).toBe(true)
    expect(isNullableString(null)).toBe(true)
    expect(isNumber(3.14)).toBe(true)
    expect(isBoolean(false)).toBe(true)
    expect(isArrayOf([1, 2], isNumber)).toBe(true)
    expect(isLiteral('x')('x')).toBe(true)
    expect(isOneOf('a', 'b')('b')).toBe(true)
  })

  it('returns diagnostics for non-object payloads', () => {
    const result = validateShape(42, { id: isString })
    expect(result.ok).toBe(false)
    if (!result.ok) {
      expect(result.diagnostic.code).toBe('runtime_contract_validation_failed')
      expect(result.diagnostic.details).toMatchObject({ kind: 'not_object' })
    }
  })

  it('validates required and optional fields', () => {
    expect(hasShape({ id: 'd1' }, { id: isString })).toBe(true)
    expect(hasShape({ id: 1 }, { id: isString })).toBe(false)
    expect(hasShape({ id: 'd1', note: null }, { id: isString }, { note: isNullableString })).toBe(
      true
    )
    expect(hasShape({ id: 'd1', note: 7 }, { id: isString }, { note: isNullableString })).toBe(
      false
    )
  })

  it('enforces strict mode unknown key checks', () => {
    expect(hasStrictShape({ id: 'a' }, { id: isString })).toBe(true)
    expect(hasStrictShape({ id: 'a', extra: true }, { id: isString })).toBe(false)
  })
})
