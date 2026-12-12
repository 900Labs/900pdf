import { describe, expect, it, vi } from 'vitest'
import { createPolicyApiClient } from './client.js'
import type { ApiCommandRunner } from '../protocol/client.js'

describe('policy API wrappers', () => {
  it('builds policy command payloads through an injectable runner', async () => {
    const runner = vi.fn(async () => ({
      source: 'builtInLockedDefaults',
      path: '/tmp/admin-policy.json',
      effectivePolicy: {
        version: 1,
        managed: false,
        networkDisabled: true,
        allowedPaths: { mode: 'appDataOnly', paths: [], locked: true },
        ocrAvailability: { enabled: false, locked: true },
        signingPolicy: {
          requireSignedReleases: true,
          requireSignedPlugins: true,
          allowUnsignedPlugins: false,
          locked: true,
        },
        updatePolicy: { mode: 'manualOnly', automaticChecks: false, locked: true },
        pluginPolicy: {
          runtimeEnabled: false,
          executionAllowed: false,
          allowedPluginIds: [],
          allowedCapabilities: [],
          locked: true,
        },
      },
    })) as ApiCommandRunner
    const client = createPolicyApiClient(runner)

    await client.loadAdminPolicyStatus()
    await client.inspectPluginRuntime()

    expect(runner).toHaveBeenNthCalledWith(1, 'get_admin_policy_status', undefined)
    expect(runner).toHaveBeenNthCalledWith(2, 'inspect_plugin_runtime', undefined)
  })
})
