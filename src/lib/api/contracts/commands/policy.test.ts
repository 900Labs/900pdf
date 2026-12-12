import { describe, expect, expectTypeOf, it } from 'vitest'
import {
  PLUGIN_CAPABILITIES,
  POLICY_COMMANDS,
  type AdminPolicyStatus,
  type PluginCapability,
  type PluginRuntimeInspection,
  type PolicyApiCommandMap,
} from './policy.js'

describe('api/contracts/commands/policy', () => {
  it('exports canonical policy command ordering and plugin capabilities', () => {
    expect(POLICY_COMMANDS).toEqual(['get_admin_policy_status', 'inspect_plugin_runtime'])
    expect(new Set(POLICY_COMMANDS).size).toBe(POLICY_COMMANDS.length)
    expect(PLUGIN_CAPABILITIES).not.toContain('network')
  })

  it('keeps policy command map request/response contracts aligned', () => {
    expectTypeOf<
      PolicyApiCommandMap['get_admin_policy_status']['args']
    >().toEqualTypeOf<undefined>()
    expectTypeOf<
      PolicyApiCommandMap['get_admin_policy_status']['result']
    >().toEqualTypeOf<AdminPolicyStatus>()
    expectTypeOf<
      PolicyApiCommandMap['inspect_plugin_runtime']['result']
    >().toEqualTypeOf<PluginRuntimeInspection>()
    expectTypeOf<
      PluginRuntimeInspection['supportedCapabilities'][number]
    >().toEqualTypeOf<PluginCapability>()
  })
})
